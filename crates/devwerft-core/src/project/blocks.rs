//! Bausteine „Daten“ und „Anmeldung“ (ADR-0064): Web-Apps mit eigenem Server und
//! SQLite, ohne fremde Pakete und ohne Konto bei einem Anbieter. Die Dateien
//! liegen lesbar unter `starters/` und bringen ihre Tests mit.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::create::{CreateError, ProjectKind, write_marker};
use super::guide::refit_guide;
use super::templates::{StarterTemplate, escape_html, package_slug, write_file};
use crate::design::{self, DesignChoice};

/// Ab dieser Version bringt Node.js die Datenbank ohne Schalter mit.
const NODE: (u32, u32) = (22, 13);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Block {
    /// Eigene Datenbank, nur für diesen Rechner.
    Data,
    /// Dazu Konten und Gruppen, die sich Einträge teilen (ADR-0108), mit Rollen und
    /// Kontosperre (ADR-0143).
    Login,
}

type Files = &'static [(&'static str, &'static str)];

macro_rules! files {
    ($folder:literal: $($path:literal),+ $(,)?) => {
        &[$(($path, include_str!(concat!("starters/", $folder, "/", $path)))),+]
    };
}

const COMMON: Files = files!("common":
    "server/main.js", "server/http.js", "server/db.js", "server/check.js",
    "server/photos.js", "server/storage.js",
    "public/api.js", "public/entries.js", "public/columns.js", "public/table.js",
    "public/transfer.js", "public/files.js", "public/styles.css",
    "test/help.js", "test/files.js", "test/server.test.js", "test/table.test.js",
    "test/photos.test.js",
);
const DATA: Files = files!("data":
    "package.json", "README.md", "server/app.js", "server/config.js", "server/entries.js",
    "server/files.js", "migrations/0001_entries.sql", "migrations/0002_files.sql",
    "public/index.html", "public/app.js", "test/entries.test.js", "test/files.test.js",
);
const LOGIN: Files = files!("login":
    "package.json", "README.md", "server/app.js", "server/config.js", "server/entries.js",
    "server/accounts.js", "server/faults.js", "server/files.js", "server/groups.js", "server/invite.js",
    "server/jobs.js", "server/links.js", "server/mail.js", "server/messages.js",
    "server/passwords.js", "server/reminders.js", "server/reports.js", "server/reset-password.js",
    "migrations/0001_accounts.sql", "migrations/0002_groups.sql", "migrations/0003_entries.sql",
    "migrations/0004_roles.sql", "migrations/0005_messages.sql",
    "migrations/0006_files.sql", "migrations/0007_reports.sql", "E-MAILS.md",
    "public/index.html", "public/app.js", "public/groups.js", "public/links.js",
    "public/messages.js", "public/reminders.js", "public/report.js",
    "test/accounts.test.js", "test/faults.test.js", "test/files.test.js", "test/groups.test.js",
    "test/mail.test.js", "test/mailbox.js", "test/reports.test.js",
    "test/roles.test.js",
    "Dockerfile", "compose.yaml", "dockerignore",
);

/// Womit ein Produkt auf dem eigenen Server läuft, falls das Projekt nichts
/// Eigenes mitbringt.
pub(crate) const SERVER_FILES: Files = &[
    ("Dockerfile", include_str!("starters/login/Dockerfile")),
    ("compose.yaml", include_str!("starters/login/compose.yaml")),
    (".dockerignore", include_str!("starters/login/dockerignore")),
];

impl Block {
    pub fn starter(self) -> StarterTemplate {
        match self {
            Self::Data => StarterTemplate::WebData,
            Self::Login => StarterTemplate::WebLogin,
        }
    }

    fn files(self) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
        COMMON.iter().chain(match self {
            Self::Data => DATA,
            Self::Login => LOGIN,
        })
    }

    /// Aus welchem Baustein ein Projekt entstanden ist. Ohne Server gilt er nicht mehr.
    pub fn of(root: &Path) -> Option<Self> {
        #[derive(Deserialize)]
        struct Marker {
            starter: StarterTemplate,
        }
        let text = fs::read_to_string(root.join(".devwerft/project.json")).ok()?;
        let block = match serde_json::from_str::<Marker>(&text).ok()?.starter {
            StarterTemplate::WebData => Self::Data,
            StarterTemplate::WebLogin => Self::Login,
            _ => return None,
        };
        root.join("server/main.js").is_file().then_some(block)
    }
}

/// Reicht diese Ausgabe von `node --version` für die Bausteine?
pub fn node_is_enough(version: &str) -> bool {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next().and_then(|p| p.parse::<u32>().ok());
    matches!((next(), next()), (Some(major), Some(minor)) if (major, minor) >= NODE)
}

pub(super) fn write_block(block: Block, name: &str, root: &Path) -> std::io::Result<()> {
    let slug = package_slug(name);
    for (path, text) in block.files() {
        let text = if path.ends_with(".html") {
            text.replace("{{name}}", &escape_html(name))
        } else {
            text.replace("{{name}}", name).replace("{{slug}}", &slug)
        };
        // Ohne Punkt abgelegt, damit die Datei nicht in diesem Repo wirkt.
        let path = if *path == "dockerignore" {
            ".dockerignore"
        } else {
            path
        };
        write_file(&root.join(path), &text)?;
    }
    let ignore = root.join(".gitignore");
    let mut text = fs::read_to_string(&ignore).unwrap_or_default();
    if !text.lines().any(|l| l.trim() == "data/") {
        if !text.is_empty() {
            text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
        }
        text.push_str("# Eigene Daten des Produkts\ndata/\n");
        fs::write(&ignore, text)?;
    }
    Ok(())
}

/// Ist hier noch nichts gebaut? Sonst würde ein Baustein Vorhandenes überschreiben.
fn untouched(root: &Path) -> bool {
    let known = [
        "README.md",
        "AGENTS.md",
        "CLAUDE.md",
        "GEMINI.md",
        "design",
        "LICENSE",
    ];
    fs::read_dir(root).is_ok_and(|entries| {
        entries
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .all(|name| name.starts_with('.') || known.contains(&name.as_str()))
    })
}

/// Baut den Baustein in ein leeres Projekt ein. `false`, wenn dort schon etwas steht.
pub fn add_block(root: &Path, name: &str, block: Block) -> Result<bool, CreateError> {
    if !untouched(root) {
        return Ok(false);
    }
    write_block(block, name, root)?;
    refit_guide(block.starter(), name, root)?;
    // Die Seite lädt das Aussehen aus `design/`.
    if design::load(root)?.is_none() {
        design::write(root, &DesignChoice::default())?;
    }
    write_marker(root, ProjectKind::App, block.starter(), None)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_version_wird_richtig_verglichen() {
        for enough in ["v22.13.0", "v22.24.0\n", "24.0.1"] {
            assert!(node_is_enough(enough), "{enough}");
        }
        for old in ["v22.12.9", "v20.19.0", "", "quatsch"] {
            assert!(!node_is_enough(old), "{old}");
        }
    }
}
