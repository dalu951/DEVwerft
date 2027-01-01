//! Das Changelog eines Projekts lesen und ergänzen. Was Menschen hineingeschrieben
//! haben, bleibt immer stehen.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::release::{ChangeEntry, ChangeGroup, Version};

pub(super) const FILE: &str = "CHANGELOG.md";
const HEADER: &str = "# Changelog\n\nAlle nennenswerten Änderungen an diesem Projekt. Erzeugt von Devwerft aus den Commit-Nachrichten.\n";
const NOTHING_VISIBLE: &str = "Wartung und kleinere Verbesserungen.";

static VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^## \[?v?(\d+\.\d+\.\d+)\]?(?:[ \t(].*)?$").expect("gültiges Muster")
});
static OPEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?mi)^## \[?(?:unreleased|unveröffentlicht)\]?[ \t]*$").expect("gültiges Muster")
});

/// Bearbeitet `text` mit einfachen Zeilenenden und stellt die alten wieder her.
pub(super) fn with_endings(text: &str, work: impl FnOnce(&str) -> String) -> String {
    if text.contains("\r\n") {
        work(&text.replace("\r\n", "\n")).replace('\n', "\r\n")
    } else {
        work(text)
    }
}

/// Die Version, die im Changelog ganz oben steht.
pub(super) fn newest(changelog: &str) -> Option<Version> {
    let text = changelog.replace("\r\n", "\n");
    Version::parse(&VERSION.captures(&text)?[1])
}

/// Der Abschnitt einer Version samt Überschrift.
fn section(changelog: &str, version: Version) -> Option<Range<usize>> {
    let heading = VERSION
        .captures_iter(changelog)
        .find(|c| Version::parse(&c[1]) == Some(version))?
        .get(0)?;
    Some(heading.start()..end_of_section(changelog, heading.end()))
}

fn end_of_section(changelog: &str, from: usize) -> usize {
    changelog[from..]
        .find("\n## ")
        .map_or(changelog.len(), |i| from + i + 1)
}

pub(super) fn section_text(changelog: &str, version: Version) -> Option<String> {
    let text = changelog.replace("\r\n", "\n");
    section(&text, version).map(|range| format!("{}\n", text[range].trim_end()))
}

/// Der Abschnitt eines Releases aus dem Changelog, z. B. als Text für die Release-Seite.
pub fn release_notes(changelog: &str, version: &str) -> Option<String> {
    let section = section_text(changelog, Version::parse(version)?)?;
    Some(body(&section).to_string())
}

/// Ein Abschnitt ohne seine Überschrift.
pub(super) fn body(section: &str) -> &str {
    section.split_once('\n').map_or("", |(_, rest)| rest.trim())
}

pub(super) fn render(version: &Version, date: &str, entries: &[ChangeEntry]) -> String {
    let mut out = format!("## [{version}] – {date}\n");
    let mut current = None;
    for entry in entries {
        if current != Some(entry.group) {
            out.push_str(&format!("\n### {}\n\n", entry.group.title()));
            current = Some(entry.group);
        }
        out.push_str(&line(entry));
    }
    if entries.is_empty() {
        out.push_str(&format!("\n{NOTHING_VISIBLE}\n"));
    }
    out
}

pub(super) fn line(entry: &ChangeEntry) -> String {
    let scope = entry
        .scope
        .as_ref()
        .map(|s| format!("**{s}:** "))
        .unwrap_or_default();
    let commit = if entry.commit.is_empty() {
        String::new()
    } else {
        format!(" ({})", entry.commit)
    };
    format!("- {scope}{}{commit}\n", entry.text)
}

/// Was unter „Unveröffentlicht“ steht. Es gehört zur nächsten Version.
fn unreleased(changelog: &str) -> Option<Range<usize>> {
    let heading = OPEN.find(changelog)?;
    Some(heading.end()..end_of_section(changelog, heading.end()))
}

/// Setzt einen neuen Abschnitt über die bisherigen. Gesammeltes unter
/// „Unveröffentlicht“ zieht mit um.
pub(super) fn add(changelog: &str, notes: &str) -> String {
    with_endings(changelog, |text| {
        if text.trim().is_empty() {
            return format!("{HEADER}\n{notes}");
        }
        if let Some(open) = unreleased(text) {
            let (heading, generated) = notes.split_once('\n').unwrap_or((notes, ""));
            let gathered = text[open.clone()].trim();
            let gathered = if gathered.is_empty() {
                String::new()
            } else {
                format!("\n{gathered}\n")
            };
            let rest = &text[open.end..];
            let gap = if rest.is_empty() { "" } else { "\n" };
            return format!(
                "{}\n\n{heading}\n{gathered}{generated}{gap}{rest}",
                &text[..open.start]
            );
        }
        match text.find("\n## ") {
            Some(pos) => format!("{}\n{notes}{}", &text[..=pos], &text[pos..]),
            None => format!("{}\n\n{notes}", text.trim_end()),
        }
    })
}

/// Ergänzt den Abschnitt von `old` um neue Einträge und nennt ihn `new`. Alles
/// andere bleibt Zeichen für Zeichen stehen. `None`, wenn es ihn nicht gibt.
pub(super) fn grow(
    changelog: &str,
    old: Version,
    new: Version,
    entries: &[ChangeEntry],
) -> Option<String> {
    newest(changelog)?;
    section_text(changelog, old)?;
    Some(with_endings(changelog, |text| {
        let Some(range) = section(text, old) else {
            return text.to_string();
        };
        let mut lines: Vec<String> = text[range.clone()]
            .split_inclusive('\n')
            .map(String::from)
            .collect();
        if let Some(last) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
            last.push('\n');
        }
        lines[0] = lines[0].replacen(&old.to_string(), &new.to_string(), 1);
        if !entries.is_empty() {
            lines.retain(|l| l.trim() != NOTHING_VISIBLE);
        }
        for entry in entries {
            insert(&mut lines, entry);
        }
        format!(
            "{}{}{}",
            &text[..range.start],
            lines.concat(),
            &text[range.end..]
        )
    }))
}

fn insert(lines: &mut Vec<String>, entry: &ChangeEntry) {
    let title_at = |lines: &[String], group: ChangeGroup| {
        let title = format!("### {}", group.title());
        lines.iter().position(|l| l.trim_end() == title)
    };
    // Hinter die letzte Zeile mit Text vor `end`.
    let after_text = |lines: &[String], end: usize| {
        lines[..end]
            .iter()
            .rposition(|l| !l.trim().is_empty())
            .map_or(end, |i| i + 1)
    };
    if let Some(start) = title_at(lines, entry.group) {
        let end = lines[start + 1..]
            .iter()
            .position(|l| l.starts_with("### "))
            .map_or(lines.len(), |i| start + 1 + i);
        let at = after_text(lines, end);
        if at == start + 1 {
            lines.insert(at, "\n".into());
            lines.insert(at + 1, line(entry));
        } else {
            lines.insert(at, line(entry));
        }
        return;
    }
    let next = ChangeGroup::ALL
        .into_iter()
        .filter(|g| *g > entry.group)
        .find_map(|g| title_at(lines, g))
        .unwrap_or(lines.len());
    let at = after_text(lines, next);
    let block = [
        "\n".to_string(),
        format!("### {}\n", entry.group.title()),
        "\n".to_string(),
        line(entry),
    ];
    lines.splice(at..at, block);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(group: ChangeGroup, text: &str) -> ChangeEntry {
        ChangeEntry {
            group,
            scope: None,
            text: text.into(),
            commit: "abcdef1".into(),
        }
    }

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn abschnitt_ist_gegliedert_und_wieder_lesbar() {
        let mut fix = entry(ChangeGroup::Fixes, "Absturz");
        fix.scope = Some("ui".into());
        let notes = render(
            &v("1.1.0"),
            "2026-12-18",
            &[entry(ChangeGroup::Features, "Suche"), fix],
        );
        assert_eq!(
            notes,
            "## [1.1.0] – 2026-12-18\n\n### Neue Funktionen\n\n- Suche (abcdef1)\n\n### Fehlerbehebungen\n\n- **ui:** Absturz (abcdef1)\n"
        );
        let log = format!("{HEADER}\n{notes}\n## [1.0.0] – 2026-01-01\n\n- alt\n");
        assert_eq!(release_notes(&log, "v1.1.0").unwrap(), body(&notes));
        assert_eq!(release_notes(&log, "1.0.0").unwrap(), "- alt");
        assert_eq!(release_notes(&log, "1.0"), None);
        assert_eq!(newest(&log), Some(v("1.1.0")));
        assert_eq!(newest("## 2.0.0 (2026)\n## 1.0.0\n"), Some(v("2.0.0")));
        assert_eq!(newest("## Neues in 2.0.0\n"), None);
    }

    #[test]
    fn unveroeffentlichtes_zieht_in_die_neue_version_um() {
        let notes = "## [1.1.0] – 2026\n\n### Neue Funktionen\n\n- Suche (a)\n";
        let log = "# Log\n\n## [Unreleased]\n\nVon Hand geschrieben.\n\n## [1.0.0]\n\n- alt\n";
        assert_eq!(
            add(log, notes),
            "# Log\n\n## [Unreleased]\n\n## [1.1.0] – 2026\n\nVon Hand geschrieben.\n\n### Neue Funktionen\n\n- Suche (a)\n\n## [1.0.0]\n\n- alt\n"
        );
        assert_eq!(
            add("# Log\n\n## Unveröffentlicht\n", notes),
            format!("# Log\n\n## Unveröffentlicht\n\n{notes}")
        );
    }

    #[test]
    fn waechst_ohne_texte_von_menschen_zu_aendern() {
        let log = "# Log\n\n## [1.0.1] – heute, „Winter“\n\nLiebe Leute, das ist neu:\n\n### Fehlerbehebungen\n\n- Absturz beim Start, endlich!\n\nDanke an alle.\n\n## [1.0.0]\n\n- alt\n";
        let out = grow(
            log,
            v("1.0.1"),
            v("1.1.0"),
            &[
                entry(ChangeGroup::Features, "Suche"),
                entry(ChangeGroup::Fixes, "Farbe"),
                entry(ChangeGroup::Other, "Doku"),
            ],
        )
        .unwrap();
        assert_eq!(
            out,
            "# Log\n\n## [1.1.0] – heute, „Winter“\n\nLiebe Leute, das ist neu:\n\n### Neue Funktionen\n\n- Suche (abcdef1)\n\n### Fehlerbehebungen\n\n- Absturz beim Start, endlich!\n\nDanke an alle.\n- Farbe (abcdef1)\n\n### Weitere Änderungen\n\n- Doku (abcdef1)\n\n## [1.0.0]\n\n- alt\n"
        );
        assert!(grow(log, v("9.0.0"), v("9.0.1"), &[]).is_none());
    }

    #[test]
    fn zeilenenden_bleiben_wie_sie_sind() {
        let log = "# Log\r\n\r\n## [1.0.0]\r\n\r\nWartung und kleinere Verbesserungen.\r\n";
        let new = [entry(ChangeGroup::Fixes, "x")];
        for out in [
            grow(log, v("1.0.0"), v("1.0.1"), &new).unwrap(),
            add(log, "## [1.0.1]\n\n- x\n"),
        ] {
            assert_eq!(out.matches('\n').count(), out.matches("\r\n").count());
            assert_eq!(newest(&out), Some(v("1.0.1")));
        }
        assert!(
            !grow(log, v("1.0.0"), v("1.0.0"), &new)
                .unwrap()
                .contains(NOTHING_VISIBLE)
        );
    }
}
