//! Spielt vor den Prüfungen die Pakete einer Arbeitskopie ein (ADR-0095).
//!
//! Anders als der Einrichtungsbefehl paralleler Agenten kann das ohne eigene
//! Einstellung und auf dem Stand eines Pull Requests geschehen. Deshalb bleiben
//! Installationsskripte aus, alles läuft abgeschottet, und was die Wartefrist
//! aufhält, wird gar nicht erst geholt.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use super::setup::install_command;
use super::{Copies, CopyError, command};
use crate::care::{Apart, DirRunner, Ecosystem, Project, detect_projects, snapshot};
use crate::ciwatch::log_excerpt;
use crate::ecc::RunError;
use crate::flow::{Check, CheckOutcome, CheckResult, detect_checks};
use crate::git::Repo;

const MAX_OUTPUT: usize = 8000;
/// So viel Ausgabe steht in der Begründung für den Menschen.
const MAX_REASON: usize = 400;
/// Mehr Pakete nennt der Hinweis zu ausgelassenen Skripten nicht.
const MAX_NAMED: usize = 8;

const UNTRUSTED: &str = "Das Projekt enthält Neues, das du noch nicht freigegeben hast. Bis dahin \
                         läuft die Einrichtung der Arbeitskopie nicht.";

/// Warum Prüfungen in dieser Kopie nicht laufen können.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// Betroffen sind nur Prüfungen dieses Teilprojekts, sonst alle.
    place: Option<(PathBuf, Ecosystem)>,
    /// Für den Menschen.
    pub why: String,
}

impl Gap {
    /// Kein Code aus der Kopie darf laufen.
    pub fn everywhere(why: impl Into<String>) -> Self {
        Self {
            place: None,
            why: why.into(),
        }
    }

    pub fn covers(&self, check: &Check) -> bool {
        self.place
            .as_ref()
            .is_none_or(|(dir, ecosystem)| *dir == check.dir && runs(*ecosystem, check))
    }
}

/// Was vor den Prüfungen herauskam.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Supply {
    pub gaps: Vec<Gap>,
    /// Der Agent hat die Paketlisten so geändert, dass sie sich nicht mehr
    /// installieren lassen. Das muss er selbst beheben.
    pub broken: Vec<CheckResult>,
}

/// Gehört die Prüfung zu dieser Paketwelt?
fn runs(ecosystem: Ecosystem, check: &Check) -> bool {
    let node = matches!(check.program.as_str(), "npm" | "pnpm" | "yarn" | "bun");
    match ecosystem {
        Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn => node,
        Ecosystem::Python => !node && !matches!(check.program.as_str(), "cargo" | "go"),
        _ => false,
    }
}

/// Befehle, die zusammen ein Teilprojekt versorgen, oder alles.
struct Unit {
    project: Option<Project>,
    commands: Vec<Vec<String>>,
}

/// Installiert, was in den Paketlisten einer Arbeitskopie steht, und nur dann
/// noch einmal, wenn sie sich geändert haben.
#[derive(Default)]
pub struct Supplier {
    /// Befehle aus den Einstellungen des Projekts. `None`: aus den Sperrdateien.
    own: Option<Vec<Vec<String>>>,
    /// Die Kopie ist mit den eigenen Befehlen schon eingerichtet. Dabei liefen
    /// auch Installationsskripte, das bleibt dann so.
    ready: bool,
    /// Stand der Paketlisten je Teilprojekt und ob die Installation klappte.
    seen: RefCell<BTreeMap<String, (u64, Option<String>)>>,
    /// Teilprojekte, deren Installation schon einmal geklappt hat.
    worked: RefCell<BTreeSet<String>>,
}

impl Copies {
    /// Versorgt eine Arbeitskopie so, wie es für das Projekt eingestellt ist,
    /// sonst nach ihren Sperrdateien.
    pub fn supplier(&self, repo: &Repo) -> Result<Supplier, CopyError> {
        Ok(Supplier {
            own: self
                .settings(repo)?
                .map(|settings| command::parse(&settings.setup))
                .transpose()?,
            ..Supplier::default()
        })
    }
}

impl Supplier {
    /// Der Einrichtungsbefehl lief in dieser Kopie schon.
    pub fn already(mut self, ready: bool) -> Self {
        self.ready = ready && self.own.as_ref().is_some_and(|own| !own.is_empty());
        self
    }

    /// `before` begrenzt, was ohne Sperrdatei geholt wird, auf Versionen, die
    /// bis dahin erschienen sind.
    pub(crate) fn supply<R: DirRunner>(
        &self,
        root: &Path,
        runner: &R,
        before: Option<&str>,
    ) -> Supply {
        let mut supply = Supply::default();
        for unit in self.units(root, before) {
            let place = unit
                .project
                .as_ref()
                .map(|p| (root.join(&p.dir), p.ecosystem));
            let key = unit
                .project
                .as_ref()
                .map(|p| format!("{:?} {}", p.ecosystem, p.dir))
                .unwrap_or_default();
            let state = state(root, unit.project.as_ref());
            let known = self.seen.borrow().get(&key).cloned();
            let failed = match known {
                Some((seen, failed)) if seen == state => failed,
                None if self.ready => {
                    self.worked.borrow_mut().insert(key.clone());
                    self.seen.borrow_mut().insert(key, (state, None));
                    continue;
                }
                _ => {
                    let failed = match self.install(root, runner, &unit, before) {
                        Ok(()) => {
                            self.worked.borrow_mut().insert(key.clone());
                            None
                        }
                        Err(failure) => {
                            if self.worked.borrow().contains(&key) && !failure.missing {
                                supply.broken.push(failure.result());
                            }
                            Some(failure.why())
                        }
                    };
                    // Danach, denn die Installation legt selbst Ordner an.
                    let state = self::state(root, unit.project.as_ref());
                    self.seen.borrow_mut().insert(key, (state, failed.clone()));
                    failed
                }
            };
            if let Some(why) = failed {
                supply.gaps.push(Gap { place, why });
            }
        }
        supply
    }

    fn units(&self, root: &Path, before: Option<&str>) -> Vec<Unit> {
        if let Some(own) = &self.own {
            return if own.is_empty() {
                Vec::new()
            } else {
                vec![Unit {
                    project: None,
                    commands: own.clone(),
                }]
            };
        }
        let checks = detect_checks(root);
        detect_projects(root)
            .into_iter()
            .filter(|project| {
                let dir = root.join(&project.dir);
                checks
                    .iter()
                    .any(|check| check.dir == dir && runs(project.ecosystem, check))
            })
            .filter_map(|project| {
                let commands = commands(root, &project, before);
                (!commands.is_empty()).then_some(Unit {
                    project: Some(project),
                    commands,
                })
            })
            .collect()
    }

    fn install<R: DirRunner>(
        &self,
        root: &Path,
        runner: &R,
        unit: &Unit,
        before: Option<&str>,
    ) -> Result<(), Failure> {
        // Der eigene Befehl kann Skripte aus dem Projekt aufrufen (ADR-0051).
        if unit.project.is_none() && crate::trust::check(root).is_err() {
            return Err(Failure {
                command: String::new(),
                missing: true,
                output: UNTRUSTED.into(),
            });
        }
        let mut env = vec![
            ("CI", "true"),
            ("npm_config_audit", "false"),
            ("npm_config_fund", "false"),
            // Nur dort sucht die Prüfung nach dem Python des Projekts.
            ("POETRY_VIRTUALENVS_IN_PROJECT", "true"),
            ("PIP_DISABLE_PIP_VERSION_CHECK", "1"),
        ];
        if !self.ready {
            env.extend([
                ("npm_config_ignore_scripts", "true"),
                // Bun wertet auf Unix den Großbuchstaben-Namen aus.
                ("NPM_CONFIG_IGNORE_SCRIPTS", "true"),
                ("YARN_IGNORE_SCRIPTS", "true"),
                ("YARN_ENABLE_SCRIPTS", "false"),
                ("COMPOSER_NO_SCRIPTS", "1"),
                // pip, uv und Poetry haben keinen generischen Ignore-Scripts-Schalter;
                // Wheels enthalten keine Installationsskripte, nur Quellpakete (`sdist`).
                ("PIP_ONLY_BINARY", ":all:"),
                ("UV_NO_BUILD", "1"),
                ("POETRY_INSTALLER_ONLY_BINARY", ":all:"),
            ]);
        }
        if let Some(before) = before {
            // Ab pip 26, ältere übergehen es.
            env.push(("PIP_UPLOADED_PRIOR_TO", before));
        }
        let env: Vec<(String, String)> = env
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        for words in &unit.commands {
            let Some((program, args)) = words.split_first() else {
                continue;
            };
            let hardened;
            let args: Vec<&str> = if self.ready {
                args.iter().map(String::as_str).collect()
            } else {
                hardened = hardened_args(program, args);
                hardened.iter().map(String::as_str).collect()
            };
            let place = Apart {
                dir: root,
                reads: root,
                env: &env,
            };
            let failure = |missing, output: String| Failure {
                command: words.join(" "),
                missing,
                output,
            };
            match runner.run_apart(&place, &program_in(root, program), &args) {
                Ok(out) if out.success => {}
                Ok(out) => {
                    let all = format!("{}\n{}", out.stdout.trim(), out.stderr.trim());
                    return Err(failure(false, all));
                }
                Err(RunError::NotFound(_)) => {
                    return Err(failure(true, format!("{program} ist nicht installiert.")));
                }
                Err(RunError::Io(text) | RunError::TimedOut(text)) => {
                    return Err(failure(true, text));
                }
            }
        }
        Ok(())
    }

    /// Hinweis an den Agenten, wenn eine Prüfung womöglich nur rot ist, weil ein
    /// Paket sein Installationsskript gebraucht hätte.
    pub(crate) fn unbuilt(&self, check: &Check) -> Option<String> {
        if self.ready || self.seen.borrow().is_empty() || !runs(Ecosystem::Npm, check) {
            return None;
        }
        let mut names = with_scripts(&check.dir.join("node_modules"));
        if names.is_empty() {
            return None;
        }
        names.truncate(MAX_NAMED);
        Some(format!(
            "Note from DEVwerft: install scripts were skipped on purpose for {}. If the failure \
             only comes from that, change nothing and say so.",
            names.join(", ")
        ))
    }
}

struct Failure {
    command: String,
    /// Es liegt am Rechner, nicht an den Paketlisten.
    missing: bool,
    output: String,
}

impl Failure {
    fn why(&self) -> String {
        if self.command.is_empty() {
            return self.output.clone();
        }
        format!(
            "Die Pakete ließen sich nicht einspielen ({}): {}",
            self.command,
            log_excerpt(self.output.trim(), MAX_REASON).trim()
        )
    }

    fn result(&self) -> CheckResult {
        CheckResult {
            name: format!("Pakete einspielen: {}", self.command),
            outcome: CheckOutcome::Failed,
            output: log_excerpt(self.output.trim(), MAX_OUTPUT),
            count: None,
        }
    }
}

/// `./einrichten.sh` und `.venv/bin/python` meinen Dateien in der Kopie.
pub(crate) fn program_in(dir: &Path, program: &str) -> String {
    if program.contains('/') {
        dir.join(program).display().to_string()
    } else {
        program.to_string()
    }
}

fn commands(root: &Path, project: &Project, before: Option<&str>) -> Vec<Vec<String>> {
    let dir = root.join(&project.dir);
    let node = matches!(
        project.ecosystem,
        Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn
    );
    if node && !wants_packages(&dir) {
        return Vec::new();
    }
    if let Some(line) = install_command(root, project) {
        return command::parse(&line).unwrap_or_default();
    }
    match project.ecosystem {
        // Ohne Sperrdatei soll auch keine entstehen: Sie sähe aus wie eine
        // Änderung des Agenten.
        Ecosystem::Npm => {
            let mut words: Vec<String> = ["npm", "install", "--no-package-lock"]
                .map(String::from)
                .to_vec();
            words.extend(before.map(|at| format!("--before={at}")));
            vec![words]
        }
        Ecosystem::Python => python_commands(root, project),
        _ => Vec::new(),
    }
}

/// Eine eigene Umgebung mit allen `requirements*.txt`. Was dort nicht steht,
/// etwa pytest, darf vom Rechner kommen.
pub(crate) fn python_commands(root: &Path, project: &Project) -> Vec<Vec<String>> {
    if project.ecosystem != Ecosystem::Python {
        return Vec::new();
    }
    let mut lists: Vec<String> = fs::read_dir(root.join(&project.dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("requirements") && name.ends_with(".txt"))
        .collect();
    if lists.is_empty() {
        return Vec::new();
    }
    lists.sort();
    let at = |path: &str| {
        if project.dir.is_empty() {
            path.to_string()
        } else {
            format!("{}/{path}", project.dir)
        }
    };
    let (python, inside) = if cfg!(windows) {
        ("python", ".venv/Scripts/python.exe")
    } else {
        ("python3", ".venv/bin/python")
    };
    let words = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let mut install = words(&[&at(inside), "-m", "pip", "install", "--quiet"]);
    for list in lists {
        install.extend(["-r".to_string(), at(&list)]);
    }
    vec![
        words(&[python, "-m", "venv", "--system-site-packages", &at(".venv")]),
        install,
    ]
}

/// Nennt das Manifest Pakete, oder ist es die Wurzel eines Arbeitsbereichs?
/// Was sich nicht lesen lässt, braucht im Zweifel welche.
fn wants_packages(dir: &Path) -> bool {
    let Some(manifest) = fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
    else {
        return true;
    };
    let filled = |key: &str| match &manifest[key] {
        serde_json::Value::Object(entries) => !entries.is_empty(),
        serde_json::Value::Array(entries) => !entries.is_empty(),
        _ => false,
    };
    [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
        "workspaces",
    ]
    .into_iter()
    .any(filled)
        || dir.join("pnpm-workspace.yaml").is_file()
}

/// Fehlen dieser Prüfung die Pakete von npm? Dann scheiterte sie, ohne dass am
/// Code etwas falsch wäre.
pub(crate) fn lacks_packages(check: &Check) -> bool {
    runs(Ecosystem::Npm, check)
        // Yarn kommt mit dieser Datei ohne den Ordner aus.
        && !["node_modules", ".pnp.cjs"]
            .iter()
            .any(|name| check.dir.join(name).exists())
        && wants_packages(&check.dir)
}

fn state(root: &Path, project: Option<&Project>) -> u64 {
    let mut hash = DefaultHasher::new();
    let projects = match project {
        Some(project) => vec![project.clone()],
        None => detect_projects(root),
    };
    for project in &projects {
        snapshot(root, project).hash(&mut hash);
        let dir = root.join(&project.dir);
        for file in ["bun.lock", "bun.lockb", ".npmrc", ".yarnrc.yml"] {
            fs::read(dir.join(file)).ok().hash(&mut hash);
        }
        for folder in ["node_modules", ".venv"] {
            dir.join(folder).is_dir().hash(&mut hash);
        }
    }
    hash.finish()
}

/// Pakete, die beim Installieren eigenen Code ausführen wollten.
fn with_scripts(modules: &Path) -> Vec<String> {
    let folders = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect()
    };
    let mut found: Vec<String> = folders(modules)
        .into_iter()
        .flat_map(|path| {
            let scope = path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('@'));
            if scope { folders(&path) } else { vec![path] }
        })
        .filter(|path| {
            path.join("binding.gyp").is_file()
                || fs::read_to_string(path.join("package.json"))
                    .ok()
                    .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                    .is_some_and(|manifest| {
                        ["preinstall", "install", "postinstall"]
                            .iter()
                            .any(|name| manifest["scripts"][name].is_string())
                    })
        })
        .filter_map(|path| {
            let name = path.strip_prefix(modules).ok()?;
            Some(name.to_string_lossy().replace('\\', "/"))
        })
        .collect();
    found.sort();
    found
}

fn tool_name(program: &str) -> String {
    let base = Path::new(program)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(program)
        .to_ascii_lowercase();
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".cmd"))
        .unwrap_or(&base)
        .to_string()
}

/// Schaltet Installationsskripte bzw. Plugins bei Werkzeugen ab, für die kein
/// reiner Umgebungsschalter genügt.
fn hardened_args(program: &str, args: &[String]) -> Vec<String> {
    let mut out = args.to_vec();
    let head_len = out.iter().position(|a| a == "--").unwrap_or(out.len());
    let head = &out[..head_len];
    let has = |flag: &str| head.iter().any(|a| a == flag);
    let extra = match tool_name(program).as_str() {
        "bun"
            if head.iter().any(|a| matches!(a.as_str(), "install" | "i"))
                && !has("--ignore-scripts") =>
        {
            Some("--ignore-scripts")
        }
        "poetry" if head.iter().any(|a| a == "install") && !has("--no-plugins") => {
            Some("--no-plugins")
        }
        _ => None,
    };
    if let Some(flag) = extra {
        out.insert(head_len, flag.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vecs(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn haertet_bun_und_poetry_argumente_ohne_duplikate() {
        assert_eq!(
            hardened_args("bun", &vecs(&["install", "--frozen-lockfile"])),
            vecs(&["install", "--frozen-lockfile", "--ignore-scripts"])
        );
        assert_eq!(
            hardened_args("/usr/bin/bun", &vecs(&["install", "--ignore-scripts"])),
            vecs(&["install", "--ignore-scripts"])
        );
        assert_eq!(
            hardened_args("poetry", &vecs(&["--directory", "api", "install"])),
            vecs(&["--directory", "api", "install", "--no-plugins"])
        );
        assert_eq!(
            hardened_args("poetry", &vecs(&["install", "--no-plugins"])),
            vecs(&["install", "--no-plugins"])
        );
        assert_eq!(
            hardened_args("bun", &vecs(&["install", "--", "pkg"])),
            vecs(&["install", "--ignore-scripts", "--", "pkg"])
        );
    }
}
