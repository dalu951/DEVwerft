//! Was ist das, was bleibt beim fremden Dienst, und was fehlt? Gelesen wird
//! nur, gestartet wird dafür nichts.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{is_settings, settings};
use crate::publish::page_folder;
use crate::terminal::detect;

const MAX_FILE: u64 = 1024 * 1024;
const MAX_FILES: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Builder {
    Lovable,
    Bolt,
    Base44,
    FirebaseStudio,
}

impl Builder {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lovable => "Lovable",
            Self::Bolt => "Bolt",
            Self::Base44 => "Base44",
            Self::FirebaseStudio => "Firebase Studio",
        }
    }
}

/// Ein fremder Dienst, an dem das Produkt weiter hängt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tie {
    /// Einträge, Anmeldung und Dateien.
    Supabase,
    /// Eigener Code, der bei Supabase läuft.
    SupabaseFunctions,
    Firebase,
    /// Einträge, Anmeldung und Funktionen.
    Base44,
    /// KI und Verbindungen über das Konto bei Lovable.
    LovableCloud,
    Gemini,
    Stripe,
    /// Eine andere Datenbank im Netz.
    Database,
}

impl Tie {
    /// Dort liegen echte Einträge von Menschen.
    pub fn holds_data(self) -> bool {
        matches!(
            self,
            Self::Supabase | Self::Firebase | Self::Base44 | Self::Database
        )
    }

    /// Für Aufträge an den Agenten.
    fn brief(self) -> &'static str {
        match self {
            Self::Supabase => "Supabase (entries, sign-in, files)",
            Self::SupabaseFunctions => "Supabase Edge Functions (server code)",
            Self::Firebase => "Firebase (entries, sign-in)",
            Self::Base44 => "Base44 (entries, sign-in, functions)",
            Self::LovableCloud => "Lovable (AI and connections)",
            Self::Gemini => "Google Gemini (AI)",
            Self::Stripe => "Stripe (payments)",
            Self::Database => "a database on the network",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    #[serde(default)]
    pub builder: Option<Builder>,
    /// Es gibt einen Startbefehl oder eine fertige Seite.
    #[serde(default)]
    pub starts: bool,
    #[serde(default)]
    pub ties: Vec<Tie>,
    /// Angaben, die der Code verlangt und die nirgends stehen.
    #[serde(default)]
    pub missing: Vec<String>,
    /// Dateien mit Einstellungen, die nur auf diesem Rechner bleiben.
    #[serde(default)]
    pub kept: Vec<String>,
}

impl Found {
    /// Ein Klick könnte in echte Einträge schreiben oder Kosten auslösen.
    pub fn is_live(&self) -> bool {
        !self.kept.is_empty() || self.ties.iter().any(|t| t.holds_data())
    }

    /// Für Aufträge an den Agenten.
    pub fn brief(&self) -> String {
        let mut text = match self.builder {
            Some(builder) => format!("It was started with {}", builder.label()),
            None => "It was started with another tool".to_string(),
        };
        text.push_str(" and is now continued here.");
        if !self.ties.is_empty() {
            let ties: Vec<&str> = self.ties.iter().map(|t| t.brief()).collect();
            text.push_str(&format!(
                " It stays connected to these services: {}.",
                ties.join(", ")
            ));
        }
        if !self.missing.is_empty() {
            text.push_str(&format!(
                " These settings are not available here: {}.",
                self.missing.join(", ")
            ));
        }
        text
    }
}

/// Eine Textdatei des Projekts, Pfad mit `/`.
pub(super) struct Text {
    pub path: String,
    pub text: String,
}

/// Alle lesbaren Texte, ohne Erzeugtes. Die Kopie enthält sonst nur, was zum
/// Projekt gehört, deshalb zählt hier auch, was `.gitignore` nennt.
pub(super) fn texts(root: &Path) -> Vec<Text> {
    let walk = ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .filter_entry(|e| {
            !["node_modules", ".git", ".devwerft", "dist", "build"]
                .iter()
                .any(|skip| e.file_name() == *skip)
        })
        .sort_by_file_path(Ord::cmp)
        .build();
    walk.flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter(|e| e.metadata().is_ok_and(|m| m.len() <= MAX_FILE))
        .filter_map(|e| {
            let path = e.path().strip_prefix(root).ok()?;
            let path = path.to_string_lossy().replace('\\', "/");
            Some(Text {
                text: fs::read_to_string(e.path()).ok()?,
                path,
            })
        })
        .take(MAX_FILES)
        .collect()
}

pub fn survey(root: &Path) -> Found {
    let texts = texts(root);
    let manifest = Manifest::read(root);
    let ties = ties(root, &manifest, &texts);
    Found {
        builder: builder(root, &manifest),
        starts: page_folder(root).is_some() || detect(root).iter().any(|s| s.dev_server),
        missing: missing(root, &manifest, &texts, &ties),
        ties,
        kept: settings(root),
    }
}

#[derive(Default)]
struct Manifest {
    name: String,
    parts: BTreeSet<String>,
}

impl Manifest {
    fn read(root: &Path) -> Self {
        let json: Value = fs::read_to_string(root.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let parts = ["dependencies", "devDependencies"]
            .iter()
            .filter_map(|key| json.get(key)?.as_object())
            .flat_map(|map| map.keys().cloned())
            .collect();
        Self {
            name: json["name"].as_str().unwrap_or_default().to_string(),
            parts,
        }
    }

    fn has(&self, any: &[&str]) -> bool {
        any.iter().any(|name| self.parts.contains(*name))
    }

    fn begins(&self, any: &[&str]) -> bool {
        self.parts
            .iter()
            .any(|part| any.iter().any(|start| part.starts_with(start)))
    }
}

/// Reihenfolge zählt: Vom Baukasten gesetzte Pakete sagen mehr als Ordner, die
/// auch andere Werkzeuge anlegen.
fn builder(root: &Path, manifest: &Manifest) -> Option<Builder> {
    let there = |path: &str| root.join(path).exists();
    let readme = fs::read_to_string(root.join("README.md")).unwrap_or_default();
    if manifest.begins(&["@base44/"]) || there("base44/config.jsonc") {
        Some(Builder::Base44)
    } else if manifest.begins(&["@lovable.dev/"])
        || manifest.has(&["lovable-tagger"])
        || there(".lovable")
        || readme.contains("lovable.dev/projects")
    {
        Some(Builder::Lovable)
    } else if there(".idx") || manifest.name == "nextn" {
        Some(Builder::FirebaseStudio)
    } else if there(".bolt") || manifest.name == "vite-react-typescript-starter" {
        Some(Builder::Bolt)
    } else {
        None
    }
}

const GEMINI: [&str; 4] = [
    "@google/genai",
    "@google/generative-ai",
    "@genkit-ai/googleai",
    "@genkit-ai/google-genai",
];

fn ties(root: &Path, manifest: &Manifest, texts: &[Text]) -> Vec<Tie> {
    let says = |words: &[&str]| {
        texts
            .iter()
            .any(|t| is_code(&t.path) && words.iter().any(|w| t.text.contains(w)))
    };
    let functions = fs::read_dir(root.join("supabase/functions"))
        .is_ok_and(|mut entries| entries.next().is_some());
    [
        (
            Tie::Supabase,
            manifest.begins(&["@supabase/"]) || root.join("supabase").is_dir(),
        ),
        (Tie::SupabaseFunctions, functions),
        (
            Tie::Firebase,
            manifest.has(&["firebase", "firebase-admin"]) || manifest.begins(&["@firebase/"]),
        ),
        (
            Tie::Base44,
            manifest.has(&["@base44/sdk"]) || root.join("base44").is_dir(),
        ),
        (
            Tie::LovableCloud,
            manifest.has(&["@lovable.dev/cloud-auth-js"])
                || says(&["gateway.lovable.dev", "LOVABLE_API_KEY"]),
        ),
        (Tie::Gemini, manifest.has(&GEMINI)),
        (
            Tie::Stripe,
            manifest.has(&["stripe"]) || manifest.begins(&["@stripe/"]),
        ),
        (
            Tie::Database,
            manifest.has(&[
                "@libsql/client",
                "@neondatabase/serverless",
                "@prisma/client",
                "@vercel/postgres",
                "mongodb",
                "mongoose",
                "mysql2",
                "pg",
                "postgres",
            ]),
        ),
    ]
    .into_iter()
    .filter_map(|(tie, found)| found.then_some(tie))
    .collect()
}

fn is_code(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, end)| {
        matches!(
            end,
            "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "vue" | "svelte" | "astro"
        )
    })
}

/// `import.meta.env.NAME`, `process.env.NAME` und `process.env["NAME"]`, dazu
/// ein fester Ersatzwert dahinter, falls es einen gibt.
static USES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:import\.meta|process)\.env(?:\.([A-Z][A-Z0-9_]*)\b|\[["']([A-Z][A-Z0-9_]*)["']\])(\s*(?:\|\||\?\?)\s*["'`][^"'`])?"#,
    )
    .expect("gültiges Muster")
});

/// Setzt die Umgebung selbst.
const GIVEN: [&str; 14] = [
    "BASE_URL",
    "CI",
    "DEV",
    "HOME",
    "HOST",
    "HOSTNAME",
    "MODE",
    "NODE_ENV",
    "PATH",
    "PORT",
    "PROD",
    "SSR",
    "VERCEL",
    "VERCEL_URL",
];

fn missing(root: &Path, manifest: &Manifest, texts: &[Text], ties: &[Tie]) -> Vec<String> {
    let mut wanted: BTreeMap<String, bool> = BTreeMap::new();
    for t in texts {
        // Funktionen laufen beim fremden Dienst und haben ihre Angaben dort.
        if !is_code(&t.path)
            || t.path.starts_with("supabase/functions/")
            || t.path.starts_with("base44/")
        {
            continue;
        }
        for found in USES.captures_iter(&t.text) {
            let name = found.get(1).or(found.get(2)).map_or("", |m| m.as_str());
            if !GIVEN.contains(&name) && !name.starts_with("NEXT_RUNTIME") {
                let replaced = wanted.entry(name.to_string()).or_default();
                *replaced |= found.get(3).is_some();
            }
        }
    }
    // Diese beiden liest das Paket von Base44 selbst.
    if ties.contains(&Tie::Base44) && manifest.begins(&["@base44/"]) {
        for name in ["VITE_BASE44_APP_ID", "VITE_BASE44_APP_BASE_URL"] {
            wanted.entry(name.into()).or_default();
        }
    }
    let set = given(root, texts);
    // Genkit nimmt eine von dreien, ohne dass sie im Code vorkommt.
    let gemini = ["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_GENAI_API_KEY"];
    if manifest.begins(&["@genkit-ai/google"]) && !gemini.iter().any(|n| set.contains(*n)) {
        wanted.entry(gemini[0].into()).or_default();
    }
    wanted
        .into_iter()
        .filter(|(name, replaced)| !replaced && !set.contains(name))
        .map(|(name, _)| name)
        .collect()
}

/// Namen, die in den Einstellungen im Wurzelordner einen Wert haben.
fn given(root: &Path, texts: &[Text]) -> BTreeSet<String> {
    texts
        .iter()
        .filter(|t| !t.path.contains('/') && is_settings(&t.path) && root.join(&t.path).is_file())
        .flat_map(|t| t.text.lines())
        .filter_map(|line| {
            let line = line.trim();
            let (name, value) = line
                .strip_prefix("export ")
                .unwrap_or(line)
                .split_once('=')?;
            let value = value.trim().trim_matches(['"', '\'']);
            let real = !name.starts_with('#') && !value.is_empty();
            real.then(|| name.trim().to_string())
        })
        .collect()
}
