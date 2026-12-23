//! Veraltete Abhängigkeiten finden und innerhalb der erlaubten Versionsbereiche
//! aktualisieren. Sprünge auf eine neue Hauptversion werden nur angezeigt, nie
//! automatisch gemacht, weil sie Code-Änderungen brauchen können.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::ecosystem::{Ecosystem, Project};
use super::tool::DirRunner;
use crate::ecc::RunError;
use crate::git::{GitError, Repo};

#[derive(Debug, Error)]
pub enum DepsError {
    #[error("{0} ist nicht installiert")]
    ToolMissing(String),
    #[error("{tool} meldet einen Fehler: {message}")]
    Tool { tool: String, message: String },
    #[error("Für {0:?} prüft Devwerft noch nicht lokal, nutze die CI-Konfiguration")]
    Unsupported(Ecosystem),
    #[error(
        "Das Arbeitsverzeichnis hat ungesicherte Änderungen. Bitte erst committen oder verwerfen."
    )]
    DirtyWorktree,
    #[error("Es gab nichts zu aktualisieren")]
    NothingToUpdate,
    #[error(transparent)]
    Git(#[from] GitError),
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateOutcome {
    pub branch: String,
    pub commit: String,
    pub files: Vec<String>,
}

/// Prüft ein Projekt mit dem Werkzeug seines Ökosystems.
pub fn check_outdated<R: DirRunner>(
    root: &Path,
    project: &Project,
    runner: &R,
) -> Result<Vec<Outdated>, DepsError> {
    let dir = root.join(&project.dir);
    let mut list = match project.ecosystem {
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
            let out = run(
                runner,
                &dir,
                "pnpm",
                &["outdated", "--format", "json"],
                true,
            )?;
            parse_npm(&out)?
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
        other => return Err(DepsError::Unsupported(other)),
    };
    list.sort_by(|a, b| (a.kind as u8, &a.name).cmp(&(b.kind as u8, &b.name)));
    Ok(list)
}

/// Aktualisiert alle lokal unterstützten Projekte innerhalb ihrer Versionsbereiche
/// auf einem neuen Branch und committet die geänderten Dateien.
pub fn update_all<R: DirRunner>(
    repo: &Repo,
    projects: &[Project],
    branch: &str,
    runner: &R,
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
    let result = commit_updates(repo, projects, &before, runner);
    match result {
        Ok((commit, files)) => Ok(UpdateOutcome {
            branch: branch.to_string(),
            commit,
            files,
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

/// Aktualisiert alle lokal unterstützten Projekte auf dem aktuellen Branch und
/// committet die geänderten Dateien. `before` sind Pfade, die schon vorher
/// geändert oder unversioniert waren und nicht in den Commit gehören.
pub fn commit_updates<R: DirRunner>(
    repo: &Repo,
    projects: &[Project],
    before: &[String],
    runner: &R,
) -> Result<(String, Vec<String>), DepsError> {
    let root = repo.info()?.root;
    for project in projects.iter().filter(|p| p.ecosystem.local_support()) {
        let dir = root.join(&project.dir);
        match project.ecosystem {
            Ecosystem::Cargo => run(runner, &dir, "cargo", &["update"], false)?,
            Ecosystem::Npm => run(runner, &dir, "npm", &["update"], false)?,
            Ecosystem::Pnpm => run(runner, &dir, "pnpm", &["update"], false)?,
            Ecosystem::Go => {
                run(runner, &dir, "go", &["get", "-u", "./..."], false)?;
                run(runner, &dir, "go", &["mod", "tidy"], false)?
            }
            _ => continue,
        };
    }
    let files: Vec<String> = repo
        .status()?
        .into_iter()
        .map(|c| c.path)
        .filter(|p| !before.contains(p))
        .collect();
    if files.is_empty() {
        return Err(DepsError::NothingToUpdate);
    }
    repo.stage(&files.iter().map(String::as_str).collect::<Vec<_>>())?;
    let commit = repo.commit("chore(deps): Abhängigkeiten im erlaubten Bereich aktualisieren")?;
    Ok((commit, files))
}

fn run<R: DirRunner>(
    runner: &R,
    dir: &Path,
    tool: &str,
    args: &[&str],
    nonzero_ok: bool,
) -> Result<String, DepsError> {
    let out = runner.run_in(dir, tool, args).map_err(|err| match err {
        RunError::NotFound(_) => DepsError::ToolMissing(tool.to_string()),
        RunError::Io(message) | RunError::TimedOut(message) => DepsError::Tool {
            tool: tool.to_string(),
            message,
        },
    })?;
    let json_report =
        nonzero_ok && out.stdout.trim_start().starts_with('{') && !out.stdout.contains("\"error\"");
    if out.success || json_report {
        // Cargo schreibt seinen Bericht nach stderr.
        Ok(format!("{}{}", out.stdout, out.stderr))
    } else {
        let message = out
            .stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("unbekannt");
        Err(DepsError::Tool {
            tool: tool.to_string(),
            message: message.trim().to_string(),
        })
    }
}

/// `Updating foo v1.0.0 -> v1.0.1` (im Bereich) und
/// `Unchanged foo v1.0.0 (available: v2.0.0)` (neue Hauptversion).
fn parse_cargo(text: &str) -> Vec<Outdated> {
    let strip = |v: &str| v.trim_start_matches('v').to_string();
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                ["Updating", name, from, "->", to, ..] => Some(Outdated {
                    name: name.to_string(),
                    current: strip(from),
                    target: strip(to),
                    kind: UpdateKind::Compatible,
                }),
                ["Unchanged", name, from, "(available:", to] => Some(Outdated {
                    name: name.to_string(),
                    current: strip(from),
                    target: strip(to.trim_end_matches(')')),
                    kind: UpdateKind::Major,
                }),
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

/// JSON von `npm outdated --json` bzw. `pnpm outdated --format json`.
fn parse_npm(text: &str) -> Result<Vec<Outdated>, DepsError> {
    let start = text.find('{');
    let Some(start) = start else {
        return Ok(Vec::new());
    };
    let map: BTreeMap<String, NpmEntry> = serde_json::Deserializer::from_str(&text[start..])
        .into_iter()
        .next()
        .and_then(Result::ok)
        .ok_or_else(|| DepsError::Tool {
            tool: "npm".into(),
            message: "Antwort nicht lesbar".into(),
        })?;
    let mut list = Vec::new();
    for (name, entry) in map {
        let current = entry.current.unwrap_or_else(|| "fehlt".to_string());
        if let Some(wanted) = entry.wanted.filter(|w| *w != current) {
            list.push(Outdated {
                name: name.clone(),
                current: current.clone(),
                target: wanted,
                kind: UpdateKind::Compatible,
            });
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
            list.push(Outdated {
                name,
                current,
                target: latest,
                kind: UpdateKind::Major,
            });
        }
    }
    Ok(list)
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
            list.push(Outdated {
                name: module.path,
                current: module.version.trim_start_matches('v').to_string(),
                target: update.version.trim_start_matches('v').to_string(),
                kind: UpdateKind::Compatible,
            });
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
