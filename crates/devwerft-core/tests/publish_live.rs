//! Nach dem Veröffentlichen online nachsehen und notfalls zurück (ADR-0136):
//! Netlify im Kleinen, Störungen im Netz und Besuche ohne Spuren.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use devwerft_core::care::SystemDirRunner;
use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse, Method, UreqClient};
use devwerft_core::publish::{
    Before, Consent, Doubt, Eyes, Flaw, Host, Kept, Netlify, Outcome, Publication, PublishError,
    PublishStore, Sight, Site, Stage, Target, Visitor, Wanted, go_live, prepare,
};
use devwerft_core::trial::{Route, Step, find_browser};

#[path = "common/web.rs"]
mod web;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    dir
}

fn commit(dir: &Path, files: &[(&str, &str)]) -> Site {
    for (path, text) in files {
        fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
        fs::write(dir.join(path), text).unwrap();
    }
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "stand"]);
    prepare(dir, "HEAD", &SystemDirRunner).unwrap().unwrap()
}

/// Netlify mit einem echten Webserver dahinter: Jede Fassung bleibt aufgehoben.
struct FakeNetlify {
    root: PathBuf,
    url: String,
    deploys: RefCell<Vec<BTreeMap<String, Vec<u8>>>>,
    manifest: RefCell<BTreeMap<String, String>>,
    live: Cell<usize>,
    log: RefCell<Vec<String>>,
}

impl FakeNetlify {
    fn show(&self, number: usize) {
        fs::remove_dir_all(&self.root).unwrap();
        for (path, content) in &self.deploys.borrow()[number] {
            let file = self.root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
        self.live.set(number);
    }
}

impl HttpClient for FakeNetlify {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let path = request
            .url
            .strip_prefix("https://api.netlify.com/api/v1")
            .unwrap();
        self.log
            .borrow_mut()
            .push(format!("{:?} {path}", request.method));
        let site = serde_json::json!({"id": "s1", "name": "x", "ssl_url": self.url,
            "published_deploy": {"id": self.live.get().to_string()}});
        let body = match (request.method, path) {
            (Method::Post, "/sites") | (Method::Get, "/sites/s1") => site,
            (Method::Post, "/sites/s1/deploys") => {
                let body: serde_json::Value = serde_json::from_str(&request.body.unwrap()).unwrap();
                let files: BTreeMap<String, String> =
                    serde_json::from_value(body["files"].clone()).unwrap();
                let required: Vec<&String> = files.values().collect();
                self.deploys.borrow_mut().push(BTreeMap::new());
                let id = (self.deploys.borrow().len() - 1).to_string();
                let answer =
                    serde_json::json!({"id": id, "state": "uploading", "required": required});
                *self.manifest.borrow_mut() = files;
                answer
            }
            (Method::Post, path) => {
                let id = path
                    .strip_prefix("/sites/s1/deploys/")
                    .and_then(|p| p.strip_suffix("/restore"))
                    .unwrap();
                self.show(id.parse().unwrap());
                serde_json::json!({"id": id, "state": "ready"})
            }
            (_, path) => {
                let id = path.strip_prefix("/deploys/").unwrap();
                self.show(id.parse().unwrap());
                serde_json::json!({"id": id, "state": "ready"})
            }
        };
        Ok(HttpResponse::new(200, body.to_string()))
    }

    fn upload(&self, request: HttpRequest, content: &[u8]) -> Result<HttpResponse, ForgeError> {
        let path = request.url.split("/files/").nth(1).unwrap().to_string();
        assert!(self.manifest.borrow().contains_key(&format!("/{path}")));
        let mut deploys = self.deploys.borrow_mut();
        deploys.last_mut().unwrap().insert(path, content.to_vec());
        Ok(HttpResponse::new(200, "{}"))
    }
}

#[test]
fn netlify_holt_die_vorige_fassung_zurueck() {
    let shown = tempfile::tempdir().unwrap();
    let root = shown.path().join("seite");
    fs::create_dir(&root).unwrap();
    let online = web::serve(&root);
    let api = FakeNetlify {
        root: root.clone(),
        url: online.url(),
        deploys: RefCell::default(),
        manifest: RefCell::default(),
        live: Cell::new(0),
        log: RefCell::default(),
    };
    let dir = project();
    let target = Target::Netlify {
        name: "x".into(),
        site_id: None,
    };
    let mut to = Publication::new(dir.path(), target);
    let publish = |site: &Site, to: &mut Publication| {
        go_live(
            &Netlify::new(&api, "geheim").with_pause(Duration::ZERO),
            &Visitor {
                http: &UreqClient::default(),
                browser: None,
                language: "de",
                pause: Duration::from_millis(1),
                cancel: &AtomicBool::new(false),
            },
            site,
            to,
            Consent::default(),
            &mut |_| {},
            &mut |_| Ok(()),
        )
        .unwrap()
    };
    let page = |script: &str| {
        format!("<title>Rezepte</title><h1>Hallo</h1><script src={script:?}></script>")
    };
    let good = commit(
        dir.path(),
        &[("index.html", &page("eins.js")), ("eins.js", "1")],
    );
    assert_eq!(publish(&good, &mut to), Outcome::Fine { feature: None });
    let before = fs::read_to_string(root.join("index.html")).unwrap();

    let bad = commit(
        dir.path(),
        &[("index.html", &page("gesperrt.js")), ("gesperrt.js", "2")],
    );
    assert_eq!(publish(&bad, &mut to), Outcome::Setback);
    assert_eq!(fs::read_to_string(root.join("index.html")).unwrap(), before);
    assert_eq!(
        api.log.borrow().last().unwrap(),
        "Post /sites/s1/deploys/0/restore"
    );
    let setback = to.setback.clone().unwrap();
    assert_eq!((setback.commit, setback.kept), (bad.commit, None));
    assert!(to.online && to.releases.len() == 1 && to.releases[0].commit == good.commit);

    // Der Grund übersteht einen Neustart.
    let store = PublishStore::new(&shown.path().join("p.json"));
    store.put(&to).unwrap();
    assert_eq!(store.get(dir.path()).unwrap(), Some(to));
}

/// Antwortet der Reihe nach, was der Test vorgibt.
struct Script(RefCell<VecDeque<Sight>>);

impl Eyes for Script {
    fn page(&self, _: &str) -> Option<String> {
        None
    }
    fn look(&self, _: &str, _: &Wanted<'_>) -> Sight {
        self.0.borrow_mut().pop_front().expect("ein Blick zu viel")
    }
    fn rest(&self, _: u32) -> bool {
        true
    }
}

#[derive(Default)]
struct Shelf {
    restored: Cell<usize>,
    broken: bool,
    empty: bool,
}

impl Host for Shelf {
    fn conflicts(&self, _: &Site, _: &Publication) -> Result<Vec<String>, PublishError> {
        Ok(Vec::new())
    }
    fn upload(
        &self,
        _: &Site,
        _: &mut Publication,
        _: bool,
        _: &mut dyn FnMut(usize, usize),
        _: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        Ok(())
    }
    fn before(&self, _: &Site, _: &Publication) -> Result<Option<Before>, PublishError> {
        Ok((!self.empty).then(|| Before::Deploy("1".into())))
    }
    fn restore(
        &self,
        _: &Before,
        _: &mut Publication,
        _: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        self.restored.set(self.restored.get() + 1);
        if self.broken {
            Err(PublishError::Server("weg".into()))
        } else {
            Ok(())
        }
    }
    fn take_offline(&self, _: &mut Publication) -> Result<(), PublishError> {
        Ok(())
    }
}

#[test]
fn zurueck_geht_es_nur_bei_sicherem_urteil() {
    let works = || Sight::Works {
        feature: None,
        gaps: false,
    };
    let broken = || Sight::Broken(Flaw::Blank);
    let silent = || Sight::Unclear(Doubt::Silent);
    let dir = project();
    let site = commit(dir.path(), &[("index.html", "<title>x</title>")]);
    let run = |host: &Shelf, online: bool, sights: Vec<Sight>| {
        let mut to = Publication::new(
            dir.path(),
            Target::Netlify {
                name: "x".into(),
                site_id: None,
            },
        );
        to.url = Some("https://x.de".into());
        if online {
            to.released(1, "alt");
        }
        let eyes = Script(RefCell::new(sights.into()));
        let outcome = go_live(
            host,
            &eyes,
            &site,
            &mut to,
            Consent::default(),
            &mut |_: Stage| {},
            &mut |_| Ok(()),
        )
        .unwrap();
        assert!(eyes.0.borrow().is_empty(), "alle Blicke verbraucht");
        (outcome, to)
    };
    let shelf = Shelf::default();
    let unclear = |doubt| Outcome::Unclear { doubt };

    // Kurze Störungen, erst beim Nachsehen, dann beim zweiten Blick.
    let blips = vec![works(), broken(), silent(), broken(), works()];
    assert_eq!(run(&shelf, true, blips).0, Outcome::Fine { feature: None });
    let lost = vec![works(), silent(), silent(), silent(), silent()];
    assert_eq!(run(&shelf, true, lost).0, unclear(Doubt::Silent));
    let mixed = vec![works(), broken(), silent(), silent(), broken()];
    assert_eq!(run(&shelf, true, mixed).0, unclear(Doubt::Unsure));
    let gaps = Sight::Works {
        feature: None,
        gaps: true,
    };
    assert_eq!(
        run(&shelf, true, vec![works(), gaps]).0,
        Outcome::Incomplete
    );
    assert_eq!(shelf.restored.get(), 0);

    // Zweimal hintereinander kaputt: zurück, auch wenn die vorige einmal stockte.
    let (outcome, to) = run(&shelf, true, vec![silent(), works(), broken(), broken()]);
    assert_eq!((outcome, shelf.restored.get()), (Outcome::Setback, 1));
    assert_eq!(to.releases[0].commit, "alt");
    assert_eq!(to.setback.unwrap().kept, None);

    // Kein Zurück ohne vorige, mit gestörter voriger oder wenn es nicht geht.
    let kept = |host: &Shelf, online, sights| {
        let (outcome, to) = run(host, online, sights);
        assert_eq!(outcome, Outcome::Setback);
        assert_eq!(to.releases[0].commit, site.commit);
        to.setback.unwrap().kept.unwrap()
    };
    let twice = || vec![broken(), broken()];
    assert_eq!(kept(&shelf, false, twice()), Kept::First);
    let shaky = [twice(), twice()].concat();
    assert_eq!(kept(&shelf, true, shaky), Kept::Shaky);
    let empty = Shelf {
        empty: true,
        ..Shelf::default()
    };
    let after = || [vec![works()], twice()].concat();
    assert_eq!(kept(&empty, true, after()), Kept::NoWayBack);
    let stuck = Shelf {
        broken: true,
        ..Shelf::default()
    };
    assert!(
        matches!(kept(&stuck, true, after()), Kept::Failed { message } if message.contains("weg"))
    );
    assert_eq!(stuck.restored.get(), 3);
}

/// Stellt eine Seite ins kleine Netz und sieht sie wie nach dem Veröffentlichen an.
struct Look {
    site: Site,
    root: tempfile::TempDir,
    online: web::Web,
}

impl Look {
    fn new(files: &[(&str, &str)]) -> Self {
        let site = commit(project().path(), files);
        let root = tempfile::tempdir().unwrap();
        for file in &site.files {
            let to = root.path().join(&file.path);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::write(to, site.read(&file.path).unwrap()).unwrap();
        }
        let online = web::serve(root.path());
        Self { site, root, online }
    }

    fn see(&self, route: Option<&Route>, old: Option<&str>) -> Sight {
        let wanted = Wanted {
            site: Some(&self.site),
            route,
            old,
        };
        visitor(&AtomicBool::new(false)).look(&self.online.url(), &wanted)
    }
}

static HTTP: std::sync::LazyLock<UreqClient> = std::sync::LazyLock::new(UreqClient::default);

fn visitor(cancel: &AtomicBool) -> Visitor<'_, UreqClient> {
    Visitor {
        http: &HTTP,
        browser: None,
        language: "de",
        pause: Duration::from_millis(1),
        cancel,
    }
}

fn click(expect: &str) -> Route {
    Route {
        feature: "Senden".into(),
        steps: vec![
            Step::Click {
                on: "Senden".into(),
            },
            Step::Expect {
                text: expect.into(),
            },
        ],
    }
}

#[test]
fn alte_fremde_und_fehlende_seiten() {
    let page = "<title>Neu</title><h1>Hallo</h1><script src=\"/app.js\"></script>\
                <link href=\"gibt-es-nicht.css\">";
    let look = Look::new(&[("index.html", page), ("app.js", "'ä'")]);
    let gaps = Sight::Works {
        feature: None,
        gaps: true,
    };
    assert_eq!(look.see(None, Some("vorher")), gaps);
    let index = look.root.path().join("index.html");
    let own = fs::read_to_string(&index).unwrap();

    fs::write(&index, "alt").unwrap();
    assert_eq!(look.see(None, Some("alt")), Sight::Unclear(Doubt::Old));
    assert_eq!(look.see(None, None), Sight::Unclear(Doubt::Elsewhere));
    fs::remove_file(&index).unwrap();
    let gone = Sight::Broken(Flaw::Status { status: 404 });
    assert_eq!(look.see(None, None), gone);
    fs::write(&index, own).unwrap();
    fs::remove_file(look.root.path().join("app.js")).unwrap();
    let missing = Flaw::Missing {
        file: "app.js".into(),
    };
    assert_eq!(look.see(None, None), Sight::Broken(missing));

    let nobody = Wanted {
        site: None,
        route: None,
        old: None,
    };
    let stop = AtomicBool::new(true);
    let eyes = visitor(&stop);
    // An Port 1 antwortet niemand.
    assert_eq!(
        eyes.look("http://127.0.0.1:1", &nobody),
        Sight::Unclear(Doubt::Silent)
    );
    assert_eq!(eyes.page("http://127.0.0.1:1"), None);
    assert!(!eyes.rest(0), "der Mensch hält an");
}

#[test]
fn der_besuch_hinterlaesst_nichts() {
    if find_browser(None).is_empty() {
        eprintln!("Kein Browser auf diesem Rechner, Test entfällt.");
        return;
    }
    let page = |script: &str| {
        format!(
            "<!doctype html><title>x</title><h1>Hallo</h1><button id=b>Senden</button>\
             <p id=o></p><script>{script}</script>"
        )
    };
    let works = |feature: Option<&str>| Sight::Works {
        feature: feature.map(str::to_string),
        gaps: false,
    };

    // Was die Seite abschicken will, kommt nie an. Dann zählt nur die Startseite.
    let sends = page(
        "fetch('/start',{method:'POST'}).catch(()=>{});navigator.sendBeacon('/zahl','1');\
         b.onclick=()=>fetch('/neu',{method:'POST',body:'Probe'}).then(()=>o.textContent='Danke')",
    );
    let look = Look::new(&[("index.html", &sends)]);
    assert_eq!(look.see(Some(&click("Danke")), None), works(None));
    assert_eq!(*look.online.writes.lock().unwrap(), Vec::<String>::new());

    // Auch keine dauerhafte Verbindung.
    let socket = page(
        "b.onclick=()=>{const s=new WebSocket('ws://'+location.host);\
         s.onopen=()=>{o.textContent='Danke'}}",
    );
    let look = Look::new(&[("index.html", &socket)]);
    assert_eq!(look.see(Some(&click("Danke")), None), works(None));

    // Zählpixel allein entschuldigen nichts.
    let counts = page("navigator.sendBeacon('/zahl','1');b.onclick=()=>{o.textContent='Nein'}");
    let look = Look::new(&[("index.html", &counts)]);
    assert!(matches!(
        look.see(Some(&click("Danke")), None),
        Sight::Broken(Flaw::Route { step: 2, .. })
    ));
    assert_eq!(look.see(Some(&click("Nein")), None), works(Some("Senden")));

    // Ein leerer Bildschirm fällt auf, ein alter Zwischenspeicher gilt nicht als Fehler.
    let empty = "<!doctype html><title>x</title><script src=\"app.js\"></script>";
    let look = Look::new(&[("index.html", empty), ("app.js", "nichts()")]);
    assert_eq!(look.see(None, None), Sight::Broken(Flaw::Blank));
    fs::write(look.root.path().join("app.js"), "alt()").unwrap();
    assert_eq!(look.see(None, None), Sight::Unclear(Doubt::Old));
}
