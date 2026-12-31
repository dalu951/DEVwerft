//! Lizenztexte finden, erkennen und zu einer Datei zusammenstellen.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;

/// Längere Dateien sind keine Lizenztexte.
const MAX_TEXT: u64 = 256 * 1024;
const NAMES: [&str; 6] = [
    "LICENSE",
    "LICENCE",
    "UNLICENSE",
    "COPYING",
    "COPYRIGHT",
    "NOTICE",
];
/// `license.js` ist Programm, `LICENSE.MIT` ein Lizenztext.
const CODE: [&str; 12] = [
    "js", "mjs", "cjs", "ts", "json", "rs", "go", "py", "rb", "php", "html", "css",
];

/// Lizenztexte im Ordner eines Pakets, auch eine Ebene tiefer in `licenses`.
/// Verlinkungen könnten aus dem Paket hinausführen und zählen nicht.
pub(super) fn find(dir: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    collect(dir, false, &mut found);
    for folder in ["licenses", "LICENSES"] {
        if fs::symlink_metadata(dir.join(folder)).is_ok_and(|m| m.is_dir()) {
            collect(&dir.join(folder), true, &mut found);
        }
    }
    found.sort();
    // Ohne Unterschied zwischen Groß und Klein ist `LICENSES` derselbe Ordner.
    found.dedup();
    found
}

fn collect(dir: &Path, all: bool, found: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let upper = name.to_uppercase();
        let code = name
            .rsplit_once('.')
            .is_some_and(|(_, end)| CODE.contains(&end.to_lowercase().as_str()));
        if code || !(all || NAMES.iter().any(|n| upper.starts_with(n))) {
            continue;
        }
        // `metadata` eines Verzeichniseintrags folgt Verlinkungen nicht.
        let fits = entry
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_TEXT);
        if fits && let Ok(bytes) = fs::read(entry.path()) {
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            if !text.trim().is_empty() {
                found.push((name, text.trim().to_string()));
            }
        }
    }
}

/// Go kennt keine Lizenzangabe, dort steht sie nur im Text. Erkannt werden die
/// verbreiteten, sobald ein Text unbekannt ist, gilt nichts.
pub(super) fn recognise(texts: &[(String, String)]) -> Option<String> {
    let mut ids = BTreeSet::new();
    for (name, text) in texts {
        let upper = name.to_uppercase();
        if upper.starts_with("NOTICE") || upper.starts_with("COPYRIGHT") {
            continue;
        }
        ids.extend(known(text)?);
    }
    (!ids.is_empty()).then(|| ids.into_iter().collect::<Vec<_>>().join(" AND "))
}

fn known(text: &str) -> Option<BTreeSet<&'static str>> {
    let text = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let head: String = text.chars().take(160).collect();
    // Diese Texte nennen einander, deshalb zählt nur die Überschrift.
    for (title, id) in [
        ("mozilla public license version 2.0", "MPL-2.0"),
        ("mozilla public license, version 2.0", "MPL-2.0"),
        ("gnu affero general public license version 3", "AGPL-3.0"),
        ("gnu lesser general public license version 3", "LGPL-3.0"),
        ("gnu lesser general public license version 2.1", "LGPL-2.1"),
        ("gnu general public license version 3", "GPL-3.0"),
        ("gnu general public license version 2", "GPL-2.0"),
    ] {
        if head.contains(title) {
            return Some([id].into());
        }
    }
    if text.contains("general public license") || text.contains("commons clause") {
        return None;
    }
    let mut ids = BTreeSet::new();
    if text.contains("apache license version 2.0") || text.contains("apache license, version 2.0") {
        ids.insert("Apache-2.0");
    }
    if text.contains("permission is hereby granted, free of charge, to any person obtaining a copy")
    {
        ids.insert("MIT");
    }
    if text.contains("distribute this software for any purpose with or without fee is hereby") {
        ids.insert("ISC");
    }
    if text.contains("redistribution and use in source and binary forms") {
        ids.insert(if text.contains("all advertising materials") {
            "BSD-4-Clause"
        } else if text.contains("endorse or promote") {
            "BSD-3-Clause"
        } else {
            "BSD-2-Clause"
        });
    }
    (!ids.is_empty()).then_some(ids)
}

/// Die Datei, die Lizenzen wie MIT beim Weitergeben verlangen. Gleiche Texte
/// stehen nur einmal darin. Versionen fehlen: Online wüssten Angreifer sonst,
/// welche Fassung eines Bausteins läuft (ADR-0092).
#[derive(Debug, Default)]
pub struct LicenseTexts {
    by_text: BTreeMap<String, BTreeSet<String>>,
    without: BTreeSet<String>,
    /// Liegen hier nicht, etwa Fassungen für andere Betriebssysteme.
    absent: BTreeSet<String>,
    all: BTreeSet<String>,
}

impl LicenseTexts {
    /// `texts` fehlt, wenn das Paket nicht auf diesem Rechner liegt.
    pub(super) fn add(
        &mut self,
        name: &str,
        license: Option<&str>,
        texts: Option<Vec<(String, String)>>,
    ) {
        let entry = match license {
            Some(license) => format!("{name} ({license})"),
            None => name.to_string(),
        };
        self.all.insert(entry.clone());
        let Some(texts) = texts else {
            self.absent.insert(entry);
            return;
        };
        if texts.is_empty() {
            self.without.insert(entry);
            return;
        }
        for (_, text) in texts {
            self.by_text.entry(text).or_default().insert(entry.clone());
        }
    }

    /// Zahl der Pakete mit Lizenztext.
    pub fn found(&self) -> usize {
        self.all.len() - self.missing()
    }

    /// Zahl der Pakete, bei denen kein Lizenztext lag.
    pub fn missing(&self) -> usize {
        self.without.len() + self.absent.len()
    }

    pub fn text(&self) -> String {
        let mut out =
            String::from("Lizenzen der verwendeten Bausteine\nLicenses of third-party packages\n");
        let line = "=".repeat(72);
        let mut parts: Vec<(&BTreeSet<String>, &String)> = self
            .by_text
            .iter()
            .map(|(text, names)| (names, text))
            .collect();
        parts.sort();
        for (names, text) in parts {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let _ = write!(out, "\n{line}\n{}\n{line}\n\n{text}\n", names.join("\n"));
        }
        for (title, list) in [
            (
                "Ohne Lizenztext im Paket / No license text in the package",
                &self.without,
            ),
            ("Hier nicht installiert / Not installed here", &self.absent),
        ] {
            if !list.is_empty() {
                let names: Vec<&str> = list.iter().map(String::as_str).collect();
                let _ = write!(out, "\n{line}\n{title}\n{line}\n\n{}\n", names.join("\n"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIT: &str = "Permission is hereby granted, free of charge, to any person\nobtaining a copy of this software";
    const BSD: &str = "Redistribution and use in source and binary forms";

    fn texts(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect()
    }

    #[test]
    fn erkennt_verbreitete_texte() {
        for (text, id) in [
            (MIT.to_string(), "MIT"),
            (BSD.to_string(), "BSD-2-Clause"),
            (
                format!("{BSD}\nmay be used to endorse or promote products"),
                "BSD-3-Clause",
            ),
            (format!("{BSD}\nAll advertising materials"), "BSD-4-Clause"),
            (
                "Apache License\n   Version 2.0, January 2004".into(),
                "Apache-2.0",
            ),
            (
                "GNU GENERAL PUBLIC LICENSE\n Version 3, 29 June 2007 … GNU Affero General Public License"
                    .into(),
                "GPL-3.0",
            ),
            (
                "Mozilla Public License Version 2.0 … GNU General Public License, Version 2.0"
                    .into(),
                "MPL-2.0",
            ),
        ] {
            assert_eq!(
                recognise(&texts(&[("LICENSE", &text)])).as_deref(),
                Some(id)
            );
        }
    }

    #[test]
    fn ein_unbekannter_text_macht_alles_unklar() {
        let both = texts(&[("LICENSE", MIT), ("LICENSE.bsd", BSD), ("NOTICE", "Danke")]);
        assert_eq!(recognise(&both).as_deref(), Some("BSD-2-Clause AND MIT"));
        for other in [
            "Nur nach Absprache",
            "Commons Clause\nPermission is hereby granted, free of charge, to any person obtaining a copy",
        ] {
            assert_eq!(
                recognise(&texts(&[("LICENSE", MIT), ("LICENSE.x", other)])),
                None
            );
        }
        assert_eq!(recognise(&[]), None);
    }
}
