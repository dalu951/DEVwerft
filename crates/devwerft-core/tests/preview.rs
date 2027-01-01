//! Ändern per Klick (ADR-0071) mit einem echten Browser, ohne Netz und ohne
//! Agent. Fehlt auf dem Rechner ein Browser, entfallen diese Tests.

use std::fs;
use std::ops::Deref;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::design::{self, DesignChoice, Knob, adjust};
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{Journey, LogKind, NewJourney, Retouch, prepare, retouch};
use devwerft_core::preview::{Direct, Element, Failure, Preview, Scene, Spot};
use devwerft_core::trial::{KEPT, Report, Route, Shown, Step, find_browser, keep, kept};

#[path = "common/lines.rs"]
mod lines;

const PAGE: &str = r##"<!doctype html><html lang="de"><meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<link rel="stylesheet" href="design/tokens.css">
<style>
:root { --knopf: var(--color-primary); }
body { margin: 0; color: var(--color-text); font-family: var(--font-body); background: var(--color-bg); }
h1 { font-family: var(--font-heading); }
#neu { background: var(--knopf); color: var(--color-on-primary); border: 0; border-radius: var(--radius-md); transition: background .1s; }
#neu:hover { background: var(--color-primary-hover); }
.karte { background: #fafafa; margin-top: 1200px; height: 80px; }
</style>
<title>Einkauf</title>
<h1>Einkauf</h1>
<button id="neu">Neuer Eintrag</button>
<input placeholder="Suchen">
<a href="#/liste">Zur Liste</a>
<p id="ort"></p>
<div style="display:none">Unsichtbar</div>
<div class="karte">Ganz unten</div>
<x-karte></x-karte>
<script>
customElements.define("x-karte", class extends HTMLElement {
  connectedCallback() { this.attachShadow({ mode: "open" }).innerHTML = "<b>Im Schatten</b>"; }
});
const zeige = () => { ort.textContent = `Ort ${location.hash}`; };
addEventListener("hashchange", zeige); zeige();
neu.onclick = () => { const p = document.createElement("p"); p.textContent = "Eintrag " + document.querySelector("input").value; document.querySelector("h1").after(p); };
</script></html>"##;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn product(files: &[(&str, &str)]) -> (tempfile::TempDir, Journey) {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    design::write(dir.path(), &DesignChoice::default()).unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let base = prepare(dir.path()).unwrap();
    let new = NewJourney {
        project: dir.path().to_path_buf(),
        name: "Einkauf".into(),
        idea: "Liste".into(),
        harness: HarnessKind::Claude,
        language: "de".into(),
        trust: true,
        hooks: false,
        helper: None,
    };
    (dir, Journey::new(new, &base, 1))
}

/// Wartet am Ende, bis Browser und Produkt wirklich weg sind. Endet der Test
/// vorher, laufen sie auf dem Rechner weiter.
struct Open {
    preview: Option<Preview>,
    stop: Arc<AtomicBool>,
}

impl Deref for Open {
    type Target = Preview;

    fn deref(&self) -> &Preview {
        self.preview.as_ref().unwrap()
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.preview = None;
        let since = Instant::now();
        // Der Faden der Vorschau gibt `stop` erst nach dem Aufräumen her.
        while Arc::strong_count(&self.stop) > 1 && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn open(dir: &Path) -> Option<Open> {
    if find_browser(None).is_empty() {
        eprintln!("Kein Browser auf diesem Rechner, Test entfällt.");
        return None;
    }
    let stop = Arc::default();
    let preview =
        Preview::open(dir.to_path_buf(), Vec::new(), "de", None, Arc::clone(&stop)).unwrap();
    Some(Open {
        preview: Some(preview),
        stop,
    })
}

fn named<'a>(scene: &'a Scene, kind: &str, label: &str) -> &'a Element {
    scene
        .elements
        .iter()
        .find(|e| e.kind == kind && e.label == label)
        .unwrap_or_else(|| panic!("{kind} {label} fehlt: {:#?}", scene.elements))
}

fn pick(preview: &Preview, kind: &str, label: &str) -> Spot {
    let scene = preview.run(|s| s.scene()).unwrap();
    let id = named(&scene, kind, label).id;
    preview.run(move |s| s.inspect(id)).unwrap()
}

fn paint<'a>(spot: &'a Spot, part: &str) -> Option<&'a str> {
    spot.paints
        .iter()
        .find(|p| p.part == part)
        .map(|p| p.token.as_str())
}

#[test]
fn zeigt_beschreibt_und_bedient_die_seite() {
    let (dir, _) = product(&[("index.html", PAGE)]);
    let Some(preview) = open(dir.path()) else {
        return;
    };
    let scene = preview.run(|s| s.scene()).unwrap();
    assert!(scene.picture.starts_with("data:image/png;base64,"));
    assert_eq!((scene.width, scene.phone), (1280, false));
    let all: Vec<&str> = scene.elements.iter().map(|e| e.label.as_str()).collect();
    for hidden in ["Unsichtbar", "Ganz unten"] {
        assert!(!all.contains(&hidden), "{all:?}");
    }
    named(&scene, "field", "Suchen");
    named(&scene, "link", "Zur Liste");
    let button = named(&scene, "button", "Neuer Eintrag").clone();
    assert_eq!(button.selector, "#neu");
    assert_eq!(scene.elements[button.parent.unwrap()].kind, "page");

    let field = named(&scene, "field", "Suchen").clone();
    let after = preview
        .run(move |s| {
            s.click(field.x + 5.0, field.y + 5.0)?;
            s.enter("Milch")?;
            s.click(button.x + 5.0, button.y + 5.0)?;
            s.scene()
        })
        .unwrap();
    named(&after, "text", "Eintrag Milch");

    // Der Zeiger steht noch auf dem Knopf, gemeint ist aber seine normale Farbe.
    let spot = pick(&preview, "button", "Neuer Eintrag");
    assert_eq!(paint(&spot, "background"), Some("color-primary"));
    assert_eq!(paint(&spot, "text"), Some("color-on-primary"));
    assert_eq!(paint(&spot, "corners"), Some("radius-md"));
    assert_eq!(paint(&spot, "border"), None);
    assert_eq!(spot.paints[1].value, "#2563eb");
    assert_eq!(spot.direct, Some(Direct::Ready));
    assert_eq!(spot.places[0].file, "index.html");
    assert!(!spot.dark);
    let title = pick(&preview, "heading", "Einkauf");
    assert_eq!(paint(&title, "font"), Some("font-heading"));
    assert_eq!(paint(&title, "text"), Some("color-text"));

    let link = named(&after, "link", "Zur Liste").clone();
    let moved = preview
        .run(move |s| {
            s.click(link.x + 5.0, link.y + 5.0)?;
            s.scroll(2000.0)?;
            s.scene()
        })
        .unwrap();
    assert_eq!(moved.page, "/#/liste");
    assert!(moved.scroll > 100.0 && moved.full > 1200.0);
    let card = named(&moved, "text", "Ganz unten").clone();
    named(&moved, "text", "Im Schatten");
    let marked = preview.run(move |s| s.mark(card.id, 3)).unwrap();
    assert!(marked.starts_with(b"\x89PNG"));
    let spot = pick(&preview, "text", "Ganz unten");
    // Fest eingetragene Farben gehören keiner Variable.
    assert_eq!(paint(&spot, "background"), None);
    assert!(!spot.html.contains("devwerft"));

    let phone = preview
        .run(|s| {
            s.show_as(true)?;
            s.scene()
        })
        .unwrap();
    assert_eq!((phone.width, phone.phone), (390, true));
    assert_eq!(phone.page, "/#/liste");
    let fresh = preview
        .run(|s| {
            s.restart()?;
            s.scene()
        })
        .unwrap();
    assert_eq!(fresh.page, "/");
    let gone = preview.run(|s| s.inspect(9999));
    assert_eq!(gone.unwrap_err(), Failure::Gone);
}

#[test]
fn text_und_farbe_aendern_sich_ohne_agent() {
    let (dir, mut journey) = product(&[
        ("index.html", PAGE),
        (
            "test/seite.test.js",
            "assert.equal(knopf, 'Neuer Eintrag');",
        ),
        ("notiz.txt", "alt"),
    ]);
    journey.trial = Some(Report {
        features: vec![Shown {
            feature: "Eintragen".into(),
            route: Some(Route {
                feature: "Eintragen".into(),
                steps: vec![Step::Click {
                    on: "neuer eintrag".into(),
                }],
            }),
            ..Shown::default()
        }],
        ..Report::default()
    });
    let Some(preview) = open(dir.path()) else {
        return;
    };
    let spot = pick(&preview, "button", "Neuer Eintrag");
    fs::write(dir.path().join("notiz.txt"), "neu").unwrap();
    let change = Retouch::Text {
        clues: spot.clues.clone(),
        new: "Dazu damit".into(),
    };
    // Der aufgehobene Klickweg zieht im selben Commit mit (ADR-0125).
    let test = Route {
        feature: "Eintragen".into(),
        steps: vec![
            Step::Click {
                on: "Neuer Eintrag".into(),
            },
            Step::Expect {
                text: "Eintrag".into(),
            },
        ],
    };
    keep(dir.path(), &[test], "de").unwrap();
    git(dir.path(), &["add", KEPT]);
    git(
        dir.path(),
        &["commit", "-qm", "test: Klickwege", "--", KEPT],
    );
    retouch(&mut journey, &change, "Text: Dazu damit", 5).unwrap();
    let on = Step::Click {
        on: "Dazu damit".into(),
    };
    assert_eq!(kept(dir.path()).unwrap()[0].steps[0], on);
    // Eigene offene Änderungen bekamen einen eigenen Commit.
    assert_eq!(
        git(dir.path(), &["show", "--name-only", "--format=", "HEAD"]),
        format!("{KEPT}\nindex.html\ntest/seite.test.js")
    );
    assert_eq!(git(dir.path(), &["status", "--porcelain"]), "");
    assert_eq!(
        journey.savepoints[0].commit,
        git(dir.path(), &["rev-parse", "HEAD"])
    );
    assert_eq!(journey.log[0].kind, LogKind::Edited);
    let route = journey.trial.as_ref().unwrap().features[0].route.clone();
    assert_eq!(
        route.unwrap().steps,
        [Step::Click {
            on: "Dazu damit".into()
        }]
    );
    let shown = preview.run(|s| {
        s.refresh()?;
        s.shows("Dazu damit")
    });
    assert_eq!(shown, Ok(true));

    let was = design::load(dir.path()).unwrap().unwrap();
    let next = adjust(
        &was,
        &Knob::Color {
            token: "color-primary".into(),
            value: "#0f766e".into(),
            dark: false,
        },
    )
    .unwrap();
    // Erst nur in der Vorschau, dann im Projekt.
    let color = |preview: &Preview| {
        let spot = pick(preview, "button", "Dazu damit");
        let html = fs::read_to_string(dir.path().join("design/tokens.css")).unwrap();
        (
            paint(&spot, "background").is_some(),
            html.contains("#0f766e"),
        )
    };
    let tried = next.clone();
    let before = preview.run(|s| s.scene()).unwrap().picture;
    let trying = preview
        .run(move |s| {
            s.try_out(Some(&tried))?;
            s.scene()
        })
        .unwrap()
        .picture;
    assert_ne!(before, trying);
    assert!(!color(&preview).1);
    let back = preview
        .run(|s| {
            s.try_out(None)?;
            s.scene()
        })
        .unwrap()
        .picture;
    assert_eq!(before, back);
    let change = Retouch::Design {
        choice: Box::new(next),
    };
    retouch(&mut journey, &change, "Hauptfarbe", 6).unwrap();
    let saved = preview
        .run(|s| {
            s.refresh()?;
            s.scene()
        })
        .unwrap()
        .picture;
    assert_eq!(saved, trying);
    assert_eq!(color(&preview), (true, true));
    assert_eq!(journey.savepoints.len(), 2);
    let design = design::load(dir.path()).unwrap().unwrap();
    assert_eq!(design.primary, "#0f766e");
    assert!(design.overrides.is_empty());
}

/// Mitten in einem Übergang stimmt keine Farbe. Gezeigt wird, was am Ende gilt.
#[test]
fn bilder_warten_nicht_auf_langsame_uebergaenge() {
    let slow = PAGE.replace("background .1s", "background 5s");
    assert_ne!(slow, PAGE);
    let (dir, _) = product(&[("index.html", &slow)]);
    let Some(preview) = open(dir.path()) else {
        return;
    };
    let was = design::load(dir.path()).unwrap().unwrap();
    let knob = Knob::Color {
        token: "color-primary".into(),
        value: "#0f766e".into(),
        dark: false,
    };
    let next = adjust(&was, &knob).unwrap();
    let tried = next.clone();
    let (before, trying, back) = preview
        .run(move |s| {
            let before = s.scene()?.picture;
            s.try_out(Some(&tried))?;
            let trying = s.scene()?.picture;
            s.try_out(None)?;
            Ok((before, trying, s.scene()?.picture))
        })
        .unwrap();
    assert_ne!(before, trying);
    assert!(before == back, "Zurückgenommene Farbe ist noch zu sehen");
    design::write(dir.path(), &next).unwrap();
    let saved = preview
        .run(|s| {
            s.refresh()?;
            s.scene()
        })
        .unwrap();
    assert!(saved.picture == trying, "Vorschau zeigt eine andere Farbe");
}

#[test]
fn server_startet_nach_einer_aenderung_neu_und_endet_mit_der_vorschau() {
    let server = r#"
const page = require("fs").readFileSync("seite.html", "utf8");
require("http").createServer((_, r) => { r.setHeader("content-type", "text/html; charset=utf-8"); r.end(page); })
  .listen(process.env.PORT, "127.0.0.1", () => console.log(`http://localhost:${process.env.PORT}`));
"#;
    let (dir, mut journey) = product(&[
        ("package.json", r#"{"scripts":{"start":"node server.js"}}"#),
        ("server.js", server),
        ("seite.html", "<h1>Hallo</h1>"),
    ]);
    let Some(preview) = open(dir.path()) else {
        return;
    };
    let spot = pick(&preview, "heading", "Hallo");
    let change = Retouch::Text {
        clues: spot.clues,
        new: "Moin".into(),
    };
    retouch(&mut journey, &change, "Moin", 5).unwrap();
    let shown = preview.run(|s| {
        s.refresh()?;
        s.shows("Moin")
    });
    assert_eq!(shown, Ok(true));
}

#[test]
fn ein_hook_der_ablehnt_laesst_alles_beim_alten() {
    let (dir, mut journey) = product(&[("index.html", PAGE)]);
    let hook = dir.path().join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let change = Retouch::Text {
        clues: devwerft_core::preview::Clues {
            text: Some("Neuer Eintrag".into()),
            tag: "button".into(),
            ..Default::default()
        },
        new: "Weg".into(),
    };
    assert!(retouch(&mut journey, &change, "x", 5).is_err());
    assert_eq!(git(dir.path(), &["status", "--porcelain"]), "");
    assert_eq!(lines::text(dir.path().join("index.html")), PAGE);
    assert!(journey.savepoints.is_empty());
}

#[test]
fn nennt_den_grund_wenn_es_nichts_zu_sehen_gibt() {
    if find_browser(None).is_empty() {
        return;
    }
    let (dir, _) = product(&[("main.py", "print(1)")]);
    let opened = |stop| Preview::open(dir.path().to_path_buf(), Vec::new(), "de", None, stop).err();
    assert_eq!(opened(Arc::default()), Some(Failure::NoPage));
    fs::write(
        dir.path().join("package.json"),
        r#"{"scripts":{"start":"node -e \"setInterval(() => {}, 1000)\""}}"#,
    )
    .unwrap();
    // Wer die Ansicht verlässt, wartet nicht auf den Start.
    let stop = Arc::new(AtomicBool::new(false));
    stop.store(true, Ordering::Relaxed);
    assert_eq!(opened(stop), Some(Failure::Closed));
}

/// Stürzt DEVwerft ab, räumt niemand mehr auf. Der Browser muss trotzdem enden.
#[cfg(unix)]
#[test]
fn nach_einem_absturz_bleibt_kein_browser_zurueck() {
    const CRASH: &str = "DEVWERFT_TEST_ABSTURZ";
    let (dir, _) = product(&[("index.html", PAGE)]);
    if std::env::var_os(CRASH).is_some() {
        let _open = open(dir.path());
        std::process::abort();
    }
    if find_browser(None).is_empty() {
        return;
    }
    // Der Browser legt sein Profil hier ab, daran ist er zu erkennen.
    let place = tempfile::tempdir().unwrap();
    let mark = format!("--user-data-dir={}", place.path().display());
    let left = || {
        let out = Command::new("ps").args(["-axo", "args="]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).matches(&mark).count()
    };
    let crashed = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "nach_einem_absturz_bleibt_kein_browser_zurueck"])
        .env(CRASH, "1")
        .env("TMPDIR", place.path())
        .output()
        .unwrap();
    assert!(!crashed.status.success());
    assert!(
        fs::read_dir(place.path()).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with("devwerft-browser-")),
        "Der Browser lief gar nicht"
    );
    let since = Instant::now();
    while left() > 0 {
        assert!(
            since.elapsed() < Duration::from_secs(10),
            "{} übrig",
            left()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn vorschau_verlaesst_eigenen_port_nicht_und_sperrt_geheimnis_leaks() {
    if find_browser(None).is_empty() {
        return;
    }
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let other_port = other.local_addr().unwrap().port();
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for stream in other.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let body = "<h1>Fremder Port</h1>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let html = format!(
        r#"<!doctype html><html lang="de"><meta charset="utf-8">
<h1>Eigen</h1>
<a id="weg" href="http://127.0.0.1:{other_port}/fremd">Anderer Port</a>
</html>"#
    );
    let (dir, _) = product(&[("index.html", &html)]);
    let Some(preview) = open(dir.path()) else {
        return;
    };
    let scene = preview.run(|s| s.scene()).unwrap();
    let link = named(&scene, "link", "Anderer Port").clone();
    let back = preview
        .run(move |s| {
            s.click(link.x + 5.0, link.y + 5.0)?;
            s.scene()
        })
        .unwrap();
    named(&back, "heading", "Eigen");

    // Ein Geheimnis aus der Produkt-Umgebung, das im Browser ankommt, sperrt Bilder.
    let secret = "sk-vorschau-geheim-987654";
    let leak_server = r#"
require("http").createServer((_, r) => {
  r.setHeader("content-type", "text/html; charset=utf-8");
  r.end("<h1>" + process.env.API_KEY + "</h1>");
}).listen(process.env.PORT, "127.0.0.1", () => console.log(`http://localhost:${process.env.PORT}`));
"#;
    let (leak_dir, _) = product(&[
        ("package.json", r#"{"scripts":{"start":"node server.js"}}"#),
        ("server.js", leak_server),
    ]);
    let stop = Arc::default();
    let env = vec![("API_KEY".into(), secret.into())];
    let leak_preview = Open {
        preview: Some(
            Preview::open(
                leak_dir.path().to_path_buf(),
                env,
                "de",
                None,
                Arc::clone(&stop),
            )
            .unwrap(),
        ),
        stop,
    };
    let err = leak_preview.run(|s| s.scene()).unwrap_err();
    assert!(!err.to_string().contains(secret), "{err}");
    assert!(
        err.to_string().contains("Zugangsschlüssel"),
        "unerwarteter Fehler: {err}"
    );
}
