//! Veröffentlichen (ADR-0044): vorbereiten, Netlify, Gegenprobe. Ohne Netz.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use devwerft_core::care::DirRunner;
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse, Method};
use devwerft_core::publish::{
    Camera, Host, Netlify, Obstacle, Picture, Publication, PublishError, PublishStore, Site,
    Target, changed_since, export, prepare, prepare_pictured,
};
use devwerft_core::trial::find_browser;

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(ok.status.success(), "{args:?}: {ok:?}");
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    write(dir.path(), files);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "stand"]);
    dir
}

/// Statt npm: schreibt beim Bauen die vorgegebenen Dateien.
#[derive(Default)]
struct Builder {
    makes: Vec<(&'static str, &'static str)>,
    fails: bool,
    calls: RefCell<Vec<String>>,
}

impl DirRunner for Builder {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        write(dir, &self.makes);
        Ok(CommandOutput {
            success: !self.fails,
            stdout: String::new(),
            stderr: "Zeile 3: kaputt".into(),
        })
    }
}

fn ready(dir: &Path) -> Site {
    prepare(dir, "HEAD", &Builder::default()).unwrap().unwrap()
}

/// Was DEVwerft für den Startbildschirm und ohne Internet ergänzt (ADR-0109, ADR-0119).
const APP: [&str; 4] = [
    "app-icon-192.png",
    "app-icon-512.png",
    "app-manifest.json",
    "app-offline.js",
];

/// Die Dateien des Produkts, ohne die ergänzten.
fn paths(site: &Site) -> Vec<&str> {
    let all: Vec<&str> = site.files.iter().map(|f| f.path.as_str()).collect();
    assert!(site.app && APP.iter().all(|name| all.contains(name)));
    all.into_iter().filter(|p| !APP.contains(p)).collect()
}

const PAGE: &str = "<title>Rezepte</title><script src=\"app.js\"></script>";

#[test]
fn nur_gesichertes_und_nur_was_zur_seite_gehoert() {
    let dir = project(&[
        ("index.html", PAGE),
        ("app.js", "1"),
        ("design/tokens.css", ":root{}"),
        ("notizen.md", "gehört zur Seite"),
        ("README.md", "x"),
        ("AGENTS.md", "x"),
        ("package.json", "{}"),
        ("tests/app.test.js", "x"),
        (".devwerft/roadmap.json", "{}"),
        (".well-known/security.txt", "x"),
        ("daten.sqlite", "x"),
    ]);
    write(
        dir.path(),
        &[
            ("app.js", "ungesichert"),
            ("privat.txt", "x"),
            (".env", "KEY=1"),
        ],
    );
    let site = ready(dir.path());
    assert_eq!(
        paths(&site),
        [
            ".well-known/security.txt",
            "app.js",
            "design/tokens.css",
            "index.html",
            "notizen.md"
        ]
    );
    assert_eq!(site.read("app.js").unwrap(), b"1");
    let app = site.files.iter().find(|f| f.path == "app.js").unwrap();
    assert_eq!(app.sha1, "356a192b7913b04c54574d18c28d46e6395428ab");
    assert_eq!(site.commit.len(), 40);
    // Das Projekt selbst bleibt unberührt.
    assert_eq!(
        fs::read_to_string(dir.path().join("app.js")).unwrap(),
        "ungesichert"
    );
}

#[cfg(unix)]
#[test]
fn verlinkungen_fuehren_nicht_aus_dem_projekt() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join("geheim");
    fs::write(&secret, "x").unwrap();
    let root = project(&[("index.html", PAGE)]);
    std::os::unix::fs::symlink(&secret, root.path().join("offen.txt")).unwrap();
    std::os::unix::fs::symlink(dir.path(), root.path().join("ordner")).unwrap();
    git(root.path(), &["add", "-A"]);
    git(root.path(), &["commit", "-q", "-m", "link"]);
    assert_eq!(paths(&ready(root.path())), ["index.html"]);
}

#[test]
fn baut_in_einer_frischen_kopie() {
    let dir = project(&[
        (
            "package.json",
            r#"{"scripts":{"build":"vite build"},"devDependencies":{"vite":"8"}}"#,
        ),
        ("package-lock.json", "{}"),
        ("index.html", "<script src=\"/src/main.ts\"></script>"),
    ]);
    let builder = Builder {
        makes: vec![("dist/index.html", PAGE), ("dist/app.js", "1")],
        ..Builder::default()
    };
    let site = prepare(dir.path(), "HEAD", &builder).unwrap().unwrap();
    assert_eq!(paths(&site), ["app.js", "index.html"]);
    assert_eq!(*builder.calls.borrow(), ["npm ci", "npm run build"]);
    assert!(!dir.path().join("dist").exists());

    // Ohne Ergebnis geht nicht versehentlich der Quelltext online.
    let empty = prepare(dir.path(), "HEAD", &Builder::default()).unwrap();
    assert_eq!(empty.unwrap_err(), Obstacle::NoPage);

    let broken = Builder {
        fails: true,
        ..Builder::default()
    };
    let Err(Obstacle::Build { output }) = prepare(dir.path(), "HEAD", &broken).unwrap() else {
        panic!("hätte scheitern müssen");
    };
    assert!(output.contains("Zeile 3"));
}

#[test]
fn lizenztexte_liegen_bei_und_nichts_wird_blockiert() {
    let lock = r#"{"lockfileVersion": 3, "packages": {
        "node_modules/frei": {"version": "1.2.3", "license": "MIT"},
        "node_modules/streng": {"version": "1.0.0", "license": "AGPL-3.0-only"}}}"#;
    let files = [
        (
            "package.json",
            r#"{"scripts":{"build":"vite build"},"devDependencies":{"frei":"1"}}"#,
        ),
        ("package-lock.json", lock),
    ];
    let dir = project(&files);
    let mut makes = vec![
        ("dist/index.html", PAGE),
        (
            "node_modules/frei/package.json",
            r#"{"name": "frei", "version": "1.2.3", "license": "MIT"}"#,
        ),
        ("node_modules/frei/LICENSE", "Copyright (c) Erika Muster"),
    ];
    let build = |makes| {
        let builder = Builder {
            makes,
            ..Builder::default()
        };
        prepare(dir.path(), "HEAD", &builder).unwrap().unwrap()
    };
    let site = build(makes.clone());
    assert_eq!(paths(&site), ["index.html", "third-party-licenses.txt"]);
    let text = site.read_text("third-party-licenses.txt").unwrap();
    assert!(text.contains("frei (MIT)") && text.contains("Erika Muster"));
    assert!(!text.contains("1.2.3"));
    assert_eq!(site.licenses.fine, 1);
    assert_eq!(site.licenses.duties[0].name, "streng");

    // Was das Produkt selbst mitbringt, gilt.
    makes.push(("dist/third-party-licenses.txt", "eigene"));
    let own = build(makes);
    assert_eq!(
        own.read_text("third-party-licenses.txt").as_deref(),
        Some("eigene")
    );

    // Ohne Bauschritt liegt kein Paket auf der Seite.
    let plain = project(&[("index.html", PAGE), ("package-lock.json", lock)]);
    let site = ready(plain.path());
    assert_eq!(paths(&site), ["index.html"]);
    assert!(site.licenses.duties.is_empty());
}

#[test]
fn erkennt_wenn_ein_server_noetig_ist() {
    let none = project(&[("package.json", r#"{"dependencies":{"express":"5"}}"#)]);
    let blocked = prepare(none.path(), "HEAD", &Builder::default()).unwrap();
    assert_eq!(blocked.unwrap_err(), Obstacle::NeedsServer);
    let flask = project(&[("requirements.txt", "Flask==3.1\n")]);
    let blocked = prepare(flask.path(), "HEAD", &Builder::default()).unwrap();
    assert_eq!(blocked.unwrap_err(), Obstacle::NeedsServer);
    let tool = project(&[("main.py", "print(1)")]);
    let blocked = prepare(tool.path(), "HEAD", &Builder::default()).unwrap();
    assert_eq!(blocked.unwrap_err(), Obstacle::NoPage);

    for (script, expected) in [
        ("fetch('/api/rezepte')", true),
        ("fetch(`/api/${id}`)", true),
        ("fetch('/daten.json')", false),
        ("fetch('https://example.org/api')", false),
        ("fetch('//example.org/api')", false),
    ] {
        let dir = project(&[("index.html", PAGE), ("app.js", script)]);
        assert_eq!(ready(dir.path()).needs_server, expected, "{script}");
    }
}

#[test]
fn zugangsdaten_verhindern_die_veroeffentlichung() {
    let key = format!("const k = \"AKIA{}\";", "ABCDEFGHIJKLMNOP");
    let dir = project(&[("index.html", PAGE), ("app.js", &key)]);
    let blocked = prepare(dir.path(), "HEAD", &Builder::default()).unwrap();
    assert_eq!(
        blocked.unwrap_err(),
        Obstacle::Secrets {
            files: vec!["app.js".into()]
        }
    );
    // Auch im Quelltext eines gebauten Produkts, wo die Seite selbst nichts verrät.
    let dir = project(&[
        ("package.json", r#"{"scripts":{"build":"x"}}"#),
        ("src/k.ts", &key),
    ]);
    let builder = Builder {
        makes: vec![("dist/index.html", PAGE)],
        ..Builder::default()
    };
    let blocked = prepare(dir.path(), "HEAD", &builder).unwrap();
    assert!(matches!(blocked.unwrap_err(), Obstacle::Secrets { files } if files == ["src/k.ts"]));
}

#[test]
fn der_generalschluessel_einer_datenbank_geht_nie_online() {
    // {"role":"service_role"} und {"role":"anon"}
    for (payload, blocked) in [
        ("eyJyb2xlIjoic2VydmljZV9yb2xlIn0", true),
        ("eyJyb2xlIjoiYW5vbiJ9", false),
    ] {
        let script = format!("start('eyJhbGciOiJIUzI1NiJ9.{payload}.c2lnbmF0dXI')");
        let dir = project(&[("index.html", PAGE), ("app.js", &script)]);
        let result = prepare(dir.path(), "HEAD", &Builder::default()).unwrap();
        assert_eq!(matches!(result, Err(Obstacle::Secrets { .. })), blocked);
    }
}

#[test]
fn offene_tabellen_stehen_am_vorbereiteten_stand() {
    let sql = "create table notes (id int);";
    let dir = project(&[
        ("index.html", PAGE),
        ("app.js", "db.from('notes')"),
        ("supabase/migrations/1.sql", sql),
        ("schema.sql", sql),
    ]);
    let site = ready(dir.path());
    assert_eq!(paths(&site), ["app.js", "index.html"]);
    assert_eq!(site.survey.report.exposures[0].name, "notes");
    let plain = project(&[("index.html", PAGE)]);
    assert!(ready(plain.path()).survey.report.clear());
}

#[test]
fn hinweis_auf_impressum_und_datenschutz() {
    let dir = project(&[("index.html", PAGE)]);
    assert!(ready(dir.path()).no_legal);
    let dir = project(&[("index.html", PAGE), ("impressum.html", "Datenschutz")]);
    assert!(!ready(dir.path()).no_legal);
}

#[test]
fn ohne_gesicherten_stand_und_mit_unsinn() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    assert!(prepare(dir.path(), "HEAD", &Builder::default()).is_err());
    let dir = project(&[("index.html", PAGE)]);
    assert!(prepare(dir.path(), "--help", &Builder::default()).is_err());
    let dir = project(&[("index.html", PAGE), ("a#b.png", "x")]);
    assert!(prepare(dir.path(), "HEAD", &Builder::default()).is_err());
}

#[test]
fn ordner_mit_fertigen_dateien() {
    let dir = project(&[("index.html", PAGE), ("css/a.css", "x")]);
    let site = ready(dir.path());
    let into = tempfile::tempdir().unwrap();
    let first = export(&site, into.path(), "rezepte").unwrap();
    assert!(first.join("css/a.css").is_file());
    let second = export(&site, into.path(), "rezepte").unwrap();
    assert!(second.ends_with("rezepte-2"));
}

#[test]
fn nennt_verweise_ins_leere_und_ergaenzt_die_vorschau() {
    let dir = project(&[
        (
            "index.html",
            "<!doctype html><title>Rezepte</title><meta name=\"description\" content=\"Kochen &amp; backen\">\
             <h1>Rezepte</h1><a href=\"impressum.html\">Impressum</a><a href=\"README.md\">Hilfe</a>\
             <script>document.body.append(Object.assign(new Image(), {src: 'bilder/weg.png'}))</script>",
        ),
        (
            "impressum.html",
            "<title>Impressum</title><a href=\"./\">Zurück</a>",
        ),
        ("README.md", "x"),
    ]);
    let site = ready(dir.path());
    let dead = |site: &Site| -> Vec<String> {
        let links = site.gaps.links.iter();
        links.map(|l| format!("{}: {}", l.page, l.target)).collect()
    };
    // Die README gehört zum Projekt und geht nicht mit online.
    assert_eq!(dead(&site), ["index.html: README.md"]);
    assert!(site.gaps.no_language && site.gaps.no_not_found);
    assert_eq!(site.preview.title, "Rezepte");
    assert_eq!(site.preview.description.as_deref(), Some("Kochen & backen"));
    assert_eq!(site.preview.picture, Picture::Icon);
    let html = site.read_text("index.html").unwrap();
    assert_eq!(html.matches("name=\"description\"").count(), 1);
    assert!(html.contains("\"og:description\" content=\"Kochen &amp; backen\""));
    // Das Projekt selbst bleibt, wie es ist.
    let source = fs::read_to_string(dir.path().join("index.html")).unwrap();
    assert!(!source.contains("og:"));

    if find_browser(None).is_empty() {
        eprintln!("Kein Browser auf diesem Rechner, der Rest entfällt.");
        return;
    }
    let camera = Camera {
        browser: None,
        language: "de",
        cancel: &AtomicBool::new(false),
    };
    let site = prepare_pictured(dir.path(), "HEAD", &Builder::default(), &camera)
        .unwrap()
        .unwrap();
    assert_eq!(site.preview.picture, Picture::Page);
    let (kind, picture) = site.picture().unwrap();
    assert!(kind == "image/jpeg" && picture.len() > 1000);
    assert!(site.files.iter().any(|f| f.path == "app-share.jpg"));
    // Was erst ein Skript einfügt, wird mitgeprüft.
    assert_eq!(
        dead(&site),
        ["index.html: README.md", "index.html: bilder/weg.png"]
    );
    let live = site.finished(Some("https://x.de/kochen/"), false).unwrap();
    let html = live.read_text("index.html").unwrap();
    assert!(html.contains("content=\"https://x.de/kochen/app-share.jpg\""));
    assert!(html.contains("summary_large_image"));
}

/// Netlify im Kleinen: kennt vergebene Namen und schon vorhandene Dateien.
#[derive(Default)]
struct FakeNetlify {
    log: RefCell<Vec<String>>,
    taken: Vec<&'static str>,
    stored: RefCell<BTreeMap<String, Vec<u8>>>,
    manifest: RefCell<serde_json::Value>,
    hiccups: RefCell<usize>,
    fail_deploy: bool,
    status: Option<u16>,
}

impl HttpClient for FakeNetlify {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        assert!(
            request
                .headers
                .contains(&("Authorization".into(), "Bearer geheim".into()))
        );
        let path = request
            .url
            .strip_prefix("https://api.netlify.com/api/v1")
            .unwrap();
        self.log
            .borrow_mut()
            .push(format!("{:?} {path}", request.method));
        let answer =
            |status, body: serde_json::Value| Ok(HttpResponse::new(status, body.to_string()));
        if let Some(status) = self.status {
            return answer(status, serde_json::json!({"message": "nein"}));
        }
        let body: serde_json::Value =
            serde_json::from_str(request.body.as_deref().unwrap_or("null")).unwrap();
        match (request.method, path) {
            (Method::Get, "/user") => answer(200, serde_json::json!({"email": "a@b.de"})),
            (Method::Post, "/sites") => {
                let name = body["name"].as_str().unwrap();
                if self.taken.contains(&name) {
                    return answer(422, serde_json::json!({"errors": {"subdomain": ["taken"]}}));
                }
                answer(
                    201,
                    serde_json::json!({"id": "s1", "name": name,
                        "ssl_url": format!("https://{name}.netlify.app")}),
                )
            }
            (Method::Post, "/sites/s1/deploys") => {
                let required: Vec<String> = body["files"]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|v| v.as_str().unwrap().to_string())
                    .filter(|sha| !self.stored.borrow().contains_key(sha))
                    .collect();
                *self.manifest.borrow_mut() = body["files"].clone();
                answer(
                    200,
                    serde_json::json!({"id": "d1", "state": "uploading", "required": required}),
                )
            }
            (Method::Get, "/deploys/d1") if self.fail_deploy => answer(
                200,
                serde_json::json!({"id": "d1", "state": "error", "error_message": "zu groß"}),
            ),
            (Method::Get, "/deploys/d1") => {
                answer(200, serde_json::json!({"id": "d1", "state": "ready"}))
            }
            (Method::Put, _) => Ok(HttpResponse::new(204, String::new())),
            other => panic!("unerwartet: {other:?}"),
        }
    }

    fn upload(&self, request: HttpRequest, content: &[u8]) -> Result<HttpResponse, ForgeError> {
        if *self.hiccups.borrow() > 0 {
            *self.hiccups.borrow_mut() -= 1;
            return Err(ForgeError::Network("weg".into()));
        }
        let path = request.url.split("/files").nth(1).unwrap().to_string();
        self.log.borrow_mut().push(format!("hoch {path}"));
        let sha = self.manifest.borrow()[&path].as_str().unwrap().to_string();
        self.stored.borrow_mut().insert(sha, content.to_vec());
        Ok(HttpResponse::new(200, "{}"))
    }
}

fn netlify(name: &str) -> Publication {
    Publication::new(
        Path::new("/p"),
        Target::Netlify {
            name: name.into(),
            site_id: None,
        },
    )
}

fn send(http: &FakeNetlify, site: &Site, to: &mut Publication) -> Result<usize, PublishError> {
    let mut saves = 0;
    Netlify::new(http, "geheim")
        .with_pause(Duration::ZERO)
        .upload(site, to, false, &mut |_, _| {}, &mut |_| {
            saves += 1;
            Ok(())
        })?;
    Ok(saves)
}

#[test]
fn netlify_legt_an_und_uebertraegt_nur_neues() {
    let dir = project(&[("index.html", PAGE), ("app.js", "1")]);
    let http = FakeNetlify {
        taken: vec!["rezepte"],
        hiccups: RefCell::new(2),
        ..FakeNetlify::default()
    };
    let mut to = netlify("rezepte");
    assert_eq!(send(&http, &ready(dir.path()), &mut to).unwrap(), 1);
    let url = to.url.clone().unwrap();
    assert!(url.starts_with("https://rezepte-") && url.ends_with(".netlify.app"));
    assert_eq!(http.stored.borrow().len(), 2 + APP.len());
    to.released(5, "a");

    write(dir.path(), &[("app.js", "2")]);
    git(dir.path(), &["commit", "-qam", "neu"]);
    http.log.borrow_mut().clear();
    send(&http, &ready(dir.path()), &mut to).unwrap();
    assert_eq!(
        *http.log.borrow(),
        [
            "Post /sites/s1/deploys",
            "hoch /app-offline.js",
            "hoch /app.js",
            "Get /deploys/d1"
        ]
    );
    assert_eq!(to.url.unwrap(), url);
}

#[test]
fn netlify_offline_und_wieder_online() {
    let dir = project(&[("index.html", PAGE)]);
    let site = ready(dir.path());
    let http = FakeNetlify::default();
    let mut to = netlify("rezepte");
    send(&http, &site, &mut to).unwrap();
    to.released(5, &site.commit);
    Netlify::new(&http, "geheim").take_offline(&mut to).unwrap();
    assert!(!to.online);
    let last = http.log.borrow().last().cloned().unwrap();
    assert!(last.starts_with("Put /sites/s1/disable?reason="));
    http.log.borrow_mut().clear();
    send(&http, &site, &mut to).unwrap();
    assert_eq!(http.log.borrow()[0], "Put /sites/s1/enable");
}

#[test]
fn netlify_meldet_probleme_verstaendlich() {
    let dir = project(&[("index.html", PAGE)]);
    let site = ready(dir.path());
    let http = FakeNetlify {
        fail_deploy: true,
        ..FakeNetlify::default()
    };
    let err = send(&http, &site, &mut netlify("a")).unwrap_err();
    assert!(err.to_string().contains("zu groß"));
    let refused = |status| FakeNetlify {
        status: Some(status),
        ..FakeNetlify::default()
    };
    assert!(matches!(
        Netlify::new(&refused(401), "geheim").account(),
        Err(PublishError::NetlifyAccess)
    ));
    let mut known = netlify("a");
    known.target = Target::Netlify {
        name: "a".into(),
        site_id: Some("s1".into()),
    };
    assert!(matches!(
        send(&refused(404), &site, &mut known),
        Err(PublishError::NetlifyGone)
    ));
    assert_eq!(
        Netlify::new(&FakeNetlify::default(), "geheim")
            .account()
            .unwrap(),
        "a@b.de"
    );
}

#[test]
fn stand_uebersteht_neustart() {
    let dir = tempfile::tempdir().unwrap();
    let store = PublishStore::new(&dir.path().join("p.json"));
    let mut entry = netlify("a");
    for n in 0..12 {
        entry.released(n, &format!("c{n}"));
    }
    entry.released(20, "c5");
    assert_eq!(entry.releases.len(), 10);
    assert_eq!(entry.releases[0].commit, "c5");
    store.put(&entry).unwrap();
    assert_eq!(store.get(Path::new("/p")).unwrap(), Some(entry));
    store.remove(Path::new("/p")).unwrap();
    assert_eq!(store.get(Path::new("/p")).unwrap(), None);
    fs::write(dir.path().join("p.json"), "{kaputt").unwrap();
    store.put(&netlify("a")).unwrap();
    let kept = devwerft_core::damaged::list(&[dir.path().into()]);
    assert_eq!(fs::read_to_string(&kept[0].copy).unwrap(), "{kaputt");
}

#[test]
fn neuer_ist_nur_was_am_produkt_anders_ist() {
    let dir = project(&[("index.html", PAGE)]);
    let released = ready(dir.path()).commit;
    write(dir.path(), &[(".devwerft/roadmap.json", "{}")]);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "plan"]);
    assert!(!changed_since(dir.path(), &released, "HEAD"));
    write(dir.path(), &[("index.html", "neu")]);
    git(dir.path(), &["commit", "-qam", "neu"]);
    assert!(changed_since(dir.path(), &released, "HEAD"));
    assert!(!changed_since(dir.path(), "unbekannt", "HEAD"));
}
