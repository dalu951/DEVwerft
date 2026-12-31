//! Wie die Seite aussieht, wenn jemand ihren Link verschickt, und ob sie rund ist
//! (ADR-0158). Ergänzt wird nur die vorbereitete Kopie, nie das Projekt, und nur,
//! was das Produkt nicht selbst sagt.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::draft::copy_files;
use super::homescreen;
use super::host::PublishError;
use super::links::{DeadLink, Scope, dead};
use super::markup::{heading, is_page, is_whole_page, meta, page_title, plain, quoted, tags};
use super::offline;
use super::prepare::{Site, digests};
use crate::trial::portrait::{HEIGHT, Portrait, WIDTH, portrait};

/// Das Bild der Startseite.
pub(super) const PICTURE: &str = "app-share.jpg";
const REDIRECTS: &str = "_redirects";
/// WhatsApp zeigt ein bis zwei Zeilen, mehr nimmt kaum ein Dienst.
const MAX_TITLE: usize = 90;
const MAX_DESCRIPTION: usize = 200;

static CHARSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<meta\b[^>]*\bcharset\b[^>]*>").expect("Muster"));

/// Womit das Bild der Startseite entsteht.
pub struct Camera<'a> {
    /// Ordner eines nachgeladenen Browsers.
    pub browser: Option<&'a Path>,
    /// Sprache des Produkts (`de` oder `en`).
    pub language: &'a str,
    pub cancel: &'a AtomicBool,
}

impl Camera<'_> {
    pub(super) fn take(&self, root: &Path) -> Option<Portrait> {
        portrait(root, self.language, self.browser, self.cancel)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Picture {
    #[default]
    None,
    /// Das Produkt nennt selbst eines.
    Own,
    /// Die Startseite, wie ein neuer Besucher sie sieht.
    Page,
    /// Das Symbol für den Startbildschirm (ADR-0109).
    Icon,
}

impl Picture {
    /// Datei und Größe eines Bildes, das DEVwerft ergänzt hat.
    fn file(self) -> Option<(&'static str, u32, u32)> {
        match self {
            Self::Page => Some((PICTURE, WIDTH, HEIGHT)),
            Self::Icon => Some((
                homescreen::LARGE.0,
                homescreen::LARGE.1,
                homescreen::LARGE.1,
            )),
            Self::None | Self::Own => None,
        }
    }
}

/// Was beim Teilen des Links erscheint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub title: String,
    pub description: Option<String>,
    pub picture: Picture,
}

/// Was der Seite zum Rundsein fehlt. Nichts davon hält sie auf.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gaps {
    /// Verweise auf eigene Seiten und Dateien, die es nicht gibt.
    pub links: Vec<DeadLink>,
    /// Die Startseite sagt nicht, in welcher Sprache sie ist.
    pub no_language: bool,
    /// Es gibt keine eigene Seite für „Nicht gefunden“.
    pub no_not_found: bool,
}

/// Sucht Lücken in den Seiten, die online gehen. `drawn` ist die Startseite, wie sie
/// nach dem Laden im Browser steht.
pub(super) fn gaps(
    paths: &[&str],
    texts: &[(&str, &str)],
    drawn: Option<&str>,
    scope: Scope,
) -> Gaps {
    let files: BTreeSet<&str> = paths.iter().copied().collect();
    let text = |name: &str| {
        texts
            .iter()
            .find(|(path, _)| *path == name)
            .map(|(_, text)| *text)
    };
    let rules = text(REDIRECTS).unwrap_or_default();
    let mut links = dead(&files, texts, rules, scope);
    if let Some(html) = drawn {
        for link in dead(&files, &[("index.html", html)], rules, Scope::Files) {
            if !links.iter().any(|l| l.target == link.target) {
                links.push(link);
            }
        }
    }
    let says_language = |html: &str| {
        tags(html)
            .iter()
            .any(|t| t.name == "html" && t.get("lang").is_some_and(|l| !l.is_empty()))
    };
    Gaps {
        links,
        no_language: text("index.html").is_some_and(|html| !says_language(html)),
        no_not_found: !files.contains("404.html")
            && !rules
                .lines()
                .any(|line| line.split_whitespace().next() == Some("/*")),
    }
}

fn shorten(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let cut: String = text.chars().take(most).collect();
    // Nicht mitten im Wort und nie mitten in `&amp;`.
    let cut = cut.rsplit_once(' ').map_or("", |(words, _)| words);
    format!("{} …", cut.trim_end_matches([',', ';', '.', ' ']))
}

/// Stelle für neue Angaben: nie vor der Angabe des Zeichensatzes, sonst fände der
/// Browser sie zu spät.
fn place(html: &str) -> usize {
    let at = homescreen::place(html);
    CHARSET
        .find(html)
        .filter(|m| !homescreen::in_body(&html[..m.start()]))
        .map_or(at, |m| at.max(m.end()))
}

fn insert(html: &str, tags: &[String]) -> String {
    let at = place(html);
    let tags: String = tags.iter().map(|t| format!("\n{t}")).collect();
    format!("{}{tags}{}", &html[..at], &html[at..])
}

fn property(name: &str, content: &str) -> String {
    format!("<meta property=\"{name}\" content=\"{}\">", quoted(content))
}

/// Ergänzt Titel, Beschreibung und Bild in `root` und nennt die neuen Dateien. Das
/// Bild wird erst mit der Adresse eingetragen ([`Site::finished`]).
pub(super) fn add(
    root: &Path,
    folder: &str,
    drawn: Option<&Portrait>,
) -> Result<(Vec<String>, Preview), PublishError> {
    let index = root.join("index.html");
    let html = fs::symlink_metadata(&index)
        .is_ok_and(|m| m.is_file())
        .then(|| fs::read_to_string(&index).ok())
        .flatten();
    let Some(html) = html else {
        return Ok((Vec::new(), Preview::default()));
    };
    let save = |name: &str, content: &[u8]| {
        fs::write(root.join(name), content).map_err(|e| PublishError::Local(format!("{name}: {e}")))
    };
    let known = tags(&html);
    let own = |key: &str| meta(&known, key).map(str::to_string);
    let rendered = drawn.map(|d| d.html.as_str()).unwrap_or_default();
    let ((top, below), (top_drawn, below_drawn)) = (heading(&html), heading(rendered));

    let own_title = page_title(&html);
    let title = own_title
        .clone()
        .or_else(|| page_title(rendered))
        .or(top)
        .or(top_drawn)
        .map_or_else(|| folder.to_string(), |t| shorten(&t, MAX_TITLE));
    let own_description = own("description");
    let description = own_description
        .clone()
        .or(below)
        .or(below_drawn)
        .map(|d| shorten(&d, MAX_DESCRIPTION));

    let mut new = Vec::new();
    if own_title.is_none() {
        new.push(format!("<title>{}</title>", quoted(&title)));
    }
    if let (None, Some(text)) = (&own_description, &description) {
        new.push(format!(
            "<meta name=\"description\" content=\"{}\">",
            quoted(text)
        ));
    }
    for (key, value) in [
        ("og:type", Some("website")),
        ("og:title", Some(title.as_str())),
        ("og:description", description.as_deref()),
    ] {
        if let (None, Some(value)) = (own(key), value) {
            new.push(property(key, value));
        }
    }
    if !new.is_empty() {
        save("index.html", insert(&html, &new).as_bytes())?;
    }

    let mut added = Vec::new();
    let free = fs::symlink_metadata(root.join(PICTURE)).is_err();
    let picture = match drawn.and_then(|d| d.jpeg.as_ref()) {
        _ if own("og:image").or_else(|| own("og:image:url")).is_some() => Picture::Own,
        Some(jpeg) if free => {
            save(PICTURE, jpeg)?;
            added.push(PICTURE.to_string());
            Picture::Page
        }
        _ => Picture::None,
    };
    let preview = Preview {
        title: plain(&own("og:title").unwrap_or(title)),
        description: own("og:description").or(description).map(|d| plain(&d)),
        picture,
    };
    Ok((added, preview))
}

impl Site {
    /// Die Startseite unter den Dateien.
    pub(super) fn index(&self) -> &'static str {
        if self.server {
            "public/index.html"
        } else {
            "index.html"
        }
    }

    /// Dieselbe Seite, in jeder ganzen HTML-Seite um Angaben ergänzt.
    pub(super) fn with_tags(
        &self,
        tags: impl Fn(&str, &str) -> Vec<String>,
    ) -> Result<Site, PublishError> {
        let (work, root) = copy_files(&self.root, &self.files)?;
        for file in &self.files {
            let Some(html) = is_page(&file.path)
                .then(|| self.read_text(&file.path))
                .flatten()
                .filter(|html| file.path == self.index() || is_whole_page(&file.path, html))
            else {
                continue;
            };
            let new = tags(&file.path, &html);
            if !new.is_empty() {
                fs::write(root.join(&file.path), insert(&html, &new))
                    .map_err(|e| PublishError::Local(format!("{}: {e}", file.path)))?;
            }
        }
        let paths = self.files.iter().map(|f| f.path.clone()).collect();
        Ok(Site {
            _work: work,
            files: digests(&root, paths)?,
            root,
            server: self.server,
            commit: self.commit.clone(),
            needs_server: self.needs_server,
            app: self.app,
            offline: self.offline,
            no_legal: self.no_legal,
            survey: self.survey.clone(),
            licenses: self.licenses.clone(),
            preview: self.preview.clone(),
            gaps: self.gaps.clone(),
        })
    }

    /// Die Seite, wie sie unter `url` steht: Das Bild zum Teilen braucht eine
    /// vollständige Adresse. Mit `hidden` bittet jede Seite Suchmaschinen, sie nicht
    /// aufzunehmen. Der vorbereitete Stand bleibt, wie er ist.
    pub fn finished(&self, url: Option<&str>, hidden: bool) -> Result<Site, PublishError> {
        let index = self.index();
        let mut site = self.with_tags(|path, html| {
            let mut new = Vec::new();
            if hidden {
                new.push("<meta name=\"robots\" content=\"noindex\">".to_string());
            }
            let Some(url) = url.filter(|_| path == index) else {
                return new;
            };
            let base = format!("{}/", url.trim_end_matches('/'));
            let known = tags(html);
            if meta(&known, "og:url").is_none() {
                new.push(property("og:url", &base));
            }
            if let Some((file, width, height)) = self.preview.picture.file() {
                new.push(property("og:image", &format!("{base}{file}")));
                new.push(property("og:image:width", &width.to_string()));
                new.push(property("og:image:height", &height.to_string()));
                if self.preview.picture == Picture::Page && meta(&known, "twitter:card").is_none() {
                    new.push(
                        "<meta name=\"twitter:card\" content=\"summary_large_image\">".to_string(),
                    );
                }
            }
            new
        })?;
        if site.offline.is_some() {
            // Der Vorrat für unterwegs kennt die Prüfsummen der Seiten.
            offline::restock(&site.root, &mut site.files)?;
        }
        Ok(site)
    }

    /// Das Bild zum Teilen, falls DEVwerft es ergänzt hat, mit seiner Art.
    pub fn picture(&self) -> Option<(&'static str, Vec<u8>)> {
        let (file, ..) = self.preview.picture.file()?;
        let kind = if file.ends_with(".jpg") {
            "image/jpeg"
        } else {
            "image/png"
        };
        Some((kind, self.read(file).ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(html: &str, drawn: Option<&Portrait>) -> (String, Preview, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index.html");
        fs::write(&index, html).unwrap();
        let (added, preview) = add(dir.path(), "mein-ordner", drawn).unwrap();
        (fs::read_to_string(index).unwrap(), preview, added)
    }

    #[test]
    fn eigene_angaben_bleiben() {
        let own = "<!doctype html><title>A</title><meta name=description content=B>\
            <meta property=og:type content=article><meta property=og:title content='C &amp; D'>\
            <meta property=og:description content=E><meta property=og:image content=x.png>";
        let drawn = Portrait {
            html: String::new(),
            jpeg: Some(vec![1]),
        };
        let (html, preview, added) = page(own, Some(&drawn));
        assert_eq!(html, own);
        assert_eq!(added, Vec::<String>::new());
        assert_eq!(
            preview,
            Preview {
                title: "C & D".into(),
                description: Some("E".into()),
                picture: Picture::Own,
            }
        );
    }

    #[test]
    fn ergaenzt_was_fehlt_hinter_dem_zeichensatz() {
        let (html, preview, _) = page(
            "<html><head><meta charset=\"utf-8\"></head><h1>Gieß\"plan\"</h1><p>Wann welche Pflanze Wasser braucht.</p>",
            None,
        );
        assert!(html.starts_with(
            "<html><head><meta charset=\"utf-8\">\n<title>Gieß&quot;plan&quot;</title>\n<meta name=\"description\" content=\"Wann welche"
        ), "{html}");
        assert!(html.contains("<meta property=\"og:title\" content=\"Gieß&quot;plan&quot;\">"));
        assert_eq!(preview.title, "Gieß\"plan\"");
        assert_eq!(
            preview.description.as_deref(),
            Some("Wann welche Pflanze Wasser braucht.")
        );
        // Ohne jeden Hinweis bleibt der Name des Ordners, erfunden wird nichts.
        let (html, preview, _) = page("<p>x", None);
        assert_eq!(
            (preview.title.as_str(), preview.description),
            ("mein-ordner", None)
        );
        assert!(!html.contains("description"));
    }

    #[test]
    fn was_erst_das_skript_zeichnet_zaehlt_mit() {
        let drawn = Portrait {
            html: "<title>Rezepte</title><h1>R</h1><p>Kochen mit dem, was da ist.</p>".into(),
            jpeg: Some(vec![1, 2]),
        };
        let (html, preview, added) = page("<div id=app></div>", Some(&drawn));
        assert!(html.contains("<title>Rezepte</title>"));
        assert_eq!(
            preview.description.as_deref(),
            Some("Kochen mit dem, was da ist.")
        );
        assert_eq!(
            (preview.picture, added),
            (Picture::Page, vec![PICTURE.to_string()])
        );
        // Die Adresse fehlt noch, also auch das Bild.
        assert!(!html.contains("og:image"));
    }

    #[test]
    fn kuerzt_an_wortgrenzen() {
        assert_eq!(shorten("eins zwei", 9), "eins zwei");
        assert_eq!(shorten("eins, zwei drei", 9), "eins …");
        assert_eq!(shorten("Obst &amp; Gemüse", 8), "Obst …");
    }

    #[test]
    fn sprache_und_nicht_gefunden() {
        let look = |paths: &[&str], texts: &[(&str, &str)]| {
            let gaps = gaps(paths, texts, None, Scope::All);
            (gaps.no_language, gaps.no_not_found)
        };
        let index = [("index.html", "<html lang=de><title>x</title>")];
        assert_eq!(look(&["index.html"], &index), (false, true));
        assert_eq!(look(&["index.html", "404.html"], &index), (false, false));
        let texts = [
            ("index.html", "<html lang=''>"),
            ("_redirects", "/* /index.html 200"),
        ];
        assert_eq!(look(&["index.html", "_redirects"], &texts), (true, false));
    }
}
