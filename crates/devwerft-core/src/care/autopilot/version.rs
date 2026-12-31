//! Neue Versionen vorbereiten, sobald es sich lohnt (ADR-0160). Nummer und
//! Änderungsliste liegen dann als Vorschlag bereit. Kommt etwas dazu, wächst
//! derselbe Vorschlag, und was ein Mensch daran geschrieben hat, bleibt stehen.
//! Einen Tag setzt der Autopilot nie, und er veröffentlicht nichts.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::merge::{Service, change, load};
use super::proposal::{VERSION_PREFIX, discard_branch, git, on_new_branch};
use super::store::AutopilotStore;
use super::version_text::{added, describe, title};
use crate::care::changelog;
use crate::care::release::{
    Digest, digest, extend_release, named_version, plan_with, write_release,
};
use crate::care::{
    ChangeEntry, ChangeGroup, DepsError, GitAuth, LockedPackage, RELEASE_AFTER_COMMITS,
    ReleaseError, ReleasePlan, Version, find_vulnerabilities, latest_release_tag, scan_packages,
};
use crate::forge::{
    CiState, CiStatus, Forge, ForgeError, Gate, HttpClient, NewPullRequest, PrState, PullRequest,
    PullState,
};
use crate::git::{GitError, Repo, SyncOutcome};

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;
/// So lange darf eine fertige Verbesserung höchstens liegen bleiben.
const PATIENCE: i64 = 14 * DAY;
/// Öfter wächst ein Vorschlag nicht, jedes Mal läuft die CI. Eine
/// Sicherheitskorrektur wartet nicht.
const GROW: i64 = 6 * HOUR;
/// So lange ruht alles, wenn hier etwas nicht klappte.
const AFTER_ERROR: i64 = HOUR;
const FETCH: Duration = Duration::from_secs(3 * 60);
const REMOTE: &str = "origin";

/// Warum sich eine neue Version lohnt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Why {
    /// Sie schließt eine Sicherheitslücke.
    Security,
    Many {
        count: usize,
    },
    /// Eine Verbesserung liegt schon lange bereit.
    Waiting {
        days: i64,
    },
}

/// Ein vom Autopiloten vorbereiteter Vorschlag für eine Version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnVersion {
    pub number: u64,
    pub url: String,
    pub branch: String,
    pub base: String,
    /// Der neueste Commit, den DEVwerft übertragen hat.
    pub sha: String,
    /// Der Tag, den ein Mensch später setzt, z. B. `v1.3.0`.
    pub tag: String,
    pub why: Why,
    pub opened: i64,
    /// Bis zu diesem Commit des Hauptzweigs steht alles im Text.
    covers: String,
    /// Schon genannte geschlossene Sicherheitslücken.
    #[serde(default)]
    closed: BTreeSet<String>,
    /// Ein Mensch hat am Zweig gearbeitet. Ab dann kommt nur noch etwas dazu.
    #[serde(default)]
    pub touched: bool,
    grown: i64,
    /// Zusammengeführt, aber noch ohne Tag.
    #[serde(default)]
    pub landed: bool,
    /// Lässt sich nicht ergänzen, weil er dem Hauptzweig widerspricht.
    #[serde(default)]
    pub conflict: bool,
    text: Text,
    /// Was davon beim Dienst steht, wenn es niemand geändert hat.
    said: Text,
    /// Der Stand, der diesen gerade ablöst.
    #[serde(default)]
    next: Option<Box<OwnVersion>>,
}

/// Titel und Beschreibung eines Vorschlags.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text {
    pub title: String,
    pub body: String,
}

/// Ein Vorschlag, den ein Mensch ohne Zusammenführen geschlossen hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Declined {
    previous: String,
    covers: String,
    closed: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    head: String,
    at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Versions {
    pub own: Option<OwnVersion>,
    declined: Option<Declined>,
    /// Der zuletzt beurteilte Stand des Hauptzweigs.
    seen: Option<Seen>,
    rest_until: i64,
}

/// Was dafür vom Git-Dienst dazukommt.
pub trait Counter: Service {
    fn open_pulls(&self) -> Result<Vec<PullRequest>, ForgeError>;
    fn propose(&self, pull: &NewPullRequest) -> Result<PullRequest, ForgeError>;
    fn text(&self, number: u64) -> Result<Text, ForgeError>;
    fn rewrite(&self, number: u64, text: &Text) -> Result<(), ForgeError>;
    fn say(&self, number: u64, text: &str) -> Result<(), ForgeError>;
}

impl Counter for (&dyn Forge, &str) {
    fn open_pulls(&self) -> Result<Vec<PullRequest>, ForgeError> {
        self.0.list_pull_requests(self.1, PrState::Open)
    }
    fn propose(&self, pull: &NewPullRequest) -> Result<PullRequest, ForgeError> {
        self.0.create_pull_request(self.1, pull)
    }
    fn text(&self, number: u64) -> Result<Text, ForgeError> {
        let (title, body) = self.0.pull_text(self.1, number)?;
        Ok(Text { title, body })
    }
    fn rewrite(&self, number: u64, text: &Text) -> Result<(), ForgeError> {
        self.0.rewrite_pull(self.1, number, &text.title, &text.body)
    }
    fn say(&self, number: u64, text: &str) -> Result<(), ForgeError> {
        self.0.comment_on_pull_request(self.1, number, text)
    }
}

/// Das Projekt auf diesem Rechner.
pub struct Shop<'a> {
    pub root: &'a Path,
    pub base: &'a str,
    /// Zum Holen und zum Übertragen gelten womöglich verschiedene Anmeldungen.
    pub fetch: Option<GitAuth>,
    pub push: Option<GitAuth>,
    pub http: &'a dyn HttpClient,
    /// Ein noch freier Ordner für Arbeitskopien.
    pub scratch: PathBuf,
    /// Heute, `JJJJ-MM-TT`.
    pub date: String,
}

/// Eine geschlossene Sicherheitslücke in einem Paket.
struct Closed {
    key: String,
    entry: ChangeEntry,
}

struct Weighed {
    plan: ReleasePlan,
    /// Was seit dem letzten Blick dazukam.
    fresh: Digest,
    holes: Vec<Closed>,
}

impl Weighed {
    fn secures(&self) -> bool {
        !self.holes.is_empty()
            || self
                .fresh
                .entries
                .iter()
                .any(|e| e.group == ChangeGroup::Security)
    }

    fn news(&self) -> Vec<ChangeEntry> {
        let holes = self.holes.iter().map(|h| h.entry.clone());
        let mut all: Vec<_> = holes.chain(self.fresh.entries.iter().cloned()).collect();
        all.sort_by_key(|e| e.group);
        all
    }

    fn worth(&self, now: i64) -> Option<Why> {
        if self.secures() {
            return Some(Why::Security);
        }
        if self.fresh.entries.is_empty() {
            return None;
        }
        if self.fresh.count >= RELEASE_AFTER_COMMITS {
            return Some(Why::Many {
                count: self.fresh.count,
            });
        }
        let age = now - self.fresh.oldest?;
        (age >= PATIENCE).then_some(Why::Waiting { days: age / DAY })
    }
}

/// Sieht nach, ob sich eine neue Version lohnt oder der offene Vorschlag etwas
/// braucht. Gibt einen eben angelegten Vorschlag zurück.
pub fn prepare_version(
    store: &AutopilotStore,
    project: &str,
    counter: &impl Counter,
    shop: &Shop<'_>,
    now: i64,
) -> Result<Option<OwnVersion>, String> {
    let entry = load(store, project)?;
    if !entry.settings.prepares() || now < entry.versions.rest_until {
        return Ok(None);
    }
    let mut work = Work {
        store,
        project,
        counter,
        shop,
        now,
        versions: entry.versions,
    };
    let done = work.go();
    if done.is_err() {
        work.versions.rest_until = now + AFTER_ERROR;
        work.save()?;
    }
    done
}

struct Work<'a, C> {
    store: &'a AutopilotStore,
    project: &'a str,
    counter: &'a C,
    shop: &'a Shop<'a>,
    now: i64,
    versions: Versions,
}

fn text(err: impl ToString) -> String {
    err.to_string()
}

impl<C: Counter> Work<'_, C> {
    fn go(&mut self) -> Result<Option<OwnVersion>, String> {
        let repo = Repo::open(self.shop.root).map_err(text)?;
        let Some(previous) = latest_release_tag(&repo).map_err(text)? else {
            // Nicht jedes Projekt veröffentlicht Versionen. Neue Tags holt der Lauf nach Zeitplan.
            return Ok(None);
        };
        self.forget_published(&previous)?;
        let mut gate = Gate::Free;
        if let Some(own) = self.versions.own.clone().filter(|o| !o.landed) {
            let standing = match self.counter.standing(own.number) {
                Err(ForgeError::Unsupported(_)) => return Ok(None),
                Err(ForgeError::NotFound) => {
                    self.decline(own, previous)?;
                    return Ok(None);
                }
                other => other.map_err(text)?,
            };
            match standing.state {
                PullState::Merged => {
                    self.own(|own| own.landed = true)?;
                    return Ok(None);
                }
                PullState::Closed => {
                    self.decline(own, previous)?;
                    return Ok(None);
                }
                PullState::Open => {}
            }
            // Dann hat ein Mensch etwas anderes damit vor.
            if standing.draft || standing.head != own.branch || standing.base != own.base {
                return Ok(None);
            }
            self.settle(&standing.sha)?;
            self.sync_text()?;
            gate = standing.gate;
        }

        let head = match self.counter.head(self.shop.base) {
            Err(ForgeError::Unsupported(_)) => return Ok(None),
            other => other.map_err(text)?,
        };
        let open = self.versions.own.as_ref().filter(|o| !o.landed);
        let blocked = matches!(gate, Gate::Conflict | Gate::Behind);
        if !blocked && open.is_some_and(|o| o.covers == head) {
            return Ok(None);
        }
        // Auch ohne neuen Commit wird Liegengebliebenes mit der Zeit fällig.
        let pause = if open.is_some() { GROW } else { DAY };
        let known = |seen: &Seen| seen.head == head && self.now - seen.at < pause;
        if self.versions.seen.as_ref().is_some_and(known) {
            return Ok(None);
        }
        let checks = self.counter.checks(&head).map_err(text)?;
        let green = CiStatus::from_checks(&checks).state == CiState::Success
            && !checks.iter().all(|c| c.skipped);
        if !green {
            return Ok(None);
        }
        repo.fetch_unattended(REMOTE, self.shop.fetch.as_ref(), FETCH)
            .map_err(text)?;
        let remote_base = format!("refs/remotes/{REMOTE}/{}", self.shop.base);
        if git(self.shop.root, &["rev-parse", "--verify", &remote_base]).map_err(text)? != head {
            return Ok(None); // Inzwischen kam etwas dazu, das noch niemand geprüft hat.
        }
        self.versions.seen = Some(Seen {
            head: head.clone(),
            at: self.now,
        });
        self.save()?;

        let previous = latest_release_tag(&repo).map_err(text)?.unwrap_or(previous);
        self.forget_published(&previous)?;
        let Some(weighed) = self.weigh(&repo, &head, &previous)? else {
            return Ok(None);
        };
        match self.versions.own.clone().filter(|o| !o.landed) {
            Some(own) => self.grow(&own, weighed, &head, blocked).map(|()| None),
            None => match weighed.worth(self.now) {
                Some(why) => self.open(weighed, &head, why),
                None => Ok(None),
            },
        }
    }

    /// Was seit dem letzten Release, dem Vorschlag oder der Absage dazukam.
    /// `None`, wenn es nichts vorzubereiten gibt.
    fn weigh(&self, repo: &Repo, head: &str, previous: &str) -> Result<Option<Weighed>, String> {
        let released = repo
            .tags()
            .map_err(text)?
            .into_iter()
            .find(|t| t.name == previous)
            .map(|t| t.commit)
            .ok_or_else(|| "Der letzte Versions-Tag ist verschwunden.".to_string())?;
        let own = self.versions.own.as_ref().filter(|o| !o.landed);
        let declined = self
            .versions
            .declined
            .as_ref()
            .filter(|d| d.previous == previous);
        let (since, known) = match (own, declined) {
            (Some(own), _) => (Some(own.covers.as_str()), Some(&own.closed)),
            (None, Some(declined)) => (Some(declined.covers.as_str()), Some(&declined.closed)),
            _ => (None, None),
        };
        let since = since.unwrap_or(&released);
        let fresh = digest(&repo.messages_between(Some(since), head).map_err(text)?);
        self.at(head, "stand", |copy| {
            if has_own_way(copy) {
                return Ok(None);
            }
            let all = self.closed_holes(&released, copy)?;
            let extra: Vec<ChangeEntry> = all.iter().map(|h| h.entry.clone()).collect();
            let here = Repo::open(copy).map_err(text)?;
            let plan = match plan_with(&here, &self.shop.date, &extra) {
                Ok(plan) => plan,
                Err(ReleaseError::NothingToRelease(_)) => return Ok(None),
                Err(err) => return Err(text(err)),
            };
            if plan.prepared.is_some() || plan.files.is_empty() {
                return Ok(None);
            }
            let holes = all
                .into_iter()
                .filter(|h| known.is_none_or(|k| !k.contains(&h.key)))
                .collect();
            Ok(Some(Weighed { plan, fresh, holes }))
        })
    }

    /// Lücken, die im letzten Release steckten und jetzt geschlossen sind.
    fn closed_holes(&self, released: &str, now: &Path) -> Result<Vec<Closed>, String> {
        let before = self.at(released, "release", |copy| Ok(scan_packages(copy).packages))?;
        let after = scan_packages(now).packages;
        fn name(p: &LockedPackage) -> (&str, &str) {
            (&p.ecosystem, &p.name)
        }
        let kept: BTreeSet<_> = after.iter().map(|p| (name(p), &p.version)).collect();
        let gone: Vec<LockedPackage> = before
            .into_iter()
            .filter(|p| !kept.contains(&(name(p), &p.version)))
            .collect();
        if gone.is_empty() {
            return Ok(Vec::new());
        }
        let ask = |packages: &[LockedPackage]| {
            find_vulnerabilities(packages, self.shop.http)
                .map_err(|err| format!("Schwachstellen-Datenbank nicht erreichbar: {err}"))
        };
        let mut holes = ask(&gone)?;
        if holes.is_empty() {
            return Ok(Vec::new());
        }
        let moved: BTreeSet<_> = gone.iter().map(name).collect();
        let current: Vec<LockedPackage> = after
            .iter()
            .filter(|p| moved.contains(&name(p)))
            .cloned()
            .collect();
        let left = ask(&current)?;
        holes.retain(|h| {
            !left
                .iter()
                .any(|l| (&l.id, &l.package) == (&h.id, &h.package))
        });
        let mut by_package: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for hole in holes {
            by_package.entry(hole.package).or_default().insert(hole.id);
        }
        Ok(by_package
            .into_iter()
            .map(|(package, ids)| {
                let ids: Vec<_> = ids.into_iter().collect();
                Closed {
                    key: format!("{package}:{}", ids.join(",")),
                    entry: ChangeEntry {
                        group: ChangeGroup::Security,
                        scope: None,
                        text: format!(
                            "Sicherheitslücke in `{package}` geschlossen ({})",
                            ids.join(", ")
                        ),
                        commit: String::new(),
                    },
                }
            })
            .collect())
    }

    /// Arbeitet in einer losgelösten Kopie des Stands `commit`.
    fn at<T>(
        &self,
        commit: &str,
        purpose: &str,
        work: impl FnOnce(&Path) -> Result<T, String>,
    ) -> Result<T, String> {
        let place = self.place(purpose);
        let copy = place.to_string_lossy();
        let root = self.shop.root;
        git(root, &["worktree", "add", "--detach", &copy, commit]).map_err(text)?;
        let done = work(&place);
        let removed = git(root, &["worktree", "remove", "--force", &copy]);
        let done = done?;
        removed.map_err(text)?;
        Ok(done)
    }

    fn place(&self, purpose: &str) -> PathBuf {
        let name = self.shop.scratch.file_name().unwrap_or_default();
        let name = format!("{}-{purpose}", name.to_string_lossy());
        self.shop.scratch.with_file_name(name)
    }

    /// Baut die Version auf dem Hauptzweig. Der Branch bleibt bestehen.
    fn build(&self, plan: &ReleasePlan, head: &str, branch: &str) -> Result<String, String> {
        on_new_branch(
            self.shop.root,
            head,
            branch,
            &self.place("version"),
            |repo| {
                write_release(repo, plan).map_err(as_deps)?;
                Ok(repo.commit(&title(&plan.tag))?)
            },
        )
        .map_err(text)
    }

    fn open(
        &mut self,
        weighed: Weighed,
        head: &str,
        why: Why,
    ) -> Result<Option<OwnVersion>, String> {
        let pulls = self.counter.open_pulls().map_err(text)?;
        let known = |pull: &PullRequest| {
            let branch = pull.head.rsplit(':').next().unwrap_or_default();
            branch.starts_with(VERSION_PREFIX)
        };
        if pulls.iter().any(known) {
            return Ok(None); // Den hat DEVwerft auf einem anderen Rechner angelegt.
        }
        let plan = &weighed.plan;
        let branch = format!("{VERSION_PREFIX}{}-{}", self.shop.date, self.now % DAY);
        let sha = self.build(plan, head, &branch)?;
        let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
        let pushed = Repo::open(self.shop.root)
            .and_then(|repo| repo.push_refs(REMOTE, &[refspec], false, self.shop.push.as_ref()));
        // Der Vorschlag lebt beim Dienst.
        let _ = discard_branch(self.shop.root, &branch);
        pushed.map_err(text)?;
        let words = Text {
            title: title(&plan.tag),
            body: describe(plan, why),
        };
        let pull = self
            .counter
            .propose(&NewPullRequest {
                title: words.title.clone(),
                head: branch.clone(),
                base: self.shop.base.to_string(),
                body: words.body.clone(),
            })
            .map_err(text)?;
        let own = OwnVersion {
            number: pull.number,
            url: pull.html_url,
            branch,
            base: self.shop.base.to_string(),
            sha,
            tag: plan.tag.clone(),
            why,
            opened: self.now,
            covers: head.to_string(),
            closed: self.known_holes(&weighed),
            touched: false,
            grown: self.now,
            landed: false,
            conflict: false,
            text: words.clone(),
            said: words,
            next: None,
        };
        self.versions.own = Some(own.clone());
        self.versions.declined = None;
        self.save()?;
        Ok(Some(own))
    }

    /// Alle genannten Lücken, die schon bekannten und die neuen.
    fn known_holes(&self, weighed: &Weighed) -> BTreeSet<String> {
        let own = self.versions.own.iter().filter(|o| !o.landed);
        let old = own.flat_map(|o| o.closed.iter().cloned());
        let declined = self.versions.declined.iter();
        let declined = declined.flat_map(|d| d.closed.iter().cloned());
        let new = weighed.holes.iter().map(|h| h.key.clone());
        old.chain(declined).chain(new).collect()
    }

    /// Bringt Neues in den offenen Vorschlag.
    fn grow(
        &mut self,
        own: &OwnVersion,
        weighed: Weighed,
        head: &str,
        blocked: bool,
    ) -> Result<(), String> {
        let news = weighed.news();
        if news.is_empty() && !blocked {
            return self.own(|own| own.covers = head.to_string());
        }
        if self.now - own.grown < GROW && !weighed.secures() {
            return Ok(());
        }
        let mut plan = weighed.plan.clone();
        let mut next = own.clone();
        if own.touched {
            let Some((sha, tag, notes)) = self.extend(own, &plan, head, &news)? else {
                return self.own(|own| own.conflict = true);
            };
            next.sha = sha;
            next.tag = tag;
            // Die Beschreibung nennt, was der Mensch daraus gemacht hat.
            plan.notes = notes;
        } else {
            let branch = format!("{VERSION_PREFIX}neubau-{}", self.now);
            next.sha = self.build(&plan, head, &branch)?;
            discard_branch(self.shop.root, &branch).map_err(text)?;
            next.tag = plan.tag.clone();
        }
        if weighed.secures() {
            next.why = Why::Security;
        }
        next.covers = head.to_string();
        next.closed = self.known_holes(&weighed);
        next.grown = self.now;
        next.conflict = false;
        next.text = Text {
            title: title(&next.tag),
            body: describe(
                &ReleasePlan {
                    tag: next.tag.clone(),
                    ..plan
                },
                next.why,
            ),
        };
        // Vorher vermerkt, damit DEVwerft ihn auch nach einem Absturz erkennt.
        let noted = next.clone();
        self.own(|own| own.next = Some(Box::new(noted)))?;
        if next.sha != own.sha {
            Repo::open(self.shop.root)
                .and_then(|repo| {
                    repo.replace_remote_branch(
                        REMOTE,
                        &own.branch,
                        &own.sha,
                        &next.sha,
                        self.shop.push.as_ref(),
                    )
                })
                .map_err(text)?;
        }
        self.versions.own = Some(next);
        self.save()?;
        if self.sync_text()? && !news.is_empty() {
            // Die Beschreibung ist von einem Menschen. Neues steht darunter.
            let _ = self.counter.say(own.number, &added(&news));
        }
        Ok(())
    }

    /// Ergänzt den Zweig eines Menschen: holt den Hauptzweig dazu und schreibt
    /// nur Neues in den Text. Kein Commit geht verloren. `None`, wenn das nicht
    /// ohne den Menschen geht.
    fn extend(
        &self,
        own: &OwnVersion,
        plan: &ReleasePlan,
        head: &str,
        news: &[ChangeEntry],
    ) -> Result<Option<(String, String, String)>, String> {
        let root = self.shop.root;
        let (Some(ours), Some(wanted)) = (Version::parse(&own.tag), Version::parse(&plan.version))
        else {
            return Ok(None);
        };
        let prefix = own.tag.strip_suffix(&ours.to_string()).unwrap_or("v");
        let released = plan.previous.as_deref().and_then(Version::parse);
        let branch = format!("{VERSION_PREFIX}neubau-{}", self.now);
        let copy = self.place("version");
        let made = on_new_branch(root, &own.sha, &branch, &copy, |repo| {
            match repo.merge(head)? {
                SyncOutcome::Done { .. } | SyncOutcome::UpToDate => {}
                SyncOutcome::Conflicts { .. } | SyncOutcome::Markers { .. } => return Ok(None),
            }
            // Eine andere Nummer hat ein Mensch gewählt, die bleibt.
            let (old, new) = match named_version(&copy) {
                Some(named) if named == ours => (ours, ours.max(wanted)),
                Some(named) if Some(named) > released => (named, named),
                _ => return Ok(None),
            };
            if !news.is_empty() || old != new {
                if extend_release(repo, old, new, news)
                    .map_err(as_deps)?
                    .is_none()
                {
                    return Ok(None);
                }
                repo.commit(&title(&format!("{prefix}{new}")))?;
            }
            let sha = git(&copy, &["rev-parse", "HEAD"])?;
            let log = std::fs::read_to_string(copy.join(changelog::FILE)).unwrap_or_default();
            let notes = changelog::section_text(&log, new).unwrap_or_default();
            Ok(Some((sha, format!("{prefix}{new}"), notes)))
        })
        .map_err(text)?;
        discard_branch(root, &branch).map_err(text)?;
        Ok(made)
    }

    /// Kam ein vermerkter Stand noch an, und hat jemand anderes etwas getan?
    fn settle(&mut self, there: &str) -> Result<(), String> {
        let Some(own) = self.versions.own.as_mut() else {
            return Ok(());
        };
        let before = own.clone();
        if let Some(next) = own.next.take().filter(|n| n.sha == there) {
            *own = *next;
        }
        if own.sha != there {
            own.sha = there.to_string();
            own.touched = true;
            own.conflict = false;
        }
        if *own != before {
            self.save()?;
        }
        Ok(())
    }

    /// Schreibt Titel und Beschreibung, soweit sie noch von DEVwerft sind.
    /// `true`, wenn die Beschreibung von einem Menschen ist.
    fn sync_text(&mut self) -> Result<bool, String> {
        let Some(own) = self.versions.own.clone().filter(|o| o.text != o.said) else {
            return Ok(false);
        };
        let there = self.counter.text(own.number).map_err(text)?;
        let same = |a: &str, b: &str| a.replace("\r\n", "\n").trim() == b.trim();
        let (title_ours, body_ours) = (
            same(&there.title, &own.said.title),
            same(&there.body, &own.said.body),
        );
        let wanted = Text {
            title: if title_ours {
                own.text.title.clone()
            } else {
                there.title
            },
            body: if body_ours {
                own.text.body.clone()
            } else {
                there.body
            },
        };
        if title_ours || body_ours {
            self.counter.rewrite(own.number, &wanted).map_err(text)?;
        }
        self.own(|own| own.said = own.text.clone())?;
        Ok(!body_ours)
    }

    fn decline(&mut self, own: OwnVersion, previous: String) -> Result<(), String> {
        self.versions.own = None;
        self.versions.declined = Some(Declined {
            previous,
            covers: own.covers,
            closed: own.closed,
        });
        self.save()
    }

    /// Hat ein Mensch die zusammengeführte Version veröffentlicht?
    fn forget_published(&mut self, newest: &str) -> Result<(), String> {
        let done =
            self.versions.own.as_ref().is_some_and(|own| {
                own.landed && Version::parse(newest) >= Version::parse(&own.tag)
            });
        if done {
            self.versions.own = None;
            self.save()?;
        }
        Ok(())
    }

    fn own(&mut self, work: impl FnOnce(&mut OwnVersion)) -> Result<(), String> {
        if let Some(own) = self.versions.own.as_mut() {
            work(own);
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let versions = self.versions.clone();
        change(self.store, self.project, |entry| entry.versions = versions)
    }
}

fn as_deps(err: ReleaseError) -> DepsError {
    match err {
        ReleaseError::Git(err) => err.into(),
        other => GitError::Git(other.to_string()).into(),
    }
}

/// Bereitet das Projekt seine Versionen schon mit einem eigenen Werkzeug vor?
fn has_own_way(root: &Path) -> bool {
    const FILES: [&str; 14] = [
        ".changeset/config.json",
        ".release-please-manifest.json",
        "release-please-config.json",
        ".github/release-please.yml",
        ".releaserc",
        ".releaserc.json",
        ".releaserc.yml",
        ".releaserc.yaml",
        ".releaserc.js",
        ".releaserc.cjs",
        "release.config.js",
        "release.config.cjs",
        "release.config.mjs",
        "release-plz.toml",
    ];
    FILES.iter().any(|f| root.join(f).is_file())
        || std::fs::read_to_string(root.join("package.json"))
            .is_ok_and(|text| text.contains("\"semantic-release\""))
}
