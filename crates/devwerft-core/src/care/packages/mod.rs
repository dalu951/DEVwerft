//! Neue Pakete prüfen, bevor sie ins Projekt kommen (ADR-0052): Gibt es sie,
//! sind sie alt genug, und sind sie als Schadsoftware gemeldet? Die meisten
//! untergeschobenen Versionen fallen binnen weniger Tage auf, deshalb wartet
//! DEVwerft. Nur Sicherheitskorrekturen kommen sofort.

mod classic;
mod close;
mod cooldown;
mod gate;
mod private;
mod probe;
mod raise;
mod refresh;
mod registry;
mod scope;
mod survey;
mod worlds;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;

use super::deps::{Outdated, UpdateKind};
use super::lockfiles::LockedPackage;
use super::security::{find_malware, find_vulnerabilities, version_key};
use crate::forge::ForgeError;

pub use close::close_holes;
pub use cooldown::{Cooldown, CooldownStore};
pub use gate::PackageGate;
pub(crate) use raise::{LOCKS, Snapshot, snapshot};
pub use raise::{RaiseError, Want, can_raise, locked_version, manifests_naming, raise, relock};
pub(super) use refresh::refresh;
use registry::{Http, Release, go_date, releases};
pub use scope::{Scope, Step, steps};
pub(super) use survey::survey;
pub(super) use worlds::Limit;

/// So viele Anfragen laufen gleichzeitig.
const PARALLEL: usize = 8;
/// So viele Ersatzversionen werden höchstens versucht.
const MAX_CHOICES: usize = 5;

/// Warum ein Paket nicht ins Projekt darf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum HoldReason {
    /// Das Verzeichnis kennt das Paket nicht, vermutlich ist der Name erfunden.
    UnknownPackage,
    UnknownVersion,
    /// Als Schadsoftware gemeldet.
    Malware {
        id: String,
    },
    TooYoung {
        published: DateTime<Utc>,
        ready: DateTime<Utc>,
    },
    /// Das Verzeichnis nennt kein Datum.
    NoDate,
}

/// Ein angehaltenes Paket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Held {
    pub ecosystem: String,
    pub name: String,
    /// Leer, wenn das Manifest keine genaue Version nennt.
    pub version: String,
    pub file: String,
    pub reason: HoldReason,
    /// Version, die sofort infrage kommt.
    pub instead: Option<String>,
}

impl Held {
    fn label(&self) -> String {
        if self.version.is_empty() {
            format!("„{}“", self.name)
        } else {
            format!("„{} {}“", self.name, self.version)
        }
    }

    /// Ein Satzteil für Menschen.
    pub fn explain(&self) -> String {
        let what = self.label();
        match &self.reason {
            HoldReason::UnknownPackage => {
                format!("{what} gibt es im Verzeichnis {} nicht", self.ecosystem)
            }
            HoldReason::UnknownVersion => format!("{what}: diese Version gibt es nicht"),
            HoldReason::Malware { id } => format!("{what} ist als Schadsoftware gemeldet ({id})"),
            HoldReason::TooYoung { ready, .. } => format!(
                "{what} ist zu neu, Wartefrist bis {}",
                ready.format("%d.%m.%Y")
            ),
            HoldReason::NoDate => format!("{what}: Alter nicht feststellbar"),
        }
    }

    /// Was der Agent wissen muss, um es anders zu lösen.
    pub fn brief(&self) -> String {
        let mut what = format!("- {} ({}", self.name, self.ecosystem);
        if !self.version.is_empty() {
            what.push_str(&format!(" {}", self.version));
        }
        what.push_str(&format!(", {}): ", self.file));
        what.push_str(&match &self.reason {
            HoldReason::UnknownPackage => {
                "this package does not exist in the public registry. Do not guess names. Use a \
                 package you are certain about, or write the few lines yourself."
                    .to_string()
            }
            HoldReason::UnknownVersion => "this version does not exist.".to_string(),
            HoldReason::Malware { id } => {
                format!("reported as malware ({id}). Remove it.")
            }
            HoldReason::TooYoung { published, .. } => format!(
                "published {}, which is too recent. Fresh releases are held back because \
                 compromised ones are usually found within days.",
                published.format("%Y-%m-%d %H:%M UTC")
            ),
            HoldReason::NoDate => "the registry gives no publication date.".to_string(),
        });
        if let Some(version) = &self.instead {
            what.push_str(&format!(" Version {version} is fine."));
        }
        what
    }
}

/// Alle Gründe in einer Zeile.
pub fn explain_all(held: &[Held]) -> String {
    const SHOWN: usize = 3;
    let mut parts: Vec<String> = held.iter().take(SHOWN).map(Held::explain).collect();
    if held.len() > SHOWN {
        parts.push(format!("{} weitere", held.len() - SHOWN));
    }
    parts.join(", ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Finding {
    UnknownPackage,
    UnknownVersion,
    NoDate,
    Mature,
    Young(DateTime<Utc>),
}

type Known = Option<Vec<Release>>;

/// Fragt die Verzeichnisse und urteilt über Pakete.
pub struct Inspector<'a> {
    http: Http<'a>,
    cooldown: Cooldown,
    now: DateTime<Utc>,
    known: Mutex<HashMap<(String, String), Arc<Known>>>,
    /// Ökosysteme bzw. Scopes, für die dieser Rechner ein eigenes Verzeichnis
    /// nutzt. Was das öffentliche nicht kennt, kann dort liegen.
    private: private::PrivateRegistries,
}

fn same(a: &str, b: &str) -> bool {
    let trim = |v: &str| {
        let mut v = v.trim_start_matches('v');
        while let Some(rest) = v.strip_suffix(".0") {
            v = rest;
        }
        v.to_string()
    };
    a == b || trim(a) == trim(b)
}

/// Gemeinsame Paketfamilie (Scope bzw. Stammname) für zusammengehörige
/// Sicherheitskorrekturen derselben Version.
fn package_family<'a>(ecosystem: &str, name: &'a str) -> &'a str {
    match ecosystem {
        "npm" => name
            .strip_prefix('@')
            .and_then(|rest| rest.split_once('/').map(|(scope, _)| scope))
            .filter(|scope| !scope.is_empty())
            .unwrap_or(name),
        "Packagist" => name
            .split_once('/')
            .map(|(vendor, _)| vendor)
            .filter(|vendor| !vendor.is_empty())
            .unwrap_or(name),
        _ => name,
    }
}

pub(crate) fn prerelease(version: &str) -> bool {
    version
        .split('+')
        .next()
        .is_some_and(|v| v.chars().any(|c| c.is_ascii_alphabetic() || c == '-'))
}

/// Bleibt `other` bei derselben Hauptversion? Unter 1.0 zählt wie bei Cargo und
/// npm die zweite Stelle.
pub(crate) fn compatible(version: &str, other: &str) -> bool {
    let (a, b) = (version_key(version), version_key(other));
    let lead = a.iter().take_while(|n| **n == 0).count().min(2) + 1;
    let head = |v: &[u64]| {
        (0..lead)
            .map(|i| v.get(i).copied().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    head(&a) == head(&b)
}

fn no_registry(err: &ForgeError) -> bool {
    matches!(err, ForgeError::InvalidResponse(m) if m.starts_with("Kein Verzeichnis"))
}

impl<'a> Inspector<'a> {
    pub fn new(http: Http<'a>, cooldown: Cooldown, now: DateTime<Utc>) -> Self {
        Self {
            http,
            cooldown,
            now,
            known: Mutex::default(),
            private: private::PrivateRegistries::default(),
        }
    }

    /// Berücksichtigt eigene Paketverzeichnisse, die der Mensch auf diesem
    /// Rechner oder im Projekt eingetragen hat.
    pub fn with_registries_of(mut self, root: &Path) -> Self {
        self.private = private::own_registries(root);
        self
    }

    /// Urteilt, als wäre es `now`. So ergibt ein zweites Update dieselben
    /// Versionen, auch wenn seither neue erschienen sind.
    pub fn as_of(mut self, now: DateTime<Utc>) -> Self {
        self.now = now;
        self
    }

    pub(super) fn now(&self) -> DateTime<Utc> {
        self.now
    }

    pub fn cooldown(&self) -> Cooldown {
        self.cooldown
    }

    fn cutoff(&self) -> DateTime<Utc> {
        self.now - self.cooldown.span()
    }

    fn young(&self, at: DateTime<Utc>) -> bool {
        self.cooldown.days > 0 && at > self.cutoff()
    }

    fn releases(&self, ecosystem: &str, name: &str) -> Result<Arc<Known>, ForgeError> {
        let key = (ecosystem.to_string(), name.to_string());
        if let Some(known) = self
            .known
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Ok(Arc::clone(known));
        }
        let fresh = Arc::new(releases(self.http, ecosystem, name, self.cutoff())?);
        self.known
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, Arc::clone(&fresh));
        Ok(fresh)
    }

    /// Seit wann es diese Version gibt.
    fn published(
        &self,
        ecosystem: &str,
        name: &str,
        version: &str,
    ) -> Result<Option<DateTime<Utc>>, ForgeError> {
        if ecosystem == "Go" {
            return go_date(self.http, name, version);
        }
        Ok(self
            .releases(ecosystem, name)?
            .as_ref()
            .as_ref()
            .and_then(|list| list.iter().find(|r| same(&r.number, version))?.published))
    }

    fn look(&self, package: &LockedPackage) -> Result<Finding, ForgeError> {
        let result = self.look_public(package);
        // Nur echte „unbekannt“-Antworten dürfen auf ein eigenes Verzeichnis
        // zurückfallen — niemals Netz-, Timeout-, 5xx- oder JSON-Fehler.
        if self.private.covers(&package.ecosystem, &package.name)
            && matches!(
                result,
                Ok(Finding::UnknownPackage | Finding::UnknownVersion)
            )
        {
            return Ok(Finding::Mature);
        }
        result
    }

    fn look_public(&self, package: &LockedPackage) -> Result<Finding, ForgeError> {
        let (ecosystem, name) = (package.ecosystem.as_str(), package.name.as_str());
        let judge = |at: Option<DateTime<Utc>>| match at {
            _ if self.cooldown.days == 0 => Finding::Mature,
            None => Finding::NoDate,
            Some(at) if self.young(at) => Finding::Young(at),
            Some(_) => Finding::Mature,
        };
        if ecosystem == "Go" && !package.version.is_empty() {
            return Ok(match go_date(self.http, name, &package.version)? {
                Some(at) => judge(Some(at)),
                None if self.releases(ecosystem, name)?.is_none() => Finding::UnknownPackage,
                None => Finding::UnknownVersion,
            });
        }
        let known = self.releases(ecosystem, name)?;
        let Some(list) = known.as_ref().as_ref().filter(|list| !list.is_empty()) else {
            return Ok(Finding::UnknownPackage);
        };
        if package.version.is_empty() {
            // Ohne feste Version genügt, dass es eine reife gibt.
            let first = list.iter().filter_map(|r| r.published).min();
            return Ok(judge(first));
        }
        Ok(
            match list.iter().find(|r| same(&r.number, &package.version)) {
                Some(release) => judge(release.published),
                None => Finding::UnknownVersion,
            },
        )
    }

    /// Versionen, die anstelle von `version` infrage kommen, die beste zuerst:
    /// reif, nicht zurückgezogen, dieselbe Hauptversion und nicht unter `least`.
    /// Mit `fix` zuerst solche, die die Lücke schließen, notfalls die
    /// Korrektur selbst, auch wenn sie noch jung ist.
    fn choices(
        &self,
        ecosystem: &str,
        name: &str,
        version: &str,
        least: Option<&str>,
        fix: Option<&str>,
    ) -> Result<Vec<String>, ForgeError> {
        let known = self.releases(ecosystem, name)?;
        let mut list: Vec<&Release> = known
            .as_ref()
            .as_ref()
            .into_iter()
            .flatten()
            .filter(|r| !r.yanked && !prerelease(&r.number) && compatible(version, &r.number))
            .filter(|r| version_key(&r.number) <= version_key(version))
            .filter(|r| least.is_none_or(|l| version_key(&r.number) > version_key(l)))
            .collect();
        list.sort_by_key(|r| std::cmp::Reverse(version_key(&r.number)));
        let mut mature = Vec::new();
        for release in list {
            let at = if ecosystem == "Go" {
                go_date(self.http, name, &release.number)?
            } else {
                release.published
            };
            if at.is_some_and(|at| !self.young(at)) {
                mature.push(release.number.clone());
            }
            if mature.len() == MAX_CHOICES {
                break;
            }
        }
        if let Some(fix) = fix {
            let closes = |v: &String| version_key(v) >= version_key(fix);
            if !mature.iter().any(closes) && compatible(version, fix) {
                mature.insert(0, fix.to_string());
            }
        }
        Ok(mature)
    }

    /// Die neueste Version mit derselben Hauptversion, die neuer ist als
    /// `version`. Mit `mature` nur, was die Wartefrist hinter sich hat oder die
    /// Lücke schließt, die `fix` nennt.
    fn better(
        &self,
        ecosystem: &str,
        name: &str,
        version: &str,
        mature: bool,
        fix: Option<&str>,
    ) -> Result<Option<String>, ForgeError> {
        let Some(newest) = self.newest(ecosystem, name, |r| compatible(version, &r.number))? else {
            return Ok(None);
        };
        if version_key(&newest) <= version_key(version) {
            return Ok(None);
        }
        if !mature {
            return Ok(Some(newest));
        }
        let choices = self.choices(ecosystem, name, &newest, Some(version), fix)?;
        Ok(choices.into_iter().next())
    }

    /// Die neueste fertige Version, für die `fits` gilt.
    fn newest(
        &self,
        ecosystem: &str,
        name: &str,
        fits: impl Fn(&Release) -> bool,
    ) -> Result<Option<String>, ForgeError> {
        let known = self.releases(ecosystem, name)?;
        Ok(known
            .as_ref()
            .as_ref()
            .into_iter()
            .flatten()
            .filter(|r| !r.yanked && !prerelease(&r.number) && fits(r))
            .max_by_key(|r| version_key(&r.number))
            .map(|r| r.number.clone()))
    }

    /// Kleinste Version je Paket, die alle bekannten Lücken schließt.
    fn fixes(
        &self,
        packages: &[LockedPackage],
    ) -> Result<BTreeMap<(String, String), String>, ForgeError> {
        let mut out: BTreeMap<(String, String), String> = BTreeMap::new();
        for hole in find_vulnerabilities(packages, self.http)? {
            let Some(fixed) = hole.fixed else { continue };
            let Some(package) = packages
                .iter()
                .find(|p| p.name == hole.package && p.version == hole.version)
            else {
                continue;
            };
            let best = out
                .entry((package.ecosystem.clone(), package.name.clone()))
                .or_insert_with(|| fixed.clone());
            if version_key(&fixed) > version_key(best) {
                *best = fixed;
            }
        }
        Ok(out)
    }

    /// Vermerkt an veralteten Paketen, was noch warten muss. Gibt es statt der
    /// neuesten eine reife Version dazwischen, ist sie das Ziel.
    pub(super) fn date(
        &self,
        ecosystem: &str,
        list: &mut [Outdated],
        locked: &[LockedPackage],
    ) -> Result<(), ForgeError> {
        let mine: Vec<LockedPackage> = locked
            .iter()
            .filter(|p| {
                list.iter()
                    .any(|o| o.kind == UpdateKind::Compatible && o.name == p.name)
            })
            .cloned()
            .collect();
        let fixes = if mine.is_empty() {
            BTreeMap::new()
        } else {
            self.fixes(&mine)?
        };
        let mut open: Vec<&mut Outdated> = list
            .iter_mut()
            .filter(|o| o.kind == UpdateKind::Compatible)
            .collect();
        let targets: Vec<LockedPackage> = open
            .iter()
            .map(|o| LockedPackage {
                ecosystem: ecosystem.into(),
                name: o.name.clone(),
                version: o.target.clone(),
                file: String::new(),
            })
            .collect();
        let findings = self.look_all(&targets.iter().collect::<Vec<_>>())?;
        for ((entry, target), finding) in open.iter_mut().zip(&targets).zip(findings) {
            let fix = fixes
                .get(&(target.ecosystem.clone(), target.name.clone()))
                .filter(|fix| version_key(&target.version) >= version_key(fix));
            entry.security = fix.is_some();
            let Finding::Young(at) = finding else {
                continue;
            };
            let choice = self.choices(
                &target.ecosystem,
                &target.name,
                &target.version,
                Some(&entry.current),
                fix.map(String::as_str),
            )?;
            match choice.into_iter().next() {
                Some(version) => {
                    entry.security =
                        fix.is_some_and(|fix| version_key(&version) >= version_key(fix));
                    entry.target = version;
                }
                None => entry.ready_on = Some((at + self.cooldown.span()).date_naive()),
            }
        }
        Ok(())
    }

    /// Prüft neue Pakete. `old` ist der Stand davor: Schließt eine junge Version
    /// eine Lücke darin, muss sie nicht warten.
    pub fn judge(
        &self,
        new: &[LockedPackage],
        old: &[LockedPackage],
    ) -> Result<Vec<Held>, ForgeError> {
        let mut unique: BTreeMap<(&str, &str, &str), &LockedPackage> = BTreeMap::new();
        for p in new {
            unique
                .entry((&p.ecosystem, &p.name, &p.version))
                .or_insert(p);
        }
        let new: Vec<&LockedPackage> = unique.into_values().collect();
        let findings = self.look_all(&new)?;

        let versioned: Vec<LockedPackage> = new
            .iter()
            .zip(&findings)
            .filter(|(p, f)| {
                !p.version.is_empty()
                    && !matches!(f, Finding::UnknownPackage | Finding::UnknownVersion)
            })
            .map(|(p, _)| (*p).clone())
            .collect();
        let mut held: Vec<Held> = Vec::new();
        let mut bad = BTreeSet::new();
        for (index, id) in find_malware(&versioned, self.http)? {
            let package = &versioned[index];
            if bad.insert(package.clone()) {
                held.push(self.hold(package, HoldReason::Malware { id }, None));
            }
        }

        let young: BTreeSet<&str> = new
            .iter()
            .zip(&findings)
            .filter(|(_, f)| matches!(f, Finding::Young(_)))
            .map(|(p, _)| p.name.as_str())
            .collect();
        let before: Vec<LockedPackage> = old
            .iter()
            .filter(|p| young.contains(p.name.as_str()))
            .cloned()
            .collect();
        let fixes = if before.is_empty() {
            BTreeMap::new()
        } else {
            self.fixes(&before)?
        };
        let fix_of = |p: &LockedPackage| {
            fixes
                .get(&(p.ecosystem.clone(), p.name.clone()))
                .map(String::as_str)
        };
        // Zusammengehörige Pakete erscheinen gleichzeitig unter derselben Nummer,
        // aber fremde Pakete mit zufällig gleicher Version dürfen nicht durchrutschen.
        let mut released: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
        for p in &new {
            let fix = fix_of(p);
            if fix.is_some_and(|fix| same(fix, &p.version)) && self.needed(p, fix)? {
                released.insert((
                    p.ecosystem.as_str(),
                    package_family(&p.ecosystem, &p.name),
                    p.version.as_str(),
                ));
            }
        }

        for (package, finding) in new.iter().zip(findings) {
            if bad.contains(*package) {
                continue;
            }
            let reason = match finding {
                Finding::Mature => continue,
                Finding::Young(_)
                    if released.contains(&(
                        package.ecosystem.as_str(),
                        package_family(&package.ecosystem, &package.name),
                        package.version.as_str(),
                    )) && self.needed(package, fix_of(package))? =>
                {
                    continue;
                }
                Finding::Young(published) => HoldReason::TooYoung {
                    published,
                    ready: published + self.cooldown.span(),
                },
                Finding::UnknownPackage => HoldReason::UnknownPackage,
                Finding::UnknownVersion => HoldReason::UnknownVersion,
                Finding::NoDate => HoldReason::NoDate,
            };
            let instead = match reason {
                HoldReason::UnknownPackage => None,
                _ if package.version.is_empty() => None,
                _ => self
                    .choices(
                        &package.ecosystem,
                        &package.name,
                        &package.version,
                        None,
                        fix_of(package),
                    )?
                    .into_iter()
                    .next(),
            };
            held.push(self.hold(package, reason, instead));
        }
        Ok(held)
    }

    /// Muss es wirklich die junge Korrektur sein, oder gibt es eine reife?
    fn needed(&self, package: &LockedPackage, fix: Option<&str>) -> Result<bool, ForgeError> {
        let Some(fix) = fix else { return Ok(true) };
        let known = self.releases(&package.ecosystem, &package.name)?;
        Ok(!known.as_ref().as_ref().into_iter().flatten().any(|r| {
            !r.yanked
                && version_key(&r.number) >= version_key(fix)
                && compatible(fix, &r.number)
                && r.published.is_some_and(|at| !self.young(at))
        }))
    }

    fn hold(&self, package: &LockedPackage, reason: HoldReason, instead: Option<String>) -> Held {
        Held {
            ecosystem: package.ecosystem.clone(),
            name: package.name.clone(),
            version: package.version.clone(),
            file: package.file.clone(),
            reason,
            instead,
        }
    }

    fn look_all(&self, packages: &[&LockedPackage]) -> Result<Vec<Finding>, ForgeError> {
        let next = AtomicUsize::new(0);
        let results: Mutex<BTreeMap<usize, Result<Finding, ForgeError>>> = Mutex::default();
        std::thread::scope(|scope| {
            for _ in 0..PARALLEL.min(packages.len()) {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(package) = packages.get(index) else {
                            break;
                        };
                        let result = self.patiently(package);
                        let failed = result.is_err();
                        results
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(index, result);
                        if failed {
                            next.store(packages.len(), Ordering::Relaxed);
                        }
                    }
                });
            }
        });
        let results = results.into_inner().unwrap_or_else(|e| e.into_inner());
        results.into_values().collect()
    }

    /// Eine kurze Störung soll keine fertige Arbeit aufhalten.
    fn patiently(&self, package: &LockedPackage) -> Result<Finding, ForgeError> {
        let first = self.look(package);
        match first {
            Err(err) if !no_registry(&err) => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                self.look(package)
            }
            other => other,
        }
    }
}

/// Was in `new` steht und in `old` nicht.
fn added(old: &[LockedPackage], new: &[LockedPackage]) -> Vec<LockedPackage> {
    let key = |p: &LockedPackage| (p.ecosystem.clone(), p.name.clone(), p.version.clone());
    let old: BTreeSet<_> = old.iter().map(key).collect();
    new.iter()
        .filter(|p| !old.contains(&key(p)))
        .cloned()
        .collect()
}

impl Cooldown {
    fn span(self) -> Duration {
        Duration::days(i64::from(self.days))
    }
}
