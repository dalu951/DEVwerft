//! Gelernte Regeln in der `AGENTS.md` des Projekts. Devwerft pflegt nur einen
//! eigenen, markierten Abschnitt; alles andere in der Datei bleibt unberührt.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Regeldatei, die alle Agenten lesen (Claude Code ohne `CLAUDE.md` ebenso).
pub const RULES_FILE: &str = "AGENTS.md";

const HEADING: &str = "## Gelernte Regeln";
const START: &str = "<!-- devwerft:gelernt:anfang (von DEVwerft gepflegt) -->";
const END: &str = "<!-- devwerft:gelernt:ende -->";
const ID_PREFIX: &str = "<!-- regel:";

/// Eine übernommene Regel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdoptedRule {
    pub id: String,
    pub text: String,
}

/// Alle Regeln aus dem Devwerft-Abschnitt der `AGENTS.md`.
pub fn adopted_rules(project: &Path) -> io::Result<Vec<AdoptedRule>> {
    let content = read_optional(&project.join(RULES_FILE))?;
    Ok(section(&content)
        .map(|(start, end)| parse_rules(&content[start..end]))
        .unwrap_or_default())
}

/// Übernimmt eine Regel. Gibt es die Kennung schon, wird ihr Text ersetzt.
pub fn adopt_rule(project: &Path, id: &str, text: &str) -> io::Result<()> {
    let id = clean_id(id);
    let text = one_line(text);
    if id.is_empty() || text.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Die Regel ist leer.",
        ));
    }
    let mut rules = adopted_rules(project)?;
    match rules.iter_mut().find(|rule| rule.id == id) {
        Some(rule) => rule.text = text,
        None => rules.push(AdoptedRule { id, text }),
    }
    write_rules(project, &rules)?;
    link_claude_md(project)
}

/// Aktualisiert den Text einer bereits übernommenen Regel.
pub fn update_rule(project: &Path, id: &str, new_text: &str) -> io::Result<AdoptedRule> {
    let text = one_line(new_text);
    if text.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Die Regel ist leer.",
        ));
    }
    let mut rules = adopted_rules(project)?;
    let rule = rules
        .iter_mut()
        .find(|rule| rule.id == id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Diese Regel gibt es nicht."))?;
    rule.text = text;
    let updated = rule.clone();
    write_rules(project, &rules)?;
    Ok(updated)
}

/// Liest die vollständige `AGENTS.md` des Projekts (leer, falls nicht vorhanden).
pub fn read_rules_file(project: &Path) -> io::Result<String> {
    read_optional(&project.join(RULES_FILE))
}

/// Entfernt eine übernommene Regel.
pub fn remove_rule(project: &Path, id: &str) -> io::Result<()> {
    let mut rules = adopted_rules(project)?;
    let before = rules.len();
    rules.retain(|rule| rule.id != id);
    if rules.len() != before {
        write_rules(project, &rules)?;
    }
    Ok(())
}

/// Kennung für eine selbst geschriebene Regel, eindeutig im Projekt.
pub fn rule_id_for(project: &Path, text: &str) -> io::Result<String> {
    let slug: String = text
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ä' => 'a',
            'ö' => 'o',
            'ü' => 'u',
            'ß' => 's',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        })
        .collect();
    let slug: Vec<&str> = slug.split('-').filter(|part| !part.is_empty()).collect();
    let mut base = String::from("eigene");
    for part in slug {
        if base.len() + part.len() + 1 > 40 {
            break;
        }
        base.push('-');
        base.push_str(part);
    }
    let taken: Vec<String> = adopted_rules(project)?.into_iter().map(|r| r.id).collect();
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    Ok(id)
}

fn read_optional(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(content),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err),
    }
}

/// Bytebereich zwischen Anfangs- und Endmarke.
fn section(content: &str) -> Option<(usize, usize)> {
    let start = content.find(START)? + START.len();
    let end = start + content[start..].find(END)?;
    Some((start, end))
}

fn parse_rules(block: &str) -> Vec<AdoptedRule> {
    block
        .lines()
        .filter_map(|line| {
            let line = line.trim().strip_prefix("- ")?;
            let at = line.rfind(ID_PREFIX)?;
            let id = line[at + ID_PREFIX.len()..].trim().strip_suffix("-->")?;
            Some(AdoptedRule {
                id: id.trim().to_string(),
                text: line[..at].trim().to_string(),
            })
        })
        .collect()
}

fn write_rules(project: &Path, rules: &[AdoptedRule]) -> io::Result<()> {
    let path = project.join(RULES_FILE);
    let content = read_optional(&path)?;
    let mut block = String::from("\n");
    for rule in rules {
        block.push_str(&format!("- {} {ID_PREFIX}{} -->\n", rule.text, rule.id));
    }

    let updated = match section(&content) {
        Some((start, end)) => {
            format!("{}{}{}", &content[..start], block, &content[end..])
        }
        None if rules.is_empty() => return Ok(()),
        None => {
            let mut updated = content.trim_end().to_string();
            if updated.is_empty() {
                updated.push_str("# AGENTS.md\n");
            } else {
                updated.push('\n');
            }
            updated.push_str(&format!(
                "\n{HEADING}\n\nAus der Arbeit in diesem Projekt gelernt und bestätigt.\n\n{START}{block}{END}\n"
            ));
            updated
        }
    };
    fs::write(path, updated)
}

/// Claude Code liest `AGENTS.md` nur ohne `CLAUDE.md`. Gibt es eine, wird die
/// Regeldatei dort eingebunden.
pub(crate) fn link_claude_md(project: &Path) -> io::Result<()> {
    let path = project.join("CLAUDE.md");
    let content = read_optional(&path)?;
    if content.is_empty() || content.contains(RULES_FILE) {
        return Ok(());
    }
    let mut updated = content.trim_end().to_string();
    updated.push_str("\n\n@AGENTS.md\n");
    fs::write(path, updated)
}

fn clean_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect()
}

/// Eine Zeile ohne Kommentarmarken, damit der Abschnitt lesbar bleibt.
fn one_line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("<!--", "‹!--")
        .replace("-->", "--›")
}

/// Verworfene Erkenntnisse je Projekt, damit sie nicht wieder auftauchen.
/// Liegt im App-Ordner, nicht im Projekt.
pub struct Dismissed {
    file: PathBuf,
}

impl Dismissed {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    pub fn list(&self, project: &Path) -> io::Result<Vec<String>> {
        Ok(self.load()?.remove(&key(project)).unwrap_or_default())
    }

    pub fn dismiss(&self, project: &Path, id: &str) -> io::Result<()> {
        let mut all = self.load()?;
        let ids = all.entry(key(project)).or_default();
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_string());
        }
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(&all).map_err(io::Error::other)?;
        fs::write(&self.file, json)
    }

    fn load(&self) -> io::Result<BTreeMap<String, Vec<String>>> {
        let content = read_optional(&self.file)?;
        if content.trim().is_empty() {
            return Ok(BTreeMap::new());
        }
        serde_json::from_str(&content)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
    }
}

fn key(project: &Path) -> String {
    project
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string()
}
