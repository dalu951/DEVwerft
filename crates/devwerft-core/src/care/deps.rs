//! Veraltete Abhängigkeiten finden und innerhalb der erlaubten Versionsbereiche
//! aktualisieren. Sprünge auf eine neue Hauptversion werden nur angezeigt, nie
//! automatisch gemacht, weil sie Code-Änderungen brauchen können.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::ecosystem::{Ecosystem, Project};
use super::lockfiles::locked_in;
use super::npm::npm;
use super::packages::{Held, Inspector, Scope, explain_all, refresh, survey};
use super::security::version_key;
use super::tool::DirRunner;
use crate::ecc::{CommandOutput, RunError};
use crate::git::{GitError, Repo};

/// Steht als Stand, wenn ein Paket nicht installiert ist.
const MISSING: &str = "fehlt";

#[derive(Debug, Error)]
pub enum DepsError {
    #[error("{0} ist nicht installiert")]
    ToolMissing(String),
    #[error("{tool} meldet einen Fehler: {message}")]
    Tool { tool: String, message: String },
    /// Eine Datei, die sich lesen, aber nicht erneuern lässt.
    #[error("{0} kann DEVwerft noch nicht aktualisieren")]
    UnknownLock(String),
    #[error(
        "Das Arbeitsverzeichnis hat ungesicherte Änderungen. Bitte erst committen oder verwerfen."
    )]
    DirtyWorktree,
    #[error("Es gab nichts zu aktualisieren")]
    NothingToUpdate,
    /// Alles, was neu wäre, muss noch warten.
    #[error("Noch nichts übernommen: {}", explain_all(.0))]
    Waiting(Vec<Held>),
    #[error("Neue Pakete ließen sich nicht prüfen, deshalb bleibt alles, wie es ist: {0}")]
    Registry(String),
    #[error(transparent)]
    Git(#[from] GitError),
}

impl DepsError {
    pub(super) fn start(tool: &str, err: RunError) -> Self {
        match err {
            RunError::NotFound(_) => Self::ToolMissing(tool.to_string()),
            RunError::Io(message) | RunError::TimedOut(message) => Self::Tool {
                tool: tool.to_string(),
                message,
            },
        }
    }
}

/// Art der Aktualisierung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateKind {
    /// Passt in den erlaubten Versionsbereich, wird mit „Aktualisieren“ übernommen.
    Compatible,
    /// Neue Hauptversion, braucht eine bewusste Änderung am Manifest.
    Major,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outdated {
    pub name: String,
    pub current: String,
    /// Zielversion: bei `Compatible` die neue Version im Bereich, bei `Major` die neueste.
    pub target: String,
    pub kind: UpdateKind,
    /// Die neue Version ist noch zu jung, ab diesem Tag kommt sie infrage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready_on: Option<NaiveDate>,
    /// Schließt eine bekannte Sicherheitslücke und muss deshalb nicht warten.
    pub security: bool,
}

impl Outdated {
    /// Kommt mit dem nächsten Aktualisieren ins Projekt.
    pub fn ready(&self) -> bool {
        self.kind == UpdateKind::Compatible && self.ready_on.is_none()
    }

    pub(super) fn new(name: String, current: String, target: String, kind: UpdateKind) -> Self {
        Self {
            name,
            current,
            target,
            kind,
            ready_on: None,
            security: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateOutcome {
    pub branch: String,
    pub commit: String,
    pub files: Vec<String>,
    /// Was noch warten muss oder gar nicht infrage kommt.
    pub held: Vec<Held>,
    pub skipped: Vec<Skipped>,
}

/// Ein Teil des Projekts, der sich nicht aktualisieren ließ. Die anderen
/// kommen trotzdem dran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    pub project: Project,
    pub reason: String,
}

/// Schreibt das Projekt seine Versionen fest? Sonst holt jede Installation von
/// selbst das Neueste, und es gibt nichts zu aktualisieren.
pub fn is_pinned(root: &Path, project: &Project) -> bool {
    !project.ecosystem.needs_probe() || !locked_in(&root.join(&project.dir)).is_empty()
}

/// Prüft ein Projekt mit dem Werkzeug seines Ökosystems und nennt, was wegen
/// der Wartefrist noch nicht infrage kommt.
pub fn check_outdated<R: DirRunner>(
    root: &Path,
    project: &Project,
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<Vec<Outdated>, DepsError> {
    let mut list = if project.ecosystem.needs_probe() {
        survey(root, project, runner, inspector)?
    } else {
        outdated(root, project, runner)?
    };
    let locked = locked_in(&root.join(&project.dir));
    // Ohne `node_modules` kennt npm keinen Stand, die Sperrdatei schon.
    for entry in list.iter_mut().filter(|o| o.current == MISSING) {
        let versions = locked.iter().filter(|p| p.name == entry.name);
        if let Some(newest) = versions.max_by_key(|p| version_key(&p.version)) {
            entry.current = newest.version.clone();
        }
    }
    list.retain(|o| o.current != o.target);
    inspector
        .date(osv_name(project.ecosystem), &mut list, &locked)
        .map_err(|err| DepsError::Registry(err.to_string()))?;
    list.sort_by(|a, b| (a.kind as u8, &a.name).cmp(&(b.kind as u8, &b.name)));
    Ok(list)
}

pub(super) fn osv_name(ecosystem: Ecosystem) -> &'static str {
    match ecosystem {
        Ecosystem::Cargo => "crates.io",
        Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn => "npm",
        Ecosystem::Go => "Go",
        Ecosystem::Python => "PyPI",
        Ecosystem::Composer => "Packagist",
        Ecosystem::Bundler => "RubyGems",
    }
}

/// Was das Werkzeug als veraltet meldet, ohne Rücksicht auf die Wartefrist.
pub(super) fn outdated<R: DirRunner>(
    root: &Path,
    project: &Project,
    runner: &R,
) -> Result<Vec<Outdated>, DepsError> {
    let dir = root.join(&project.dir);
    Ok(match project.ecosystem {
        Ecosystem::Cargo => {
            let out = run(
                runner,
                &dir,
                "cargo",
                &["update", "--dry-run", "--verbose"],
                false,
            )?;
            parse_cargo(&out)
        }
        Ecosystem::Npm => {
            // `npm outdated` endet mit Status 1, sobald etwas veraltet ist.
            let out = run(runner, &dir, "npm", &["outdated", "--json"], true)?;
            parse_npm(&out)?
        }
        Ecosystem::Pnpm => {
            // Anders als bei npm ist `wanted` hier nur der Stand der
            // Sperrdatei. Was der Bereich zulässt, sagt erst `--compatible`.
            let call = |extra: &[&str]| {
                let args = [&["outdated", "--format", "json"], extra].concat();
                run(runner, &dir, "pnpm", &args, true)
            };
            parse_pnpm(&call(&["--compatible"])?, &call(&[])?)?
        }
        Ecosystem::Go => {
            let out = run(
                runner,
                &dir,
                "go",
                &["list", "-u", "-m", "-json", "all"],
                false,
            )?;
            parse_go(&out)?
        }
        // Diese löst `survey` in einem Probeordner auf.
        Ecosystem::Yarn | Ecosystem::Python | Ecosystem::Composer | Ecosystem::Bundler => {
            Vec::new()
        }
    })
}

/// Aktualisiert alle Projekte innerhalb ihrer Versionsbereiche
/// auf einem neuen Branch und committet die geänderten Dateien.
pub fn update_all<R: DirRunner>(
    repo: &Repo,
    projects: &[Project],
    branch: &str,
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<UpdateOutcome, DepsError> {
    let root = repo.info()?.root;
    let dirty = repo.status()?.iter().any(|c| {
        c.staged.is_some()
            || c.unstaged
                .is_some_and(|k| k != crate::git::ChangeKind::Untracked)
    });
    if dirty {
        return Err(DepsError::DirtyWorktree);
    }
    let before: Vec<String> = repo.status()?.into_iter().map(|c| c.path).collect();
    let previous = repo
        .info()?
        .head_branch
        .ok_or_else(|| GitError::Git("Kein aktueller Branch (losgelöster HEAD)".into()))?;

    repo.create_branch(branch, true)?;
    let result = commit_updates(repo, projects, &before, runner, inspector);
    match result {
        Ok(updated) => Ok(UpdateOutcome {
            branch: branch.to_string(),
            commit: updated.commit,
            files: updated.files,
            held: updated.held,
            skipped: updated.skipped,
        }),
        Err(err) => {
            // Zurück auf den vorherigen Stand: neue Dateien entfernen, Änderungen
            // verwerfen, Branch löschen.
            for change in repo.status()? {
                if !before.contains(&change.path)
                    && change.unstaged == Some(crate::git::ChangeKind::Untracked)
                {
                    let _ = std::fs::remove_file(root.join(&change.path));
                }
            }
            repo.abandon_branch(branch, &previous)?;
            Err(err)
        }
    }
}

/// Ergebnis von [`commit_updates`].
#[derive(Debug)]
pub struct Updated {
    pub commit: String,
    pub files: Vec<String>,
    pub held: Vec<Held>,
    pub skipped: Vec<Skipped>,
}

/// Aktualisiert alle Projekte auf dem aktuellen Branch und
/// committet die geänderten Dateien. Zu junge Versionen bleiben draußen, außer
/// sie schließen eine bekannte Lücke (ADR-0052). `before` sind Pfade, die schon
/// vorher geändert oder unversioniert waren und nicht in den Commit gehören.
/// Fehlt für einen Teil das Werkzeug, bleibt er zurück und steht in `skipped`.
pub fn commit_updates<R: DirRunner>(
    repo: &Repo,
    projects: &[Project],
    before: &[String],
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<Updated, DepsError> {
    commit_updates_within(repo, projects, before, runner, inspector, &Scope::default())
}

/// Wie [`commit_updates`], aber nur mit dem, was `scope` erlaubt.
pub fn commit_updates_within<R: DirRunner>(
    repo: &Repo,
    projects: &[Project],
    before: &[String],
    runner: &R,
    inspector: &Inspector<'_>,
    scope: &Scope,
) -> Result<Updated, DepsError> {
    let root = repo.info()?.root;
    let mut held = Vec::new();
    let mut failures = Vec::new();
    for project in projects {
        let clean: Vec<String> = repo.status()?.into_iter().map(|c| c.path).collect();
        match refresh(&root, project, runner, inspector, scope) {
            Ok(more) => held.extend(more),
            Err(err) => {
                // Sperrdateien hat `refresh` zurückgesetzt, Neues bleibt sonst liegen.
                for change in repo.status()? {
                    if !clean.contains(&change.path)
                        && change.unstaged == Some(crate::git::ChangeKind::Untracked)
                    {
                        let _ = std::fs::remove_file(root.join(&change.path));
                    }
                }
                failures.push((project, err));
            }
        }
    }
    let files: Vec<String> = repo
        .status()?
        .into_iter()
        .map(|c| c.path)
        .filter(|p| !before.contains(p))
        .collect();
    if files.is_empty() {
        if let Some((_, err)) = failures.into_iter().next() {
            return Err(err);
        }
        return Err(if held.is_empty() {
            DepsError::NothingToUpdate
        } else {
            DepsError::Waiting(held)
        });
    }
    repo.stage(&files.iter().map(String::as_str).collect::<Vec<_>>())?;
    let commit = repo.commit("chore(deps): Abhängigkeiten im erlaubten Bereich aktualisieren")?;
    Ok(Updated {
        commit,
        files,
        held,
        skipped: failures
            .into_iter()
            .map(|(project, err)| Skipped {
                project: project.clone(),
                reason: err.to_string(),
            })
            .collect(),
    })
}

pub(super) fn run<R: DirRunner>(
    runner: &R,
    dir: &Path,
    tool: &str,
    args: &[&str],
    nonzero_ok: bool,
) -> Result<String, DepsError> {
    let out = if tool == "npm" {
        npm(runner, dir, args)
    } else {
        runner.run_in(dir, tool, args)
    }
    .map_err(|err| DepsError::start(tool, err))?;
    check(tool, out, nonzero_ok)
}

/// Der ganze Bericht eines Werkzeugs oder sein Fehler.
pub(super) fn check(tool: &str, out: CommandOutput, nonzero_ok: bool) -> Result<String, DepsError> {
    let json_report =
        nonzero_ok && out.stdout.trim_start().starts_with('{') && !out.stdout.contains("\"error\"");
    if out.success || json_report {
        // Cargo schreibt seinen Bericht nach stderr.
        Ok(format!("{}{}", out.stdout, out.stderr))
    } else {
        let message = reason(&out.stderr, &out.stdout).unwrap_or("unbekannt");
        Err(DepsError::Tool {
            tool: tool.to_string(),
            message: message.to_string(),
        })
    }
}

/// Die Zeile, die den Fehler nennt. Die meisten Werkzeuge hängen danach noch
/// Hinweise an, pnpm und Yarn schreiben alles nach stdout.
fn reason<'a>(stderr: &'a str, stdout: &'a str) -> Option<&'a str> {
    let named = |line: &'a str| -> Option<&'a str> {
        let line = line.trim();
        if let Some(yarn) = line.strip_prefix("➤ YN") {
            // `➤ YN0035: │ Text`, YN0000 sind Überschriften.
            return yarn
                .split_once('│')
                .filter(|_| !yarn.starts_with("0000"))
                .map(|(_, text)| text.trim());
        }
        let hit = line.contains("ERR_PNPM_")
            || (line.starts_with("npm error ") && !line.starts_with("npm error code"))
            // Composer, Bundler
            || line.starts_with("- Root composer.json requires")
            || line.starts_with("Could not find");
        hit.then_some(line)
    };
    let last = |text: &'a str| text.lines().map(str::trim).rev().find(|l| !l.is_empty());
    stderr
        .lines()
        .chain(stdout.lines())
        .find_map(named)
        .or_else(|| last(stderr))
        .or_else(|| last(stdout))
}

/// `Updating foo v1.0.0 -> v1.0.1` (im Bereich) und
/// `Unchanged foo v1.0.0 (available: v2.0.0)` (neue Hauptversion).
fn parse_cargo(text: &str) -> Vec<Outdated> {
    let strip = |v: &str| v.trim_start_matches('v').to_string();
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["Updating", name, from, "->", to, ..] => Some(Outdated::new(
                    name.to_string(),
                    strip(from),
                    strip(to),
                    UpdateKind::Compatible,
                )),
                ["Unchanged", name, from, "(available:", to] => Some(Outdated::new(
                    name.to_string(),
                    strip(from),
                    strip(to.trim_end_matches(')')),
                    UpdateKind::Major,
                )),
                _ => None,
            }
        })
        .collect()
}

#[derive(Deserialize)]
struct NpmEntry {
    #[serde(default)]
    current: Option<String>,
    #[serde(default)]
    wanted: Option<String>,
    #[serde(default)]
    latest: Option<String>,
}

fn npm_entries(text: &str, tool: &str) -> Result<BTreeMap<String, NpmEntry>, DepsError> {
    let Some(start) = text.find('{') else {
        return Ok(BTreeMap::new());
    };
    serde_json::Deserializer::from_str(&text[start..])
        .into_iter()
        .next()
        .and_then(Result::ok)
        .ok_or_else(|| DepsError::Tool {
            tool: tool.into(),
            message: "Antwort nicht lesbar".into(),
        })
}

/// JSON von `pnpm outdated --format json`, einmal mit `--compatible` und einmal
/// ohne.
fn parse_pnpm(compatible: &str, all: &str) -> Result<Vec<Outdated>, DepsError> {
    let mut list = Vec::new();
    let mut reachable = BTreeMap::new();
    for (name, entry) in npm_entries(compatible, "pnpm")? {
        let (Some(current), Some(target)) = (entry.wanted.or(entry.current), entry.latest) else {
            continue;
        };
        reachable.insert(name.clone(), target.clone());
        if target != current {
            list.push(Outdated::new(name, current, target, UpdateKind::Compatible));
        }
    }
    for (name, entry) in npm_entries(all, "pnpm")? {
        let (Some(current), Some(latest)) = (entry.wanted.or(entry.current), entry.latest) else {
            continue;
        };
        let nearest = reachable.get(&name).unwrap_or(&current);
        if major(&latest) != major(nearest) {
            list.push(Outdated::new(name, current, latest, UpdateKind::Major));
        }
    }
    Ok(list)
}

/// JSON von `npm outdated --json`.
fn parse_npm(text: &str) -> Result<Vec<Outdated>, DepsError> {
    Ok(npm_list(npm_entries(text, "npm")?))
}

fn npm_list(entries: BTreeMap<String, NpmEntry>) -> Vec<Outdated> {
    let mut list = Vec::new();
    for (name, entry) in entries {
        let current = entry.current.unwrap_or_else(|| MISSING.to_string());
        if let Some(wanted) = entry.wanted.filter(|w| *w != current) {
            list.push(Outdated::new(
                name.clone(),
                current.clone(),
                wanted,
                UpdateKind::Compatible,
            ));
        }
        let wanted_or_current = list
            .last()
            .filter(|o| o.name == name)
            .map(|o| o.target.clone())
            .unwrap_or_else(|| current.clone());
        if let Some(latest) = entry
            .latest
            .filter(|l| *l != wanted_or_current && major(l) != major(&wanted_or_current))
        {
            list.push(Outdated::new(name, current, latest, UpdateKind::Major));
        }
    }
    list
}

/// Zeilen aus `yarn outdated --json` von Yarn 1. Die Tabelle fehlt, wenn alles
/// aktuell ist. Was nicht aus dem Verzeichnis kommt, heißt dort „exotic“.
pub(super) fn parse_yarn(text: &str) -> Result<Vec<Outdated>, DepsError> {
    #[derive(Deserialize)]
    struct Line {
        #[serde(rename = "type")]
        kind: String,
        data: serde_json::Value,
    }
    let mut entries = BTreeMap::new();
    for line in text.lines() {
        let Ok(line) = serde_json::from_str::<Line>(line) else {
            continue;
        };
        if line.kind != "table" {
            continue;
        }
        for row in line.data["body"].as_array().into_iter().flatten() {
            let cell = |i: usize| {
                row[i]
                    .as_str()
                    .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
                    .map(String::from)
            };
            if let (Some(name), Some(_)) = (row[0].as_str(), cell(1)) {
                entries.insert(
                    name.to_string(),
                    NpmEntry {
                        current: cell(1),
                        wanted: cell(2),
                        latest: cell(3),
                    },
                );
            }
        }
    }
    Ok(npm_list(entries))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoModule {
    path: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    main: bool,
    #[serde(default)]
    indirect: bool,
    #[serde(default)]
    update: Option<GoUpdate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoUpdate {
    version: String,
}

/// Strom von JSON-Objekten aus `go list -u -m -json all`, nur direkte Abhängigkeiten.
fn parse_go(text: &str) -> Result<Vec<Outdated>, DepsError> {
    let mut list = Vec::new();
    for module in serde_json::Deserializer::from_str(text).into_iter::<GoModule>() {
        let module = module.map_err(|e| DepsError::Tool {
            tool: "go".into(),
            message: e.to_string(),
        })?;
        if module.main || module.indirect {
            continue;
        }
        if let Some(update) = module.update {
            list.push(Outdated::new(
                module.path,
                module.version.trim_start_matches('v').to_string(),
                update.version.trim_start_matches('v').to_string(),
                UpdateKind::Compatible,
            ));
        }
    }
    Ok(list)
}

fn major(version: &str) -> &str {
    version.split('.').next().unwrap_or(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_bericht_wird_gelesen() {
        let text = "    Updating crates.io index\n     Locking 1 package\n    Updating serde v1.0.200 -> v1.0.210\n   Unchanged keyring v3.6.3 (available: v4.2.0)\nwarning: not updating lockfile due to dry run\n";
        let list = parse_cargo(text);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "serde");
        assert_eq!(list[0].target, "1.0.210");
        assert_eq!(list[0].kind, UpdateKind::Compatible);
        assert_eq!(list[1].kind, UpdateKind::Major);
        assert_eq!(list[1].target, "4.2.0");
    }

    #[test]
    fn pnpm_nennt_was_der_bereich_zulaesst() {
        // Antworten von pnpm 10.28 zu `"lodash": "^4.17.15"` und `"vite": "^7"`.
        let compatible = r#"{"lodash": {"latest": "4.18.1", "wanted": "4.17.15"}}"#;
        let all = r#"{"lodash": {"latest": "4.18.1", "wanted": "4.17.15"},
                      "vite": {"current": "7.0.0", "latest": "8.0.0", "wanted": "7.0.0"}}"#;
        let list: Vec<_> = parse_pnpm(compatible, all)
            .unwrap()
            .into_iter()
            .map(|o| (o.name, o.current, o.target, o.kind))
            .collect();
        let row = |n: &str, c: &str, t: &str, k| (n.to_string(), c.to_string(), t.to_string(), k);
        assert_eq!(
            list,
            [
                row("lodash", "4.17.15", "4.18.1", UpdateKind::Compatible),
                row("vite", "7.0.0", "8.0.0", UpdateKind::Major),
            ]
        );
        assert!(parse_pnpm("", "").unwrap().is_empty());
    }

    #[test]
    fn fehlermeldung_nennt_den_grund_statt_des_letzten_hinweises() {
        let npm = "npm error code ETARGET\nnpm error notarget No matching version found for a@9\nnpm error A complete log of this run can be found in: /x\n";
        assert!(reason(npm, "").unwrap().contains("No matching version"));
        let pnpm = "Progress: resolved 1\n ERR_PNPM_NO_MATURE_MATCHING_VERSION  Version 1 of a\n\nIf you want\n";
        assert!(reason("", pnpm).unwrap().starts_with("ERR_PNPM_NO_MATURE"));
        assert_eq!(
            reason("error: kaputt\n\n", "Hinweis\n"),
            Some("error: kaputt")
        );
        assert_eq!(reason("\n", "zuletzt\n"), Some("zuletzt"));
        assert_eq!(reason("\n", ""), None);
        // Yarn 4.19, Bundler 4.1 und Composer 2.11
        let yarn = "➤ YN0000: ┌ Resolution step\n➤ YN0035: │ nixda@npm:^1: Package not found\n➤ YN0035: │   Response Code: 404\n➤ YN0000: · Failed with errors\n";
        assert_eq!(reason("", yarn), Some("nixda@npm:^1: Package not found"));
        let bundler = "Could not find gem 'nixda' in rubygems repository\nhttps://rubygems.org/ or installed locally.\n";
        assert!(reason(bundler, "").unwrap().contains("nixda"));
        let composer = "  Problem 1\n    - Root composer.json requires nixda/x, it could not be found in any version, there may be a typo in the package name.\n\nPotential causes:\n - A typo\n";
        assert!(reason(composer, "").unwrap().contains("nixda/x"));
    }

    #[test]
    fn npm_trennt_bereich_und_hauptversion() {
        let text = r#"{
          "vite": {"current": "8.0.1", "wanted": "8.0.16", "latest": "8.0.16"},
          "typescript": {"current": "6.0.3", "wanted": "6.0.3", "latest": "7.1.2"},
          "svelte": {"current": "5.1.0", "wanted": "5.2.0", "latest": "6.0.0"}
        }"#;
        let list = parse_npm(text).unwrap();
        let find =
            |n: &str, k: UpdateKind| list.iter().find(|o| o.name == n && o.kind == k).cloned();
        assert_eq!(
            find("vite", UpdateKind::Compatible).unwrap().target,
            "8.0.16"
        );
        assert!(find("vite", UpdateKind::Major).is_none());
        assert_eq!(
            find("typescript", UpdateKind::Major).unwrap().target,
            "7.1.2"
        );
        assert!(find("typescript", UpdateKind::Compatible).is_none());
        assert!(find("svelte", UpdateKind::Compatible).is_some());
        assert!(find("svelte", UpdateKind::Major).is_some());
    }

    #[test]
    fn npm_ohne_veraltete_pakete_ist_leer() {
        assert!(parse_npm("").unwrap().is_empty());
        assert!(parse_npm("{}").unwrap().is_empty());
    }

    #[test]
    fn go_zeigt_nur_direkte_abhaengigkeiten() {
        let text = r#"{"Path":"example.org/app","Main":true}
{"Path":"github.com/a/b","Version":"v1.2.0","Update":{"Version":"v1.3.0"}}
{"Path":"github.com/c/d","Version":"v0.1.0","Indirect":true,"Update":{"Version":"v0.2.0"}}
{"Path":"github.com/e/f","Version":"v2.0.0"}"#;
        let list = parse_go(text).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "github.com/a/b");
        assert_eq!(list[0].target, "1.3.0");
    }
}
