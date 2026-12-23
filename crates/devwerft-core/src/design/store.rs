//! Lesen, Schreiben und frühere Fassungen des Designs im Projektordner.

use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;

use super::DesignError;
use super::brief::agents_section;
use super::choice::DesignChoice;
use super::tokens::{
    self, END, ParsedCss, START, Tokens, choice_fingerprint, fingerprint, normalize,
};
use crate::git::Repo;
use crate::learn::{RULES_FILE, link_claude_md};
use crate::storage::{with_path_lock, write_atomic};

pub const DESIGN_DIR: &str = "design";
pub const CHOICE_FILE: &str = "design/design.json";
pub const CSS_FILE: &str = "design/tokens.css";
pub const JSON_FILE: &str = "design/tokens.json";

const SECTION_START: &str = "<!-- devwerft:design:anfang (von DEVwerft gepflegt) -->";
const SECTION_END: &str = "<!-- devwerft:design:ende -->";
const MAX_VERSIONS: usize = 12;

/// Die Wahl des Projekts, `None` ohne Design.
pub fn load(root: &Path) -> Result<Option<DesignChoice>, DesignError> {
    guard_dir(root)?;
    let text = match fs::read_to_string(root.join(CHOICE_FILE)) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    parse_choice(&text).map(Some)
}

fn parse_choice(text: &str) -> Result<DesignChoice, DesignError> {
    let choice: DesignChoice = serde_json::from_str(text).map_err(|err| {
        DesignError::Invalid(format!(
            "{err}. Gültiges JSON mit diesen Werten ist erlaubt: {}",
            super::choice::allowed_values()
        ))
    })?;
    choice.validate()?;
    Ok(choice)
}

/// Ein fremdes Repository könnte `design` auf einen Ordner außerhalb zeigen lassen.
fn guard_dir(root: &Path) -> Result<(), DesignError> {
    match fs::symlink_metadata(root.join(DESIGN_DIR)) {
        Ok(meta) if !meta.is_dir() => Err(DesignError::Outside),
        _ => Ok(()),
    }
}

/// Schreibt Wahl, erzeugte Dateien und den Abschnitt in der `AGENTS.md`.
pub fn write(root: &Path, choice: &DesignChoice) -> Result<(), DesignError> {
    choice.validate()?;
    guard_dir(root)?;
    with_path_lock(&root.join(CHOICE_FILE), || {
        let json = serde_json::to_string_pretty(choice).map_err(io::Error::other)? + "\n";
        write_changed(&root.join(CHOICE_FILE), &json)?;
        write_generated(root, choice)?;
        write_agents(root)?;
        Ok(())
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SaveResult {
    /// Commit mit genau dieser Designänderung, falls das Projekt einen zulässt.
    pub commit: Option<String>,
}

/// Speichert die Wahl und hält sie als eigenen Commit fest. So stört sie keinen
/// Ablauf, der ein sauberes Projekt braucht, und lässt sich zurückholen.
/// Andere offene Änderungen bleiben, wie sie sind.
pub fn save(root: &Path, choice: &DesignChoice) -> Result<SaveResult, DesignError> {
    let repo = Repo::open(root).ok();
    let prefix = repo.as_ref().and_then(|r| prefix_in_repo(r, root));
    let dirty: Vec<String> = repo
        .as_ref()
        .and_then(|r| r.status().ok())
        .unwrap_or_default()
        .into_iter()
        .map(|c| c.path)
        .collect();
    write(root, choice)?;
    let (Some(repo), Some(prefix)) = (repo, prefix) else {
        return Ok(SaveResult { commit: None });
    };
    let paths: Vec<String> = [CHOICE_FILE, CSS_FILE, JSON_FILE]
        .map(|p| format!("{prefix}{p}"))
        .into_iter()
        .chain(
            // Fremde offene Änderungen an diesen Dateien nicht mitcommitten.
            [RULES_FILE, "CLAUDE.md"]
                .map(|p| format!("{prefix}{p}"))
                .into_iter()
                .filter(|p| !dirty.contains(p)),
        )
        .collect();
    let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
    // Gespeichert ist das Design schon; ein Problem mit Git ändert daran nichts.
    let commit = repo
        .commit_only(&refs, "style: Design angepasst")
        .unwrap_or_default();
    Ok(SaveResult { commit })
}

/// Lage des Projekts im Repository, z. B. `""` oder `"apps/web/"`.
fn prefix_in_repo(repo: &Repo, root: &Path) -> Option<String> {
    let top = repo.info().ok()?.root.canonicalize().ok()?;
    let here = root.canonicalize().ok()?;
    let relative = here.strip_prefix(top).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(if parts.is_empty() {
        String::new()
    } else {
        parts.join("/") + "/"
    })
}

/// Bringt die erzeugten Dateien auf den Stand der Wahl, etwa nachdem ein Agent
/// `design.json` geändert hat. Hat jemand Werte direkt in der `tokens.css`
/// geändert, wandern sie als eigene Werte in die Wahl, statt verloren zu gehen.
/// Gibt die gültige Wahl zurück.
pub fn sync(root: &Path) -> Result<Option<DesignChoice>, DesignError> {
    let Some(mut choice) = load(root)? else {
        return Ok(None);
    };
    let css = read_optional(&root.join(CSS_FILE))?;
    if let Some(edited) = hand_edits(&css)? {
        let before = choice.clone();
        lift(&mut choice, &edited);
        if choice != before {
            write(root, &choice)?;
            return Ok(Some(choice));
        }
    }
    write_generated(root, &choice)?;
    Ok(Some(choice))
}

struct HandEdits {
    parsed: ParsedCss,
    source: String,
}

/// `None`, solange der erzeugte Abschnitt unverändert ist.
fn hand_edits(css: &str) -> Result<Option<HandEdits>, DesignError> {
    let Some((start, end)) = section(css) else {
        return Ok(None);
    };
    let text = &css[start..end];
    let Some((header, body)) = text.split_once("*/") else {
        return Ok(None);
    };
    let field = |name: &str| {
        header
            .split_whitespace()
            .find_map(|w| w.strip_prefix(name))
            .unwrap_or_default()
            .to_string()
    };
    let body = body.strip_suffix(END).unwrap_or(body);
    if field("body=") == fingerprint(body.trim_start_matches(['\r', '\n'])) {
        return Ok(None);
    }
    Ok(Some(HandEdits {
        parsed: tokens::parse(body).map_err(DesignError::HandEdited)?,
        source: field("source="),
    }))
}

fn lift(choice: &mut DesignChoice, edits: &HandEdits) {
    let set = tokens::derive(choice);
    // Wurde auch die Wahl geändert, sind abweichende Werte bekannter Namen nur
    // veraltet. Neue Namen hat in jedem Fall jemand ergänzt.
    let same_source = edits.source == choice_fingerprint(choice);
    let changed = |known: &Tokens, name: &str, value: &str| match known.get(name) {
        Some(current) => same_source && !same_value(&current.css(), value),
        None => true,
    };
    let root_is_dark = set.mode == super::Mode::Dark;
    for (name, value) in &edits.parsed.root {
        let per_mode = if root_is_dark { &set.dark } else { &set.light };
        if per_mode.contains_key(name) {
            if changed(per_mode, name, value) {
                let target = if root_is_dark {
                    &mut choice.overrides.dark
                } else {
                    &mut choice.overrides.light
                };
                target.insert(name.clone(), value.clone());
            }
        } else if changed(&set.base, name, value) {
            choice.overrides.all.insert(name.clone(), value.clone());
        }
    }
    for (values, known, target) in [
        (&edits.parsed.light, &set.light, &mut choice.overrides.light),
        (&edits.parsed.dark, &set.dark, &mut choice.overrides.dark),
    ] {
        for (name, value) in values {
            if changed(known, name, value) {
                target.insert(name.clone(), value.clone());
            }
        }
    }
}

/// Formatierer ändern Anführungszeichen, Leerraum und Großschreibung.
fn same_value(a: &str, b: &str) -> bool {
    let plain = |t: &str| normalize(t).replace('\'', "\"").to_lowercase();
    plain(a) == plain(b)
}

fn section(css: &str) -> Option<(usize, usize)> {
    let start = css.find(START)?;
    let end = css[start..].find(END)? + start + END.len();
    Some((start, end))
}

fn write_generated(root: &Path, choice: &DesignChoice) -> Result<(), DesignError> {
    let path = root.join(CSS_FILE);
    let existing = read_optional(&path)?;
    let generated = tokens::css(choice);
    let css = match section(&existing) {
        // Eigene Regeln vor und nach dem Abschnitt bleiben stehen.
        Some((start, end)) => format!(
            "{}{}{}",
            &existing[..start],
            generated.trim_end(),
            &existing[end..]
        ),
        None if existing.trim().is_empty() => generated,
        None => format!("{generated}\n{existing}"),
    };
    write_changed(&path, &css)?;
    write_changed(&root.join(JSON_FILE), &tokens::dtcg(choice))?;
    Ok(())
}

fn write_agents(root: &Path) -> io::Result<()> {
    let path = root.join(RULES_FILE);
    let existing = read_optional(&path)?;
    let block = format!("{SECTION_START}\n{}\n{SECTION_END}", agents_section());
    let start = existing.find(SECTION_START);
    let end = start
        .and_then(|s| existing[s..].find(SECTION_END).map(|e| s + e))
        .map(|e| e + SECTION_END.len());
    let updated = match (start, end) {
        (Some(start), Some(end)) => {
            format!("{}{block}{}", &existing[..start], &existing[end..])
        }
        _ if existing.trim().is_empty() => format!("# AGENTS.md\n\n{block}\n"),
        _ => format!("{}\n\n{block}\n", existing.trim_end()),
    };
    write_changed(&path, &updated)?;
    link_claude_md(root)
}

/// Schreibt nur bei echter Änderung, damit laufende Dev-Server ruhig bleiben.
fn write_changed(path: &Path, text: &str) -> io::Result<()> {
    if read_optional(path)?.replace("\r\n", "\n") == text.replace("\r\n", "\n") {
        return Ok(());
    }
    write_atomic(path, text.as_bytes())
}

fn read_optional(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// Eine frühere Fassung aus der Git-Historie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DesignVersion {
    pub commit: String,
    pub time: i64,
    pub choice: DesignChoice,
}

/// Frühere Designs, neueste zuerst, ohne das aktuelle und ohne Doppelte.
pub fn history(root: &Path) -> Vec<DesignVersion> {
    let Ok(repo) = Repo::open(root) else {
        return Vec::new();
    };
    let Some(prefix) = prefix_in_repo(&repo, root) else {
        return Vec::new();
    };
    let current = load(root).ok().flatten();
    let mut out: Vec<DesignVersion> = Vec::new();
    let versions = repo
        .file_versions(&format!("{prefix}{CHOICE_FILE}"), MAX_VERSIONS * 3)
        .unwrap_or_default();
    for version in versions {
        let Ok(choice) = parse_choice(&version.content) else {
            continue;
        };
        if Some(&choice) == current.as_ref() || out.iter().any(|v| v.choice == choice) {
            continue;
        }
        out.push(DesignVersion {
            commit: version.commit,
            time: version.time,
            choice,
        });
        if out.len() == MAX_VERSIONS {
            break;
        }
    }
    out
}
