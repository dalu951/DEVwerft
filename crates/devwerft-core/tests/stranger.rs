//! Fremdenblick (ADR-0053): ein absichtlich offenes und ein geschütztes Produkt,
//! ohne Netz und ohne echte Dienste.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use devwerft_core::stranger::{
    Answer, Ask, Audience, Doubt, Exposure, Guest, Place, Report, Survey, Visitor, WebVisitor,
    survey,
};
use serde_json::{Value, json};

const LOCAL: &str = "http://127.0.0.1:54321";

fn key(role: &str) -> String {
    let part = |v: Value| URL_SAFE_NO_PAD.encode(v.to_string());
    format!(
        "{}.{}.c2lnbmF0dXI",
        part(json!({"alg": "HS256"})),
        part(json!({"role": role, "iss": "supabase"}))
    )
}

fn page(url: &str) -> String {
    format!(
        "const db = createClient(\"{url}\", \"{}\"); db.from('notes').select(); Array.from('abc'); \
         db.storage.from('bilder')",
        key("anon")
    )
}

/// Legt die Dateien an und liest sie; `site` ist die fertige Seite.
fn look_at(files: &[(&str, &str)], site: &[(&str, &str)], server: bool) -> Survey {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let names: Vec<&str> = files.iter().map(|(p, _)| *p).collect();
    let site: Vec<(&str, String)> = site.iter().map(|(p, t)| (*p, t.to_string())).collect();
    survey(dir.path(), &names, &site, server)
}

const MIGRATION: &str = "supabase/migrations/1_notes.sql";
const TABLE: &str = "create table notes (id int, user_id uuid, text text);";
const OWN: &str = "alter table notes enable row level security;
    create policy own on notes using ((select auth.uid()) = user_id);";

fn names(report: &Report) -> Vec<(&str, Audience, bool, bool)> {
    report
        .exposures
        .iter()
        .map(|e| (e.name.as_str(), e.audience, e.change, e.seen))
        .collect()
}

#[test]
fn offenes_produkt_faellt_auf_geschuetztes_geht_durch() {
    let app = page("https://abc.supabase.co");
    let open = look_at(&[(MIGRATION, TABLE)], &[("app.js", &app)], false).report;
    assert_eq!(names(&open), [("notes", Audience::Everyone, true, false)]);
    assert!(!open.clear() && open.shared);
    assert_eq!(open.remote.as_deref(), Some("abc.supabase.co"));

    let sql = format!("{TABLE}{OWN}");
    let safe = look_at(&[(MIGRATION, &sql)], &[("app.js", &app)], false).report;
    assert!(safe.clear() && safe.shared, "{safe:?}");
    assert_eq!(safe.checked, 1);

    // Spätere Dateien gelten zuletzt, ganz gleich, in welcher Reihenfolge sie kommen.
    let later = look_at(
        &[("supabase/migrations/2_rls.sql", OWN), (MIGRATION, TABLE)],
        &[("app.js", &app)],
        false,
    );
    assert!(later.report.clear());
}

#[test]
fn ohne_gemeinsame_daten_gibt_es_nichts_zu_fragen() {
    let report = look_at(
        &[("server.sql", TABLE), ("a.test.js", "x.from('geheim')")],
        &[("app.js", "localStorage.setItem('a', Array.from('b'))")],
        false,
    )
    .report;
    assert_eq!(report, Report::default());
    assert!(report.clear());
}

#[test]
fn unbekanntes_gilt_nicht_als_sicher() {
    let app = page("https://abc.supabase.co");
    let doubts =
        |files: &[(&str, &str)], app: &str| look_at(files, &[("app.js", app)], false).report.doubts;
    let notes = Doubt::Table {
        name: "notes".into(),
    };
    assert_eq!(doubts(&[], &app), [notes]);
    let bare = format!("createClient('https://abc.supabase.co','{}')", key("anon"));
    assert_eq!(doubts(&[], &bare), [Doubt::Rules]);
    let service = |name: &str| Doubt::Service { name: name.into() };
    let package = r#"{"dependencies":{"pocketbase":"1"}}"#;
    assert_eq!(
        doubts(&[("package.json", package)], ""),
        [service("PocketBase")]
    );
    let cdn = "import x from 'https://www.gstatic.com/firebasejs/12.0/firebase-app.js'";
    assert_eq!(doubts(&[], cdn), [service("Firebase")]);
}

#[test]
fn datendateien_mit_mehreren_menschen() {
    let list = r#"[{"m":"a@firma.de"},{"m":"b@firma.de"},{"m":"c@post.de"}]"#;
    let report = |path: &str, text: &str| look_at(&[], &[(path, text)], false).report;
    let found = report("daten/kunden.json", list);
    assert_eq!(
        names(&found),
        [("daten/kunden.json", Audience::Everyone, false, true)]
    );
    assert!(report("kontakt.html", list).clear());
    assert!(report("a.json", r#"["a@firma.de"]"#).clear());
    assert!(report("a.json", &list.replace("firma.de", "example.org")).clear());
}

/// Eine Datenbank im Kleinen: je Tabelle, was ein Fremder und was ein
/// angemeldeter Nutzer sieht. `None` heißt abgewiesen.
#[derive(Default)]
struct Database {
    tables: BTreeMap<&'static str, (Option<Value>, Option<Value>)>,
    signup: bool,
    log: RefCell<Vec<String>>,
}

impl Visitor for Database {
    fn ask(&self, ask: &Ask) -> Option<Answer> {
        self.log.borrow_mut().push(ask.url.clone());
        let answer = |status, body: Value| {
            Some(Answer {
                status,
                body: body.to_string(),
                ..Answer::default()
            })
        };
        assert!(ask.headers.iter().any(|(k, _)| *k == "apikey"));
        let path = ask.url.split_once("/rest/v1/").map(|(_, p)| p);
        let Some(path) = path else {
            let signup = ask.url.ends_with("/auth/v1/signup");
            assert!(ask.post.is_some());
            return if signup && self.signup {
                answer(
                    200,
                    json!({"access_token": "ich", "user": {"id": "mein-konto"}}),
                )
            } else {
                answer(400, json!({"error": "nein"}))
            };
        };
        assert!(ask.post.is_none(), "gelesen wird nur mit GET");
        let member = ask
            .headers
            .contains(&("Authorization", "Bearer ich".into()));
        let (stranger, inside) = self.tables.get(path.split('?').next()?)?;
        match if member { inside } else { stranger } {
            Some(rows) => answer(200, rows.clone()),
            None => answer(401, json!({"code": "42501"})),
        }
    }
}

fn database(stranger: Option<Value>, inside: Option<Value>) -> Database {
    Database {
        tables: [("notes", (stranger, inside))].into(),
        signup: true,
        ..Database::default()
    }
}

fn visit(files: &[(&str, &str)], url: &str, db: &Database, remote: bool) -> Report {
    let app = page(url);
    look_at(files, &[("app.js", &app)], false).visit(db, &Guest::default(), None, remote)
}

#[test]
fn der_unbekannte_sieht_wirklich_eintraege() {
    let sql = format!("{TABLE}{OWN}");
    let rows = json!([{"id": 1, "text": "geheimer Inhalt"}]);
    let db = database(Some(rows), None);
    // Die Regeln im Projekt sind gut, die Datenbank hält sich nicht daran.
    let report = visit(&[(MIGRATION, &sql)], LOCAL, &db, false);
    assert_eq!(
        report.exposures,
        [Exposure {
            place: Place::Table,
            name: "notes".into(),
            audience: Audience::Everyone,
            change: false,
            seen: true,
            fields: vec!["id".into(), "text".into()],
        }]
    );
    assert!(report.visited);
    let kept = serde_json::to_string(&report).unwrap();
    assert!(!kept.contains("geheimer Inhalt"));
}

#[test]
fn der_zweite_nutzer_sieht_nur_fremdes_als_fund() {
    let sql = format!("{TABLE}{OWN}");
    let files = [(MIGRATION, sql.as_str())];
    let empty = || Some(json!([]));
    let mine = json!([{"id": "mein-konto", "text": "a"}]);
    let report = visit(&files, LOCAL, &database(empty(), Some(mine)), false);
    assert!(report.clear() && report.visited, "{report:?}");

    let foreign = json!([{"id": "mein-konto"}, {"id": 2, "user_id": "anderer"}]);
    let report = visit(&files, LOCAL, &database(empty(), Some(foreign)), false);
    assert_eq!(names(&report), [("notes", Audience::Members, false, true)]);

    let mut closed = database(empty(), empty());
    closed.signup = false;
    let report = visit(&files, LOCAL, &closed, false);
    assert!(report.clear() && report.no_second_user);
}

#[test]
fn abgewiesen_ist_geschuetzt_leer_ist_es_nicht() {
    // Ohne Regel, aber die Datenbank weist jeden ab.
    let report = visit(&[(MIGRATION, TABLE)], LOCAL, &database(None, None), false);
    assert!(report.clear(), "{report:?}");
    // Ohne Regel und leer: Das kann offen sein.
    let empty = || database(Some(json!([])), Some(json!([])));
    let report = visit(&[(MIGRATION, TABLE)], LOCAL, &empty(), false);
    assert_eq!(names(&report), [("notes", Audience::Everyone, true, false)]);
    let report = visit(&[], LOCAL, &empty(), false);
    assert_eq!(
        report.doubts,
        [Doubt::Table {
            name: "notes".into()
        }]
    );
    let report = visit(&[], LOCAL, &database(None, None), false);
    assert!(report.clear());
}

#[test]
fn im_netz_nur_auf_wunsch_und_ohne_konto() {
    let url = "https://abc.supabase.co";
    let db = database(Some(json!([])), Some(json!([{"id": 1}])));
    let report = visit(&[], url, &db, false);
    assert!(db.log.borrow().is_empty() && !report.visited && report.remote.is_some());
    let report = visit(&[], url, &db, true);
    assert_eq!(
        *db.log.borrow(),
        [format!("{url}/rest/v1/notes?select=*&limit=20")]
    );
    assert!(report.visited && report.remote.is_none());
    assert!(report.no_second_user && !report.clear());
}

const SERVER: &str = "app.get('/api/notes', list); app.get('/api/notes/:id', one);
    app.get('/api/logout', out); app.get('/app.css', css); app.get('/api/health', ok);
    app.post('/api/register', join); app.post('/api/login', enter);";

/// Ein kleiner eigener Server auf diesem Rechner.
fn serve(answer: impl Fn(&str, bool) -> String + Send + 'static) -> String {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in socket.incoming().flatten() {
            let mut text = String::new();
            let mut buffer = [0; 4096];
            while !text.contains("\r\n\r\n") {
                let n = stream.read(&mut buffer).unwrap_or(0);
                if n == 0 {
                    break;
                }
                text.push_str(&String::from_utf8_lossy(&buffer[..n]));
            }
            // Auch den Inhalt lesen: Bleibt etwas ungelesen, bricht Windows die
            // Verbindung ab, bevor die Antwort ankommt.
            while let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, n)| n.trim().parse().ok())
                    .unwrap_or(0);
                if body.len() >= length {
                    break;
                }
                let n = stream.read(&mut buffer).unwrap_or(0);
                if n == 0 {
                    break;
                }
                text.push_str(&String::from_utf8_lossy(&buffer[..n]));
            }
            let line = text.lines().next().unwrap_or_default();
            let request = line.rsplit_once(' ').map_or("", |(r, _)| r);
            let inside = text.to_lowercase().contains("cookie: sid=1");
            let _ = stream.write_all(answer(request, inside).as_bytes());
        }
    });
    base
}

fn reply(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{body}",
        body.len()
    )
}

fn ask_server(base: &str) -> Report {
    look_at(
        &[("server.js", SERVER)],
        &[("app.js", "fetch('/api/notes')")],
        true,
    )
    .visit(&WebVisitor::default(), &Guest::default(), Some(base), false)
}

#[test]
fn eigener_server_ohne_und_mit_anmeldung() {
    let notes = r#"{"notes":[{"id":1,"user_id":7,"text":"x"}]}"#;
    let open = serve(move |request, _| match request {
        "GET /api/notes" => reply("307 Weiter", "Location: /api/notes/\r\n", ""),
        "GET /api/notes/" => reply("200 OK", "", notes),
        "GET /api/health" => reply("200 OK", "", r#"{"ok":true}"#),
        other => panic!("nie abfragen: {other}"),
    });
    let report = ask_server(&open);
    assert_eq!(
        names(&report),
        [("/api/notes", Audience::Everyone, false, true)]
    );
    assert!(report.doubts.is_empty(), "{report:?}");

    let server = |inside_sees: &'static str| {
        serve(move |request, inside| match (request, inside) {
            ("GET /api/notes", true) => reply("200 OK", "", inside_sees),
            ("GET /api/notes", false) => reply("302 Weiter", "Location: /login\r\n", ""),
            ("GET /api/health", _) => reply("200 OK", "", r#"{"ok":true}"#),
            ("POST /api/register", _) => {
                reply("201 Neu", "Set-Cookie: sid=1; HttpOnly\r\n", r#"{"id":8}"#)
            }
            _ => reply("401 Nein", "", ""),
        })
    };
    let report = ask_server(&server(notes));
    assert_eq!(
        names(&report),
        [("/api/notes", Audience::Members, false, true)]
    );
    let report = ask_server(&server(r#"[{"id":1,"user_id":8}]"#));
    assert!(report.clear() && !report.no_second_user, "{report:?}");
}

#[test]
fn ein_server_der_nichts_sagt_bleibt_ungeklaert() {
    // Der Vorschau-Server liefert für alles die Startseite.
    let html = serve(|_, _| reply("200 OK", "", "<!doctype html>"));
    for base in [html.as_str(), "http://127.0.0.1:1", "https://fremd.example"] {
        let report = ask_server(base);
        assert_eq!(report.doubts, [Doubt::Server], "{base}");
        assert!(!report.visited);
    }
}

#[test]
fn der_eigene_server_ersetzt_nicht_den_blick_in_die_datenbank() {
    let open = serve(|_, _| reply("200 OK", "", "[]"));
    let app = format!("fetch('/api/notes'); {}", page("https://abc.supabase.co"));
    let report = look_at(&[("server.js", SERVER)], &[("app.js", &app)], true).visit(
        &WebVisitor::default(),
        &Guest::default(),
        Some(&open),
        false,
    );
    assert!(report.visited);
    assert_eq!(report.remote.as_deref(), Some("abc.supabase.co"));
}

#[cfg(unix)]
#[test]
fn verlinkte_dateien_werden_nicht_gelesen() {
    let outside = tempfile::NamedTempFile::new().unwrap();
    fs::write(outside.path(), TABLE).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("a.sql")).unwrap();
    let site = [("app.js", page("https://abc.supabase.co"))];
    let report = survey(dir.path(), &["a.sql"], &site, false).report;
    assert_eq!(
        report.doubts,
        [Doubt::Table {
            name: "notes".into()
        }]
    );
}

/// Eine Anmeldung rechnet absichtlich lange. Auf einem ausgelasteten Rechner darf
/// daraus nicht „nicht ausprobiert“ werden.
#[test]
fn wartet_auf_ein_langsames_produkt() {
    let base = serve(|_, _| {
        std::thread::sleep(std::time::Duration::from_secs(6));
        reply("200 OK", "", "{}")
    });
    let answer = WebVisitor::default().ask(&Ask {
        url: format!("{base}/api/login"),
        headers: Vec::new(),
        post: Some(json!({})),
    });
    assert_eq!(answer.expect("Antwort nach 6 Sekunden").status, 200);
}
