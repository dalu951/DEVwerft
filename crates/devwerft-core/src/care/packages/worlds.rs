//! Python, PHP, Ruby und Yarn aktualisieren (ADR-0084). Jeder Schritt läuft im
//! Probeordner. Kennt das Werkzeug eine eigene Wartefrist, hilft sie beim
//! Finden der richtigen Version. Ob etwas bleiben darf, entscheidet immer erst
//! die Prüfung danach.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use chrono::{DateTime, Duration, SecondsFormat, Utc};

use super::classic;
use super::probe::TOOLS;
use super::refresh::{
    Attempt, Bench, blocked_by_young, check_package_names, safe_pkg_arg, unreachable_registry,
};
use super::{Held, HoldReason, added};
use crate::care::deps::{DepsError, check};
use crate::care::ecosystem::Ecosystem;
use crate::care::lockfiles::{LockedPackage, declared_packages};
use crate::care::requirements;
use crate::care::tool::{Apart, DirRunner};
use crate::ecc::CommandOutput;

/// Wer die Pakete eines Ordners verwaltet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::care) enum World {
    Uv,
    Poetry,
    /// `requirements*.txt` ohne Sperrdatei daneben.
    Requirements,
    Composer,
    Bundler,
    /// Yarn 1.
    YarnClassic,
    /// Yarn ab 2.
    Yarn,
}

/// Bis wann erschienene Versionen infrage kommen.
#[derive(Debug, Clone, Default)]
pub(in crate::care) struct Limit {
    pub before: Option<DateTime<Utc>>,
    /// Schon eingespielte junge Pakete und seit wann es ihre Version gibt. Sie
    /// sollen bleiben, statt älter zu werden.
    pub stays: Vec<(String, DateTime<Utc>)>,
}

impl Limit {
    /// Als Angaben für `uv lock` und `uv pip compile`.
    pub(in crate::care) fn for_uv(&self) -> Vec<String> {
        let stamp = |at: DateTime<Utc>| at.to_rfc3339_opts(SecondsFormat::Secs, true);
        let Some(before) = self.before else {
            return Vec::new();
        };
        let mut args = vec![format!("--exclude-newer={}", stamp(before))];
        for (name, at) in &self.stays {
            // Die Grenze selbst zählt für uv nicht mehr dazu.
            let until = stamp(*at + Duration::seconds(1));
            args.push(format!("--exclude-newer-package={name}={until}"));
        }
        args
    }
}

const ROUNDS: usize = 6;
const MAX_SINGLE: usize = 60;

impl<R: DirRunner> Bench<'_, '_, R> {
    /// `None`, wenn nichts festgeschrieben ist und damit nichts veralten kann.
    pub(in crate::care) fn world(&self) -> Result<Option<World>, DepsError> {
        let has = |file: &str| self.dir.join(file).is_file();
        Ok(match self.ecosystem {
            Ecosystem::Python if has("uv.lock") => Some(World::Uv),
            Ecosystem::Python if has("poetry.lock") => Some(World::Poetry),
            Ecosystem::Python => {
                for file in ["Pipfile.lock", "pdm.lock", "pylock.toml", "pixi.lock"] {
                    if has(file) {
                        return Err(DepsError::UnknownLock(file.into()));
                    }
                }
                requirements::any(&self.dir).then_some(World::Requirements)
            }
            Ecosystem::Composer => has("composer.lock").then_some(World::Composer),
            Ecosystem::Bundler => {
                (has("Gemfile.lock") || has("gems.locked")).then_some(World::Bundler)
            }
            Ecosystem::Yarn => {
                let text = fs::read_to_string(self.dir.join("yarn.lock")).unwrap_or_default();
                Some(if text.lines().any(|l| l.trim_end() == "__metadata:") {
                    World::Yarn
                } else {
                    World::YarnClassic
                })
            }
            Ecosystem::Cargo | Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Go => None,
        })
    }

    /// Startet ein Werkzeug abgeschottet und mit eigenem Ordner für alles, was
    /// es sonst im Benutzerordner ablegt.
    pub(super) fn apart(
        &self,
        tool: &str,
        args: &[&str],
        extra: &[(&str, String)],
    ) -> Result<CommandOutput, DepsError> {
        let own = |name: &str| self.dir.join(TOOLS).join(name).display().to_string();
        let mut env: Vec<(String, String)> = [
            ("NO_COLOR", "1".to_string()),
            ("COMPOSER_HOME", own("composer")),
            ("COMPOSER_CACHE_DIR", own("composer-cache")),
            ("COMPOSER_ALLOW_SUPERUSER", "1".into()),
            ("BUNDLE_USER_HOME", own("bundle")),
            // Sonst holt sich Bundler die Fassung aus der Sperrdatei nach.
            ("BUNDLE_VERSION", "system".into()),
            ("BUNDLE_FROZEN", "false".into()),
            ("BUNDLE_DEPLOYMENT", "false".into()),
            ("POETRY_CACHE_DIR", own("poetry")),
            ("POETRY_CONFIG_DIR", own("poetry-config")),
            ("POETRY_VIRTUALENVS_CREATE", "false".into()),
            ("PYTHONDONTWRITEBYTECODE", "1".into()),
        ]
        .into_iter()
        .chain(extra.iter().map(|(name, value)| (*name, value.clone())))
        .map(|(name, value)| (name.to_string(), value))
        .collect();
        if tool == "yarn" && matches!(self.world()?, Some(World::Yarn)) {
            for (name, value) in [
                ("YARN_GLOBAL_FOLDER", own("yarn")),
                ("YARN_ENABLE_TELEMETRY", "0".into()),
                ("YARN_ENABLE_SCRIPTS", "0".into()),
                ("YARN_ENABLE_IMMUTABLE_INSTALLS", "0".into()),
            ] {
                env.push((name.into(), value));
            }
        }
        let place = Apart {
            dir: &self.dir,
            reads: self.home,
            env: &env,
        };
        self.runner
            .run_apart(&place, tool, args)
            .map_err(|err| DepsError::start(tool, err))
    }

    fn apart_ok(
        &self,
        tool: &str,
        args: &[&str],
        extra: &[(&str, String)],
    ) -> Result<(), DepsError> {
        check(tool, self.apart(tool, args, extra)?, false).map(|_| ())
    }

    /// Löst `names` (leer: alles) neu auf und schreibt die Sperrdatei.
    pub(in crate::care) fn resolve(
        &self,
        world: World,
        names: &[&str],
        limit: &Limit,
        old: &[LockedPackage],
    ) -> Result<(), DepsError> {
        match world {
            World::Uv => self.uv(names, limit, old),
            World::Poetry => {
                check_package_names("poetry", names)?;
                let mut args = vec!["update", "--lock", "--no-interaction", "--no-plugins"];
                if !names.is_empty() {
                    args.push("--");
                    args.extend(names);
                }
                let mut env = Vec::new();
                if let Some(before) = limit.before {
                    // Ab Poetry 2.4, ältere übergehen es.
                    env.push(("POETRY_SOLVER_MIN_RELEASE_AGE", days(self.now(), before)));
                    let stays: Vec<&str> = limit.stays.iter().map(|(n, _)| n.as_str()).collect();
                    if !stays.is_empty() {
                        env.push(("POETRY_SOLVER_MIN_RELEASE_AGE_EXCLUDE", stays.join(",")));
                    }
                }
                self.apart_ok("poetry", &args, &env)
            }
            World::Requirements => {
                check_package_names("pip", names)?;
                self.requirements(names, limit, old)
            }
            World::Composer => self.composer(names, limit, old),
            World::Bundler => self.bundler(names, limit),
            World::YarnClassic => {
                check_package_names("yarn", names)?;
                let mut args = vec!["upgrade", "--ignore-scripts", "--non-interactive"];
                if !names.is_empty() {
                    // Mitglieder eines Arbeitsbereichs hängen an der Wurzel.
                    args.push("--ignore-workspace-root-check");
                    args.push("--");
                    args.extend(names);
                }
                // Neu geschrieben wird dabei auch das Manifest.
                let manifest = self.dir.join("package.json");
                let before = fs::read(&manifest).ok();
                let done = self.apart_ok("yarn", &args, &[]);
                if let Some(before) = before {
                    self.put(&manifest, &before)?;
                }
                done
            }
            World::Yarn => self.yarn(names, limit),
        }
    }

    fn now(&self) -> DateTime<Utc> {
        self.inspector.now
    }

    pub(super) fn put(&self, file: &std::path::Path, content: &[u8]) -> Result<(), DepsError> {
        fs::write(file, content).map_err(|err| DepsError::Tool {
            tool: file.display().to_string(),
            message: err.to_string(),
        })
    }

    fn uv(&self, names: &[&str], limit: &Limit, old: &[LockedPackage]) -> Result<(), DepsError> {
        check_package_names("uv", names)?;
        let stay_names: Vec<&str> = limit.stays.iter().map(|(n, _)| n.as_str()).collect();
        check_package_names("uv", &stay_names)?;
        let mut args: Vec<String> = vec!["lock".into(), "--no-build".into()];
        if names.is_empty() {
            args.push("--upgrade".into());
        }
        for name in names {
            args.extend(["--upgrade-package".into(), name.to_string()]);
        }
        args.extend(limit.for_uv());
        let file = self.dir.join("uv.lock");
        let before = fs::read_to_string(&file).unwrap_or_default();
        requirements::building(&names_of(old), "--no-binary-package", args, |args| {
            check("uv", self.apart("uv", args, &[])?, false)
        })?;
        let after = fs::read_to_string(&file).unwrap_or_default();
        self.put(&file, own_options(&before, &after).as_bytes())
    }

    fn requirements(
        &self,
        names: &[&str],
        limit: &Limit,
        old: &[LockedPackage],
    ) -> Result<(), DepsError> {
        let fixes = self.inspector.fixes(old).map_err(unreachable_registry)?;
        requirements::update(
            &self.dir,
            names,
            &names_of(old),
            limit,
            |name, version| {
                let fix = fixes
                    .get(&("PyPI".to_string(), name.to_string()))
                    .map(String::as_str);
                self.inspector
                    .better("PyPI", name, version, limit.before.is_some(), fix)
                    .map_err(unreachable_registry)
            },
            |tool, args| {
                let done = self.apart(tool, args, &[])?;
                check(tool, done, false)
            },
        )
    }

    /// Composer kennt erst in neuen Fassungen eine Frist. Vorübergehende
    /// Vorgaben (`--with`) beherrschen alle, damit lassen sich zu junge
    /// Versionen durch reife ersetzen.
    fn composer(
        &self,
        names: &[&str],
        limit: &Limit,
        old: &[LockedPackage],
    ) -> Result<(), DepsError> {
        check_package_names("composer", names)?;
        let mut pins: BTreeMap<String, String> = BTreeMap::new();
        for _ in 0..ROUNDS {
            let mut args = vec![
                "update",
                "--no-install",
                "--no-scripts",
                "--no-plugins",
                "--no-interaction",
                "--no-ansi",
                // Erweiterungen zählen auf dem Server, nicht auf diesem Rechner.
                "--ignore-platform-req=ext-*",
            ];
            let with: Vec<String> = pins
                .iter()
                .filter(|(n, v)| safe_pkg_arg(n) && safe_pkg_arg(v))
                .map(|(n, v)| format!("{n}:{v}"))
                .collect();
            for pin in &with {
                args.extend(["--with", pin]);
            }
            if !names.is_empty() {
                args.push("--with-dependencies");
                args.push("--");
                args.extend(names);
            }
            let done = self.apart_ok("composer", &args, &[]);
            if pins.is_empty() {
                done?;
            } else if done.is_err() {
                break; // Die Prüfung danach nennt, was noch zu jung ist.
            }
            if limit.before.is_none() {
                break;
            }
            let held = self
                .inspector
                .judge(&added(old, &self.locked()), old)
                .map_err(unreachable_registry)?;
            let mut fresh = false;
            for h in held {
                if let (HoldReason::TooYoung { .. }, Some(version)) = (&h.reason, h.instead) {
                    fresh |= pins.insert(h.name, version.clone()) != Some(version);
                }
            }
            if !fresh {
                break;
            }
        }
        Ok(())
    }

    fn bundler(&self, names: &[&str], limit: &Limit) -> Result<(), DepsError> {
        check_package_names("bundle", names)?;
        let mut args = vec!["lock", "--update"];
        if !names.is_empty() {
            args.push("--");
            args.extend(names);
        }
        let mut env = Vec::new();
        // Ab Bundler 4, ältere übergehen es. Ausnahmen je Paket kennt es nicht.
        if let Some(before) = limit.before.filter(|_| limit.stays.is_empty()) {
            env.push(("BUNDLE_COOLDOWN", days(self.now(), before)));
        }
        let file = ["Gemfile.lock", "gems.locked"]
            .map(|f| self.dir.join(f))
            .into_iter()
            .find(|f| f.is_file())
            .unwrap_or_else(|| self.dir.join("Gemfile.lock"));
        let before = fs::read_to_string(&file).unwrap_or_default();
        self.apart_ok("bundle", &args, &env)?;
        let after = fs::read_to_string(&file).unwrap_or_default();
        self.put(&file, own_bundler(&before, &after).as_bytes())
    }

    fn yarn(&self, names: &[&str], limit: &Limit) -> Result<(), DepsError> {
        check_package_names("yarn", names)?;
        let mut args = vec!["up", "--mode=update-lockfile", "-R", "--"];
        if names.is_empty() {
            args.push("**");
        }
        args.extend(names);
        let Some(before) = limit.before else {
            return self
                .apart_ok("yarn", &args, &[("YARN_NPM_MINIMAL_AGE_GATE", "0".into())])
                .or_else(|_| self.apart_ok("yarn", &args, &[]));
        };
        let minutes = (self.now() - before).num_minutes().max(0).to_string();
        let mut env = vec![("YARN_NPM_MINIMAL_AGE_GATE", minutes)];
        if !limit.stays.is_empty() {
            let stays: Vec<&str> = limit.stays.iter().map(|(n, _)| n.as_str()).collect();
            env.push(("YARN_NPM_PREAPPROVED_PACKAGES", stays.join(",")));
        }
        match self.apart("yarn", &args, &env)? {
            // Vor 4.10 kennt Yarn die Einstellung nicht und bricht ab.
            out if !out.success && out.stdout.contains("npmMinimalAgeGate") => {
                self.apart_ok("yarn", &args, &[])
            }
            out => check("yarn", out, false).map(|_| ()),
        }
    }

    /// Aktualisiert im Probeordner und nennt, was warten muss.
    pub(super) fn renew(&self, world: World) -> Result<Vec<Held>, DepsError> {
        let mut limit = Limit {
            before: Some(self.inspector.cutoff()),
            stays: Vec::new(),
        };
        let mut first = self.all_at_once(|old| self.resolve(world, &[], &limit, old));
        if blocked_by_young(&first) || first.is_err() {
            // Vielleicht steht schon Junges im Projekt, das bleiben muss.
            limit.stays = self.young_since()?;
            if !limit.stays.is_empty() {
                first = self.all_at_once(|old| self.resolve(world, &[], &limit, old));
            }
        }
        if blocked_by_young(&first) {
            first = Ok(Attempt::Undone(Vec::new()));
        }
        let mut held = match first? {
            Attempt::Kept => Vec::new(),
            Attempt::Undone(mut held) => {
                for name in self.one_by_one(world, &limit).iter().take(MAX_SINGLE) {
                    held.extend(self.one(world, name, &limit)?);
                }
                held
            }
        };

        // Sicherheitskorrekturen warten nicht.
        let fixes = self
            .inspector
            .fixes(&self.locked())
            .map_err(unreachable_registry)?;
        for ((ecosystem, name), fixed) in fixes {
            let at = self
                .inspector
                .published(&ecosystem, &name, &fixed)
                .map_err(unreachable_registry)?;
            let Some(at) = at else { continue };
            let mut open = limit.clone();
            if self.inspector.young(at) {
                open.stays.retain(|(n, _)| *n != name);
                open.stays.push((name.clone(), at));
            }
            held.extend(self.one(world, &name, &open)?);
        }
        Ok(held)
    }

    /// Was einzeln zu versuchen bleibt. Darf nur ein Teil mit, kommt er zuerst
    /// zusammen an die Reihe.
    fn one_by_one(&self, world: World, limit: &Limit) -> Vec<String> {
        let Some(guard) = &self.guard else {
            return self.direct();
        };
        let mut names = guard.names.clone();
        if world == World::YarnClassic {
            // Yarn 1 nähme andere als eigene Abhängigkeiten auf.
            let direct = self.direct();
            names.retain(|name| direct.contains(name));
        }
        if names.is_empty() {
            return names;
        }
        let together: Vec<&str> = names.iter().map(String::as_str).collect();
        match self.attempt(|old| self.resolve(world, &together, limit, old)) {
            Ok(Attempt::Kept) => Vec::new(),
            _ => names,
        }
    }

    /// Ein einzelnes Paket. Scheitert es für sich, bleibt es, wie es war.
    fn one(&self, world: World, name: &str, limit: &Limit) -> Result<Vec<Held>, DepsError> {
        check_package_names("Pakete", &[name])?;
        let held = match self.attempt(|old| self.resolve(world, &[name], limit, old)) {
            Ok(Attempt::Undone(held)) => held,
            Err(err @ DepsError::Registry(_)) => return Err(err),
            _ => return Ok(Vec::new()),
        };
        let young = held
            .iter()
            .find(|h| h.name == name && matches!(h.reason, HoldReason::TooYoung { .. }));
        // Yarn 1 kennt keine Frist, nimmt aber eine genaue Version an.
        if let (World::YarnClassic, Some(young)) = (world, young) {
            let current = self
                .locked()
                .into_iter()
                .filter(|p| p.name == name)
                .map(|p| p.version)
                .max_by_key(|v| crate::care::security::version_key(v));
            for version in self
                .inspector
                .choices("npm", name, &young.version, current.as_deref(), None)
                .map_err(unreachable_registry)?
            {
                let pinned = self.attempt(|_| {
                    classic::pin(&self.dir, name, &version, |args| {
                        self.apart_ok("yarn", args, &[])
                    })
                });
                if matches!(pinned, Ok(Attempt::Kept)) {
                    return Ok(Vec::new());
                }
            }
        }
        Ok(held)
    }

    /// Festgeschriebene Pakete, die das Projekt selbst nennt.
    pub(super) fn direct(&self) -> Vec<String> {
        let locked: BTreeSet<String> = self.locked().into_iter().map(|p| p.name).collect();
        let named: BTreeSet<String> = declared_packages(&self.dir)
            .into_iter()
            .map(|p| p.name)
            .collect();
        named.intersection(&locked).cloned().collect()
    }

    fn young_since(&self) -> Result<Vec<(String, DateTime<Utc>)>, DepsError> {
        Ok(self
            .inspector
            .judge(&self.locked(), &[])
            .map_err(unreachable_registry)?
            .into_iter()
            .filter_map(|h| match h.reason {
                HoldReason::TooYoung { published, .. } => Some((h.name, published)),
                _ => None,
            })
            .collect())
    }
}

fn names_of(packages: &[LockedPackage]) -> Vec<String> {
    packages.iter().map(|p| p.name.clone()).collect()
}

/// Volle Tage, aufgerundet: Lieber wartet etwas einen Tag länger.
fn days(now: DateTime<Utc>, before: DateTime<Utc>) -> String {
    let minutes = (now - before).num_minutes().max(0);
    ((minutes + 24 * 60 - 1) / (24 * 60)).to_string()
}

/// uv hält die Grenze in der Sperrdatei fest und löst beim nächsten Mal ohne
/// sie alles neu auf. Dort soll nur stehen, was das Projekt selbst vorgibt.
fn own_options(before: &str, after: &str) -> String {
    let block = |text: &str| -> Option<(usize, usize)> {
        let start = text.find("[options]\n")?;
        let end = text[start..]
            .find("\n[[package]]")
            .map_or(text.len(), |i| start + i + 1);
        Some((start, end))
    };
    // Windows: uv schreibt die Datei immer mit `\n`.
    let before = before.replace("\r\n", "\n");
    let own = block(&before).map_or("", |(start, end)| &before[start..end]);
    match block(after) {
        Some((start, end)) => format!("{}{own}{}", &after[..start], &after[end..]),
        None => after.to_string(),
    }
}

/// Die Fassung von Bundler ist Sache des Projekts, nicht dieses Rechners.
fn own_bundler(before: &str, after: &str) -> String {
    const HEAD: &str = "\nBUNDLED WITH\n";
    let before = before.replace("\r\n", "\n");
    match (before.find(HEAD), after.find(HEAD)) {
        (Some(old), Some(new)) => format!("{}{}", &after[..new], &before[old..]),
        _ => after.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grenze_bleibt_nicht_in_der_sperrdatei() {
        let head = "version = 1\nrequires-python = \">=3.10\"\n\n";
        let options = "[options]\nexclude-newer = \"2026-12-20T00:00:00Z\"\n\n";
        let own = "[options]\nprerelease-mode = \"allow\"\n\n";
        let rest = "[[package]]\nname = \"a\"\n";
        let after = format!("{head}{options}{rest}");
        assert_eq!(
            own_options(&format!("{head}{rest}"), &after),
            format!("{head}{rest}")
        );
        let before = format!("{head}{own}{rest}");
        assert_eq!(own_options(&before.replace('\n', "\r\n"), &after), before);
        assert_eq!(own_options(&before, rest), rest);
    }

    #[test]
    fn bundler_fassung_bleibt() {
        let before = "GEM\n\nBUNDLED WITH\n   2.4.1\n";
        let after = "GEM\n  neu\n\nBUNDLED WITH\n  4.0.18\n";
        assert_eq!(
            own_bundler(before, after),
            "GEM\n  neu\n\nBUNDLED WITH\n   2.4.1\n"
        );
        assert_eq!(own_bundler("GEM\n", after), after);
    }

    #[test]
    fn tage_werden_aufgerundet() {
        let now = Utc::now();
        assert_eq!(days(now, now - Duration::days(3)), "3");
        assert_eq!(days(now, now - Duration::hours(49)), "3");
        assert_eq!(days(now, now), "0");
    }
}
