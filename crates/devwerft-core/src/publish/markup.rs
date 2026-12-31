//! Liest aus HTML, was für das Veröffentlichen zählt: Elemente mit Angaben, Titel
//! und Überschrift. Was in Kommentaren und Skripten steht, zählt nicht.

use std::sync::LazyLock;

use regex::Regex;

use super::homescreen::in_body;

static INERT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<!--.*?-->|(<script\b[^>]*>).*?</script\s*>|<style\b[^>]*>.*?</style\s*>|<template\b[^>]*>.*?</template\s*>",
    )
    .expect("Muster")
});
static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<([a-zA-Z][a-zA-Z0-9]*)((?:\s+|/|"[^"]*"|'[^']*'|[^\s"'>/])*)>"#).expect("Muster")
});
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([^\s"'<>/=]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?"#).expect("Muster")
});
static WHOLE_PAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<(?:!doctype|html|head|title)\b").expect("Muster"));
static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<title\b[^>]*>(.*?)</title\s*>").expect("Muster"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<h1\b[^>]*>(.*?)</h1\s*>(?:\s*<p\b([^>]*)>(.*?)</p\s*>)?").expect("Muster")
});
static ANY_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").expect("Muster"));
static NUMBERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&#(?:[xX]([0-9a-fA-F]{1,6})|([0-9]{1,7}));").expect("Muster"));

pub(super) struct Tag {
    /// Klein geschrieben.
    pub name: String,
    attributes: Vec<(String, String)>,
}

impl Tag {
    /// Der Wert, wie er dasteht, ohne Leerraum am Rand.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    }
}

/// Ohne Kommentare, Vorlagen und den Inhalt von Skripten.
fn effective(html: &str) -> String {
    INERT.replace_all(html, "$1").into_owned()
}

pub(super) fn tags(html: &str) -> Vec<Tag> {
    TAG.captures_iter(&effective(html))
        .map(|c| Tag {
            name: c[1].to_ascii_lowercase(),
            attributes: ATTRIBUTE
                .captures_iter(&c[2])
                .map(|a| {
                    let value = a.get(2).or(a.get(3)).or(a.get(4));
                    (
                        a[1].to_string(),
                        value.map_or_else(String::new, |v| v.as_str().to_string()),
                    )
                })
                .collect(),
        })
        .collect()
}

/// Der Inhalt einer `meta`-Angabe, falls sie etwas sagt.
pub(super) fn meta<'a>(tags: &'a [Tag], key: &str) -> Option<&'a str> {
    tags.iter()
        .filter(|t| t.name == "meta")
        .filter(|t| {
            ["property", "name"]
                .iter()
                .any(|a| t.get(a).is_some_and(|v| v.eq_ignore_ascii_case(key)))
        })
        .find_map(|t| t.get("content").filter(|c| !c.is_empty()))
}

pub(super) fn is_page(path: &str) -> bool {
    let path = path.to_lowercase();
    path.ends_with(".html") || path.ends_with(".htm")
}

/// Eine eigene Seite. Bruchstücke, die ein Skript nachlädt, sind keine.
pub(super) fn is_whole_page(path: &str, html: &str) -> bool {
    path == "index.html" || WHOLE_PAGE.is_match(html)
}

/// Text ohne Auszeichnung und doppelten Leerraum, Sonderzeichen bleiben maskiert.
fn text(html: &str) -> Option<String> {
    let text = ANY_TAG.replace_all(html, " ");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// Der Titel der Seite. Titel von Bildern darin zählen nicht.
pub(super) fn page_title(html: &str) -> Option<String> {
    let html = effective(html);
    let found = TITLE.captures(&html)?;
    if in_body(&html[..found.get(0)?.start()]) {
        return None;
    }
    text(&found[1])
}

/// Die Hauptüberschrift und der Satz direkt darunter.
pub(super) fn heading(html: &str) -> (Option<String>, Option<String>) {
    /// Kürzeres ist eher eine Meldung als eine Beschreibung.
    const LEAST: usize = 20;
    let html = effective(html);
    let Some(found) = HEADING.captures(&html) else {
        return (None, None);
    };
    // Mit Kennung oder Rolle ist es meist eine Anzeige, die ein Skript füllt.
    let fixed = found.get(2).is_some_and(|attributes| {
        let attributes = attributes.as_str().to_ascii_lowercase();
        !["id=", "role=", "aria-live", "hidden"]
            .iter()
            .any(|sign| attributes.contains(sign))
    });
    let below = found
        .get(3)
        .filter(|_| fixed)
        .and_then(|m| text(m.as_str()))
        .filter(|t| t.chars().count() >= LEAST);
    (text(&found[1]), below)
}

/// So darf ein Text aus der Seite in einer Angabe stehen. `&amp;` und Ähnliches
/// stammt schon aus HTML und bleibt.
pub(super) fn quoted(text: &str) -> String {
    text.replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// So liest ein Mensch den Text.
pub(super) fn plain(text: &str) -> String {
    let text = NUMBERED.replace_all(text, |c: &regex::Captures| {
        let number = match (c.get(1), c.get(2)) {
            (Some(hex), _) => u32::from_str_radix(hex.as_str(), 16).ok(),
            (_, Some(number)) => number.as_str().parse().ok(),
            _ => None,
        };
        number
            .and_then(char::from_u32)
            .map_or_else(|| c[0].to_string(), String::from)
    });
    [
        ("&nbsp;", " "),
        ("&auml;", "ä"),
        ("&ouml;", "ö"),
        ("&uuml;", "ü"),
        ("&Auml;", "Ä"),
        ("&Ouml;", "Ö"),
        ("&Uuml;", "Ü"),
        ("&szlig;", "ß"),
        ("&ndash;", "–"),
        ("&mdash;", "—"),
        ("&apos;", "'"),
        ("&quot;", "\""),
        ("&lt;", "<"),
        ("&gt;", ">"),
        // Zuletzt, sonst würde aus `&amp;lt;` ein Zeichen.
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text.into_owned(), |text, (from, to)| text.replace(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_angaben_in_jeder_schreibweise() {
        let html = r#"<!-- <a href="weg.html"> --><script>x = '<a href="weg.html">'</script>
            <template><a href="weg.html"></a></template><A title="a > b" HREF='eins.html'>
            <img src=zwei.png alt><script defer src="drei.js"></script><a href=/vier/>"#;
        let found: Vec<String> = tags(html)
            .iter()
            .filter_map(|t| t.get("href").or(t.get("src")).map(str::to_string))
            .collect();
        assert_eq!(found, ["eins.html", "zwei.png", "drei.js", "/vier/"]);
    }

    #[test]
    fn meta_angaben_zaehlen_nur_mit_inhalt() {
        let html = r#"<meta property="og:title" content=""><meta name=Description content='Alles &amp; mehr'>"#;
        let tags = tags(html);
        assert_eq!(meta(&tags, "og:title"), None);
        assert_eq!(meta(&tags, "description"), Some("Alles &amp; mehr"));
    }

    #[test]
    fn titel_ueberschrift_und_satz_darunter() {
        assert_eq!(
            page_title("<head><title>\n A  B </title>").as_deref(),
            Some("A B")
        );
        assert_eq!(page_title("<body><svg><title>Bild</title></svg>"), None);
        let (title, below) =
            heading("<h1>Mein <b>Plan</b></h1>\n<p class=x>Alles für den Garten im Blick.</p>");
        assert_eq!(title.as_deref(), Some("Mein Plan"));
        assert_eq!(below.as_deref(), Some("Alles für den Garten im Blick."));
        for other in [
            "<h1>A</h1><p>Bereit.</p>",
            "<h1>A</h1><p id=\"stand\">Noch nichts da, leg gleich los.</p>",
            "<h1>A</h1><ul></ul><p>Das steht woanders auf der Seite.</p>",
        ] {
            assert_eq!(heading(other).1, None, "{other}");
        }
    }

    #[test]
    fn sonderzeichen_werden_lesbar() {
        assert_eq!(
            plain("K&auml;se &amp; Brot &#8211; &#x41;&amp;lt;"),
            "Käse & Brot – A&lt;"
        );
        assert_eq!(quoted("\"A\" &amp; <B>"), "&quot;A&quot; &amp; &lt;B&gt;");
    }
}
