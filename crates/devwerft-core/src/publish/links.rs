//! Verweise der Seite auf eigene Dateien, die es nicht gibt (ADR-0158). Gelesen
//! wird nur, was in den Seiten steht, aufgerufen wird nichts.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::markup::{Tag, is_page, is_whole_page, meta, tags};
use crate::trial::serve::decode;

/// Mehr zeigt niemand, und mehr liest niemand.
const MOST: usize = 50;

/// Ein Verweis, der ins Leere führt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadLink {
    /// Die Seite, auf der er steht.
    pub page: String,
    /// So steht er dort.
    pub target: String,
    /// Netlify findet das Ziel trotzdem: `/ueber` zeigt dort `ueber.html`, und
    /// eigene Weiterleitungen gelten.
    pub netlify_finds: bool,
}

/// Wie genau hingesehen wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    /// Jeder Verweis.
    All,
    /// Nur Verweise auf Dateien mit Endung. Alles andere kann ein Skript oder der
    /// eigene Server beantworten.
    Files,
}

/// Die eigene Adresse, auf die `tag` zeigt.
fn target(tag: &Tag) -> Option<&str> {
    let value = match tag.name.as_str() {
        "a" | "area" => tag.get("href"),
        "link" => {
            // Adressen für Suchmaschinen und Verbindungen ruft kein Besucher auf.
            let rel = tag.get("rel").unwrap_or_default().to_ascii_lowercase();
            let unseen = ["preconnect", "dns-prefetch", "canonical", "alternate"];
            tag.get("href")
                .filter(|_| !rel.split_whitespace().any(|r| unseen.contains(&r)))
        }
        "script" | "img" | "source" | "video" | "audio" | "iframe" | "embed" | "track" => {
            tag.get("src")
        }
        "object" => tag.get("data"),
        _ => None,
    }?;
    own(value).then_some(value)
}

/// Zeigt die Adresse auf die eigene Seite? Platzhalter füllt erst ein Skript.
fn own(value: &str) -> bool {
    let scheme = value
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|first| first.contains(':'));
    !scheme
        && !value.is_empty()
        && !value.starts_with("//")
        && !value.starts_with(['#', '?'])
        && !["{{", "${", "{%", "<%"].iter().any(|p| value.contains(p))
}

/// Der Pfad hinter einer Adresse, von `folder` aus gelesen. `None`, wenn sie aus der
/// Seite hinausführt, dort kann auf dem Webspace etwas anderes liegen.
fn resolve(folder: &str, target: &str) -> Option<String> {
    let path = target.split(['?', '#']).next()?.replace("&amp;", "&");
    let path = decode(&path).unwrap_or(path);
    let whole = match path.strip_prefix('/') {
        Some(rest) => rest.to_string(),
        None => format!("{folder}/{path}"),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in whole.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Gehört eine Weiterleitung aus `_redirects` zu diesem Pfad?
fn redirected(rules: &str, path: &str) -> bool {
    let path = format!("/{path}");
    rules
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|from| from.starts_with('/'))
        .any(|from| match from.find(['*', ':']) {
            Some(open) => path.starts_with(from[..open].trim_end_matches('/')),
            None => path == from.trim_end_matches('/'),
        })
}

/// Sucht Verweise ins Leere. `files` sind alle Dateien, die online gehen, Groß- und
/// Kleinschreibung zählt wie auf jedem Server.
pub(super) fn dead(
    files: &BTreeSet<&str>,
    pages: &[(&str, &str)],
    rules: &str,
    scope: Scope,
) -> Vec<DeadLink> {
    let mut found: Vec<DeadLink> = Vec::new();
    let mut seen = BTreeSet::new();
    for (page, html) in pages {
        if !is_page(page) || !is_whole_page(page, html) {
            continue;
        }
        let tags = tags(html);
        let base = tags
            .iter()
            .find(|t| t.name == "base")
            .and_then(|t| t.get("href"));
        let mut folder = page.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
        if let Some(base) = base {
            // Unter einer fremden Grundadresse liegt nichts Eigenes.
            let Some(path) = own(base).then(|| resolve(&folder, base)).flatten() else {
                continue;
            };
            folder = if base.ends_with('/') {
                path
            } else {
                path.rsplit_once('/').map_or("", |(dir, _)| dir).to_string()
            };
        }
        let picture = meta(&tags, "og:image").filter(|p| own(p));
        for target in tags.iter().filter_map(target).chain(picture) {
            let Some(path) = resolve(&folder, target) else {
                continue;
            };
            let name = path.rsplit('/').next().unwrap_or_default();
            if scope == Scope::Files && !name.contains('.') {
                continue;
            }
            let start = if path.is_empty() {
                "index.html".to_string()
            } else {
                format!("{path}/index.html")
            };
            if files.contains(path.as_str()) || files.contains(start.as_str()) {
                continue;
            }
            if found.len() < MOST && seen.insert(path.clone()) {
                found.push(DeadLink {
                    page: page.to_string(),
                    target: target.to_string(),
                    netlify_finds: files.contains(format!("{path}.html").as_str())
                        || redirected(rules, &path),
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 6] = [
        "index.html",
        "ueber.html",
        "bilder/Käse 1.png",
        "blog/index.html",
        "blog/eins.html",
        "stil.css",
    ];

    fn look(page: &str, html: &str, scope: Scope) -> Vec<String> {
        let html = format!("<!doctype html>{html}");
        let rules = "# alt\n/alt/* /blog/:splat 301\n/shop https://x.de\n";
        dead(&BTreeSet::from(FILES), &[(page, &html)], rules, scope)
            .into_iter()
            .map(|d| format!("{}{}", d.target, if d.netlify_finds { " (N)" } else { "" }))
            .collect()
    }

    #[test]
    fn nennt_nur_was_wirklich_fehlt() {
        for (page, html, expected) in [
            ("index.html", "<a href=ueber.html?x=1#y>", &[][..]),
            ("index.html", "<a href='./'><a href=/><a href=blog/>", &[]),
            ("index.html", "<a href=blog><a href=/blog/eins.html>", &[]),
            ("index.html", "<img src=\"bilder/K%C3%A4se%201.png\">", &[]),
            ("index.html", "<a href=weg.html>", &["weg.html"]),
            ("index.html", "<a href=Ueber.html>", &["Ueber.html"]),
            ("index.html", "<a href=ueber>", &["ueber (N)"]),
            (
                "index.html",
                "<a href=/alt/x><a href=shop>",
                &["/alt/x (N)", "shop (N)"],
            ),
            (
                "index.html",
                "<link rel=stylesheet href=/still.css>",
                &["/still.css"],
            ),
            ("index.html", "<link rel=canonical href=/weg><a href=>", &[]),
            (
                "index.html",
                "<meta property=og:image content=teilen.png>",
                &["teilen.png"],
            ),
            (
                "index.html",
                "<a href=mailto:a@b.de><a href=https://x.de/weg><a href=//x.de><a href=#oben><a href='{{ziel}}'><a href=tel:1>",
                &[],
            ),
            // Dieselbe Lücke nur einmal.
            (
                "index.html",
                "<a href=weg.html><a href=/weg.html#a>",
                &["weg.html"],
            ),
            (
                "blog/eins.html",
                "<a href=../ueber.html><a href=index.html>",
                &[],
            ),
            ("blog/eins.html", "<a href=ueber.html>", &["ueber.html"]),
            // Führt aus der Seite hinaus.
            ("index.html", "<a href=../weg.html>", &[]),
            ("blog/eins.html", "<base href=/><a href=ueber.html>", &[]),
            (
                "index.html",
                "<base href=https://x.de/><a href=weg.html>",
                &[],
            ),
        ] {
            assert_eq!(look(page, html, Scope::All), expected, "{page}: {html}");
        }
    }

    #[test]
    fn mit_skript_oder_server_zaehlen_nur_dateien() {
        let html = "<a href=/rezepte/7><a href=/abmelden><img src=weg.png>";
        assert_eq!(look("index.html", html, Scope::Files), ["weg.png"]);
    }

    #[test]
    fn bruchstuecke_sind_keine_seiten() {
        let files = BTreeSet::from(FILES);
        let pages = [("blog/kopf.html", "<a href=ueber.html>Über</a>")];
        assert_eq!(dead(&files, &pages, "", Scope::All), []);
    }
}
