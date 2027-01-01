//! Veröffentlichte Seiten öffnen sich nach dem ersten Besuch auch ohne Internet
//! (ADR-0119). Ergänzt wird nur die vorbereitete Kopie, nie das Projekt.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::homescreen;
use super::host::PublishError;
use super::prepare::{LICENSES, SiteFile, digests};
use super::sharing::PICTURE;

/// Meldet sich auf der Seite an und hält sie danach als Service Worker bereit.
pub(super) const WORKER: &str = "app-offline.js";
const SOURCE: &str = include_str!("offline/worker.js");
const FILES: &str = "[]/*FILES*/";
/// Mehr lädt niemand ungefragt auf ein fremdes Handy.
const MAX_BYTES: u64 = 20 * 1024 * 1024;
const MAX_FILES: usize = 1000;

/// Was ohne Internet von der veröffentlichten Seite übrig bleibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Offline {
    Full,
    /// Manches ist zu groß oder kommt von fremden Adressen.
    Partly,
}

/// Was die Texte der Seite über sie verraten.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Habits {
    /// Bringt einen eigenen Service Worker mit, der geht vor.
    own: bool,
    /// Lädt etwas von fremden Adressen.
    foreign: bool,
}

static OWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"\bserviceWorker\s*\??\.\s*register\b|\bskipWaiting\s*\(|\bclients\s*\.\s*claim\b|\bprecacheAndRoute\b|\bself\s*\.\s*addEventListener\(\s*["'`]fetch"#,
    )
    .expect("Muster")
});
static FOREIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix)
        <(?:script|img|source|video|audio|iframe|embed)\b[^>]*\ssrc\s*=\s*["']?(?:https?:)?//
        | <link\b[^>]*\brel\s*=\s*["']?stylesheet\b[^>]*\bhref\s*=\s*["']?(?:https?:)?//
        | <link\b[^>]*\bhref\s*=\s*["']?(?:https?:)?//[^>]*\brel\s*=\s*["']?stylesheet\b
        | <script\b[^>]*\bimportmap\b[^>]*>[^<]*https?://
        | @import\s+(?:url\(\s*)?["']?(?:https?:)?//
        | \burl\(\s*["']?(?:https?:)?//
        | \b(?:from|import)\s*\(?\s*["'`]https?://
        | \bfetch\(\s*["'`]https?://"#,
    )
    .expect("Muster")
});

pub(super) fn habits(texts: &[(&str, String)]) -> Habits {
    let any = |ends: &[&str], pattern: &Regex| {
        texts
            .iter()
            .any(|(path, text)| ends.iter().any(|e| path.ends_with(e)) && pattern.is_match(text))
    };
    Habits {
        own: any(&[".js", ".mjs", ".html"], &OWN),
        foreign: any(&[".js", ".mjs", ".html", ".css"], &FOREIGN),
    }
}

/// Dateien, die nie ein Besucher sieht oder die der Anbieter für sich behält.
fn unseen(path: &str) -> bool {
    path.ends_with(".map")
        || path.starts_with(".well-known/")
        || [
            LICENSES,
            PICTURE,
            "_headers",
            "_redirects",
            "robots.txt",
            "sitemap.xml",
        ]
        .contains(&path)
}

/// Ohne sie geht die Seite nicht auf. Die Startseite zuerst.
fn weight(path: &str) -> u8 {
    const NEEDED: [&str; 6] = [".html", ".css", ".js", ".mjs", ".json", ".wasm"];
    match path {
        "index.html" => 0,
        p if NEEDED.iter().any(|e| p.ends_with(e)) => 1,
        _ => 2,
    }
}

/// Was in den Vorrat passt, und ob etwas draußen bleibt.
fn choose(files: &[SiteFile]) -> (Vec<&SiteFile>, bool) {
    let mut wanted: Vec<&SiteFile> = files.iter().filter(|f| !unseen(&f.path)).collect();
    wanted.sort_by_key(|f| (weight(&f.path), f.size, &f.path));
    let all = wanted.len();
    let mut room = MAX_BYTES;
    wanted.retain(|f| {
        let fits = f.size <= room;
        if fits {
            room -= f.size;
        }
        fits
    });
    wanted.truncate(MAX_FILES);
    let short = wanted.len() < all;
    (wanted, short)
}

/// Prüfsummen der fertigen Seite aus `paths`. Bringt sie keinen eigenen Service
/// Worker mit, kommt vorher der von DEVwerft dazu.
pub(super) fn add(
    root: &Path,
    paths: Vec<String>,
    habits: Habits,
) -> Result<(Vec<SiteFile>, Option<Offline>), PublishError> {
    let taken = fs::symlink_metadata(root.join(WORKER)).is_ok();
    let index = root.join("index.html");
    let html = (!habits.own && !taken && paths.iter().any(|p| p == "index.html"))
        .then(|| fs::read_to_string(&index).ok())
        .flatten();
    let Some(html) = html else {
        return Ok((digests(root, paths)?, None));
    };
    let at = homescreen::place(&html);
    let tag = format!("\n<script async src=\"{WORKER}\"></script>");
    let marked = format!("{}{tag}{}", &html[..at], &html[at..]);
    save(root, "index.html", &marked)?;

    let mut files = digests(root, paths)?;
    let short = restock(root, &mut files)?;
    let state = if short || habits.foreign {
        Offline::Partly
    } else {
        Offline::Full
    };
    Ok((files, Some(state)))
}

fn save(root: &Path, name: &str, text: &str) -> Result<(), PublishError> {
    fs::write(root.join(name), text).map_err(|e| PublishError::Local(format!("{name}: {e}")))
}

/// Schreibt den Service Worker passend zu `files` und sagt, ob etwas draußen bleibt.
pub(super) fn restock(root: &Path, files: &mut Vec<SiteFile>) -> Result<bool, PublishError> {
    files.retain(|f| f.path != WORKER);
    let (kept, short) = choose(files);
    // Nach Pfad sortiert, damit derselbe Stand immer dieselbe Datei ergibt.
    let mut kept: Vec<(&str, &str)> = kept
        .iter()
        .map(|f| (f.path.as_str(), &f.sha1[..16]))
        .collect();
    kept.sort_unstable();
    let list = serde_json::to_string(&kept).map_err(|e| PublishError::Local(e.to_string()))?;
    save(root, WORKER, &SOURCE.replace(FILES, &list))?;
    files.extend(digests(root, vec![WORKER.to_string()])?);
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(short)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::browser::{Browser, Size};
    use crate::trial::find_browser;
    use crate::trial::serve::Server;
    use std::sync::atomic::AtomicBool;

    fn publish(root: &Path, files: &[(&str, &str)]) -> Option<Offline> {
        let _ = fs::remove_file(root.join(WORKER));
        for (path, text) in files {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let texts: Vec<(&str, String)> = files.iter().map(|(p, t)| (*p, t.to_string())).collect();
        let paths = files.iter().map(|(p, _)| p.to_string()).collect();
        add(root, paths, habits(&texts)).unwrap().1
    }

    #[test]
    fn eigener_service_worker_geht_vor() {
        for (path, text) in [
            ("app.js", "navigator.serviceWorker.register('/sw.js')"),
            ("app.js", "navigator.serviceWorker?.register(x)"),
            ("sw.js", "self.addEventListener('fetch', f)"),
            ("sw.js", "self.skipWaiting()"),
            (WORKER, "eigen"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let page = ("index.html", "<title>A</title>");
            fs::write(dir.path().join(path), text).unwrap();
            fs::write(dir.path().join(page.0), page.1).unwrap();
            let paths = vec![page.0.to_string(), path.to_string()];
            let seen = habits(&[(path, text.to_string())]);
            let (files, state) = add(dir.path(), paths, seen).unwrap();
            assert_eq!((files.len(), state), (2, None), "{text}");
            let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
            assert_eq!((read(page.0).as_str(), read(path).as_str()), (page.1, text));
        }
        // Nur nachzusehen, ob es einen gibt, ist noch kein eigener.
        let asks = "navigator.serviceWorker.getRegistration()";
        assert!(!habits(&[("a.js", asks.into())]).own);
    }

    #[test]
    fn fremde_bausteine_werden_erkannt() {
        for (path, text, foreign) in [
            ("a.html", "<script src=\"https://cdn.x/a.js\">", true),
            ("a.html", "<img alt=x src=//x.de/a.png>", true),
            (
                "a.html",
                "<link href='https://x/a.css' rel='stylesheet'>",
                true,
            ),
            ("a.html", "<link rel=stylesheet href=https://x/a.css>", true),
            (
                "a.html",
                "<a href=\"https://x.de\">x</a><script src=a.js>",
                false,
            ),
            ("a.html", "<link rel=canonical href=https://x.de>", false),
            ("a.css", "@import \"https://x/a.css\"", true),
            ("a.css", "src: url(https://x/a.woff2)", true),
            ("a.css", "src: url(a.woff2)", false),
            ("a.js", "import x from 'https://esm.sh/x'", true),
            ("a.js", "await fetch(`https://wetter.de/${x}`)", true),
            ("a.js", "fetch('daten.json') // https://x.de", false),
            ("a.txt", "fetch('https://x.de')", false),
        ] {
            assert_eq!(habits(&[(path, text.into())]).foreign, foreign, "{text}");
        }
    }

    #[test]
    fn vorrat_bleibt_klein() {
        let file = |path: &str, size| SiteFile {
            path: path.into(),
            sha1: "0".repeat(40),
            size,
        };
        let files = [
            file("film.mp4", MAX_BYTES),
            file("bild.png", 5),
            file("app.js", 9),
            file("app.js.map", 1),
            file("_headers", 1),
            file("index.html", 7),
        ];
        let names =
            |kept: Vec<&SiteFile>| -> Vec<String> { kept.iter().map(|f| f.path.clone()).collect() };
        let (kept, short) = choose(&files);
        assert!(short);
        assert_eq!(names(kept), ["index.html", "app.js", "bild.png"]);
        assert!(!choose(&files[1..]).1);
        let many: Vec<SiteFile> = (0..=MAX_FILES).map(|n| file(&n.to_string(), 1)).collect();
        let (kept, short) = choose(&many);
        assert_eq!((kept.len(), short), (MAX_FILES, true));
    }

    #[test]
    fn gleicher_stand_ergibt_dieselbe_datei() {
        let make = |text: &str| {
            let dir = tempfile::tempdir().unwrap();
            let files = [("index.html", "<title>A</title>"), ("a 'b'.js", text)];
            let paths = files.map(|(p, t)| {
                fs::write(dir.path().join(p), t).unwrap();
                p.to_string()
            });
            add(dir.path(), paths.to_vec(), Habits::default()).unwrap();
            fs::read_to_string(dir.path().join(WORKER)).unwrap()
        };
        assert_eq!(make("1"), make("1"));
        assert_ne!(make("1"), make("2"));
        assert!(!make("1").contains(FILES));
    }

    /// Der ganze Weg im echten Browser: Besuch, neue Fassung, kein Netz, weg.
    #[test]
    fn chromium_oeffnet_die_seite_ohne_netz() {
        let programs = find_browser(None);
        let Some(program) = programs.first() else {
            eprintln!("Kein Browser auf diesem Rechner, Test entfällt.");
            return;
        };
        let page = |n: u8| {
            format!(
                "<!doctype html><title>Liste</title><p>Seite {n}<p id=x><script src=\"teile/größe 1.js\"></script>"
            )
        };
        let script = |n: u8| format!("document.getElementById('x').textContent = 'Skript {n}'");
        let version = |root: &Path, n: u8| {
            let state = publish(
                root,
                &[
                    ("index.html", &page(n)),
                    ("teile/größe 1.js", &script(n)),
                    ("gleich.css", "p{}"),
                ],
            );
            assert_eq!(state, Some(Offline::Full));
        };
        const TEXT: &str = "document.body.innerText.replace(/\\s+/g, ' ').trim()";
        const KEPT: &str = "caches.keys().then(async (names) => (await Promise.all(names.map(async (n) => (await (await caches.open(n)).keys()).length))).join())";
        const CONTROLLED: &str = "new Promise((ok) => { const t = setInterval(() => { if (navigator.serviceWorker.controller?.state === 'activated') { clearInterval(t); ok(true); } }, 20); })";
        let cancel = AtomicBool::new(false);
        let mut browser =
            Browser::start(program, &cancel).unwrap_or_else(|err| panic!("kein Start: {err:?}"));
        let size = Size {
            width: 390,
            height: 844,
            scale: 1,
            mobile: true,
        };

        // Erster Besuch, dann eine neue Fassung, dann kein Netz mehr.
        let dir = tempfile::tempdir().unwrap();
        version(dir.path(), 1);
        let server = Server::start(dir.path()).unwrap();
        browser.open(&server.url(), size, "de").unwrap();
        assert_eq!(browser.evaluate(TEXT).unwrap(), "Seite 1 Skript 1");
        browser.evaluate(CONTROLLED).unwrap();
        assert_eq!(browser.evaluate(KEPT).unwrap(), "3");
        version(dir.path(), 2);
        browser.reload().unwrap();
        assert_eq!(browser.evaluate(TEXT).unwrap(), "Seite 2 Skript 2");
        browser
            .evaluate("navigator.serviceWorker.ready.then((r) => r.update()).then(async (r) => { while (r.installing || r.waiting || r.active.state !== 'activated') await new Promise((ok) => setTimeout(ok, 20)); })")
            .unwrap();
        assert_eq!(browser.evaluate(KEPT).unwrap(), "3");
        drop(server);
        browser.reload().unwrap();
        assert_eq!(browser.evaluate(TEXT).unwrap(), "Seite 2 Skript 2");

        // Offline genommen: Nach dem nächsten Besuch ist nichts mehr da.
        version(dir.path(), 3);
        let server = Server::start(dir.path()).unwrap();
        browser.open(&server.url(), size, "de").unwrap();
        browser.evaluate(CONTROLLED).unwrap();
        for name in ["index.html", WORKER] {
            fs::remove_file(dir.path().join(name)).unwrap();
        }
        browser.reload().unwrap();
        assert_eq!(browser.evaluate(TEXT).unwrap(), "404");
        browser
            .evaluate("(async () => { while ((await caches.keys()).length || (await navigator.serviceWorker.getRegistrations()).length) await new Promise((ok) => setTimeout(ok, 20)); })()")
            .unwrap();
        drop(server);
        browser.reload().unwrap();
        let shown = browser.evaluate(TEXT).unwrap();
        assert!(!shown.as_str().unwrap().contains("Seite"), "{shown}");
    }
}
