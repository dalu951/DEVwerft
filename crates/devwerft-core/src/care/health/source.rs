//! Eine Quelldatei, wie die Messung sie braucht.

use std::sync::LazyLock;

use regex::Regex;

use super::Place;
use crate::flow::is_test_path;
use crate::proof::{
    code::{Language, code_only},
    is_source,
};

/// Eine längere Zeile zählt mehrfach. Sonst wäre Code kürzer, sobald er in
/// weniger Zeilen steht.
const WIDTH: usize = 120;
/// So lange Zeilen schreibt nur ein Werkzeug.
const MACHINE: usize = 2000;
/// Endungen, in denen Code stehen oder benutzt werden kann.
const TEXTS: [&str; 17] = [
    "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "svelte", "vue", "astro", "html", "htm",
    "json", "yml", "yaml", "toml",
];
const FOREIGN: [&str; 9] = [
    "node_modules",
    "dist",
    "build",
    "target",
    "vendor",
    "coverage",
    ".svelte-kit",
    ".next",
    ".nuxt",
];

/// Wird diese Datei gelesen, als Code oder als etwas, das Code benutzt?
/// Sperrdateien nennen fremde Namen und sind groß.
pub fn counts(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let known = name
        .rsplit_once('.')
        .is_some_and(|(_, ending)| TEXTS.contains(&ending));
    known
        && !name.contains("-lock.")
        && !name.contains(".min.")
        && name != "npm-shrinkwrap.json"
        && !path.split('/').any(|dir| FOREIGN.contains(&dir))
}

/// Übungsstücke und Attrappen sollen oft so sein, wie sie sind.
const PROPS: [&str; 4] = ["fixtures", "__fixtures__", "testdata", "__mocks__"];

fn is_component(path: &str) -> bool {
    path.ends_with(".svelte") || path.ends_with(".vue")
}

/// Gehört die Datei zu dem Code, der gemessen und aufgeräumt wird? Tests und
/// Einstellungen nie.
pub fn measured(path: &str) -> bool {
    let script = Language::of(path) == Some(Language::Script) && is_source(path);
    let prop = path.split('/').any(|dir| PROPS.contains(&dir));
    counts(path) && !prop && (script || is_component(path) && !is_test_path(path))
}

pub struct Source<'a> {
    pub path: &'a str,
    pub text: &'a str,
    /// Nur Code, jedes Byte an seiner Stelle. Bei Komponenten nur ihr Skript.
    pub code: String,
    /// Eine Liste von Werten, etwa Übersetzungen. Sie darf lang sein.
    pub data: bool,
}

impl<'a> Source<'a> {
    pub fn read(path: &'a str, text: &'a str) -> Option<Self> {
        let machine = || {
            text.lines().any(|l| l.len() > MACHINE)
                || text.lines().take(5).any(|l| {
                    let line = l.to_ascii_lowercase();
                    line.contains("@generated")
                        || line.contains("auto-generated")
                        || line.contains("do not edit")
                })
        };
        if !measured(path) || machine() {
            return None;
        }
        let code = if is_component(path) {
            code_only(&script_of(text), Language::Script)
        } else {
            code_only(text, Language::Script)
        };
        static ACTS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"=>|\b(?:function|class|if|for|while|switch)\b").unwrap());
        let data = !is_component(path) && !ACTS.is_match(&code);
        Some(Self {
            path,
            text,
            code,
            data,
        })
    }

    /// Zeilen mit Code. Bei Komponenten zählt auch, was außerhalb des Skripts
    /// steht: Sie werden als Ganzes gelesen.
    pub fn size(&self) -> usize {
        let lines = if is_component(self.path) {
            self.text
        } else {
            self.code.as_str()
        };
        weight(lines.lines())
    }

    pub fn branches(&self) -> usize {
        static BRANCH: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\b(?:if|for|while|case|catch)\b|&&|\|\|").unwrap());
        BRANCH.find_iter(&self.code).count()
    }

    pub fn whole(&self) -> Place {
        Place {
            path: self.path.to_string(),
            from: 1,
            to: self.text.lines().count().max(1),
        }
    }
}

pub fn weight<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    lines
        .map(|l| l.trim().chars().count().div_ceil(WIDTH))
        .sum()
}

/// Nur das Innere der `<script>`-Teile, der Rest sind Leerzeichen.
fn script_of(text: &str) -> String {
    static SCRIPT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<script\b[^>]*>(.*?)</script\s*>").unwrap());
    let blank = |part: &str| -> String {
        part.bytes()
            .map(|b| if b == b'\n' { '\n' } else { ' ' })
            .collect()
    };
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for part in SCRIPT.captures_iter(text).filter_map(|c| c.get(1)) {
        out.push_str(&blank(&text[at..part.start()]));
        out.push_str(part.as_str());
        at = part.end();
    }
    out.push_str(&blank(&text[at..]));
    out
}
