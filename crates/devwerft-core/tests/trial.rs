//! Probelauf mit einem echten Browser (ADR-0063), ohne Netz und ohne Agent.
//! Fehlt auf dem Rechner ein Browser, entfallen diese Tests.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use devwerft_core::project::{StarterTemplate, write_starter};
use devwerft_core::trial::{
    DIR, FailureKind, FaultKind, Look, Route, Step, Unseen, Visit, find_browser, visit,
};

const LIST: &str = r#"<!doctype html><meta name=viewport content="width=device-width">
<title>Liste</title><h1>Einkauf</h1>
<label>Was fehlt? <input id=i></label>
<label>Wann <input type=date id=d></label>
<label>Laden <select id=s><option>Markt</option><option>Bäcker</option></select></label>
<button id=b>Hinzufügen</button> <button disabled>Teilen</button>
<ul id=l></ul>
<script>
const l = document.getElementById("l"), all = JSON.parse(localStorage.all ?? "[]");
const show = () => { l.innerHTML = ""; for (const x of all) { const li = document.createElement("li"); li.textContent = x;
  const k = document.createElement("button"); k.textContent = "Löschen"; k.onclick = () => { if (confirm("Wirklich?")) { all.splice(all.indexOf(x), 1); save(); } }; li.append(k); l.append(li); } };
const save = () => { localStorage.all = JSON.stringify(all); show(); };
const add = () => { all.push(`${i.value} am ${d.value} bei ${s.value}`); save(); };
b.onclick = () => setTimeout(add, 300); i.onkeydown = (e) => { if (e.key === "Enter") add(); }; show();
</script>"#;

fn product(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let init = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status();
    assert!(init.unwrap().success());
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn look(project: &Path, routes: &[Route]) -> Visit {
    let look = Look {
        project,
        language: "de",
        routes,
    };
    let visit = visit(&look, None, &AtomicBool::new(false));
    assert_eq!(visit.unseen, None);
    visit
}

fn no_browser() -> bool {
    let missing = find_browser(None).is_empty();
    if missing {
        eprintln!("Kein Browser auf diesem Rechner, Test entfällt.");
    }
    missing
}

fn route(feature: &str, steps: Vec<Step>) -> Route {
    Route {
        feature: feature.into(),
        steps,
    }
}

fn click(on: &str) -> Step {
    Step::Click { on: on.into() }
}
fn enter(on: &str, text: &str) -> Step {
    Step::Type {
        on: on.into(),
        text: text.into(),
    }
}
fn expect(text: &str) -> Step {
    Step::Expect { text: text.into() }
}
fn gone(text: &str) -> Step {
    Step::Gone { text: text.into() }
}

#[test]
fn benutzt_jede_funktion_wie_ein_besucher() {
    if no_browser() {
        return;
    }
    let dir = product(&[("index.html", LIST)]);
    let choose = Step::Choose {
        on: "Laden".into(),
        text: "Bäcker".into(),
    };
    let press = Step::Press {
        key: "Enter".into(),
    };
    let routes = [
        route(
            "Eintragen",
            vec![
                enter("Was fehlt?", "Milch"),
                enter("Wann", "2026-01-31"),
                choose,
                click("hinzufügen"),
                expect("Milch am 2026-01-31 bei Bäcker"),
                Step::Reload,
                expect("Milch am 2026-01-31"),
            ],
        ),
        route(
            "Löschen",
            vec![
                enter("Was fehlt?", "Brot"),
                press,
                expect("Brot am"),
                click("Löschen"),
                gone("Brot am"),
            ],
        ),
        route("Teilen", vec![click("Teilen"), expect("geteilt")]),
        route("Drucken", vec![click("Drucken"), expect("gedruckt")]),
        route("Zählen", vec![click("Hinzufügen"), expect("Einkauf")]),
        route("Summe", vec![click("Hinzufügen"), expect("Summe 1")]),
        route("Überschrift", vec![expect("Einkauf")]),
    ];
    let visit = look(dir.path(), &routes);
    assert_eq!(visit.faults, []);
    let kinds: Vec<_> = visit
        .tried
        .iter()
        .map(|t| t.failure.as_ref().map(|f| (f.step, f.kind)))
        .collect();
    assert_eq!(
        kinds,
        [
            None,
            None,
            Some((1, FailureKind::Disabled)),
            Some((1, FailureKind::NotFound)),
            Some((2, FailureKind::ProvesNothing)),
            Some((2, FailureKind::NotShown)),
            None
        ],
        "{:#?}",
        visit.tried
    );
    assert!(visit.outline.contains("button: hinzufügen"));
    let pictures = dir.path().join(DIR);
    assert_eq!(visit.pictures, ["start-computer.png", "start-handy.png"]);
    let first = &visit.tried[0];
    let read = |name: &Option<String>| fs::read(pictures.join(name.as_ref().unwrap())).unwrap();
    assert_ne!(read(&first.before), read(&first.after));
    // Was verschwinden soll, ist vorher auch zu sehen.
    let removed = &visit.tried[1];
    assert_ne!(read(&removed.before), read(&removed.after));
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&status.stdout).contains(".devwerft"));
}

/// Echter Fall: Alle Tests waren grün, aber der eigene Startserver lieferte das
/// Modul ohne passenden Dateityp aus, und kein Knopf tat etwas.
#[test]
fn findet_tote_knoepfe_hinter_dem_eigenen_startserver() {
    if no_browser() {
        return;
    }
    let server = r#"
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
const port = process.env.PORT;
createServer((q, r) => {
  const page = q.url === "/";
  r.setHeader("content-type", page ? "text/html" : "application/octet-stream");
  try { r.end(readFileSync(page ? "index.html" : "." + q.url)); } catch { r.writeHead(404).end(); }
}).listen(port, "127.0.0.1", () => console.log(`http://localhost:${port}`));
"#;
    let page = r#"<!doctype html><meta name=viewport content="width=device-width">
        <button id=b>Mehr</button><p id=p>Stand 0</p><script type=module src="app.mjs"></script>"#;
    let app = r#"let n = 0; b.onclick = () => { p.textContent = `Stand ${++n}`; };"#;
    let mut files = vec![("index.html", page), ("app.mjs", app)];
    let routes = [route("Zählen", vec![click("Mehr"), expect("Stand 1")])];

    let alone = look(product(&files).path(), &routes);
    assert_eq!((alone.faults, &alone.tried[0].failure), (vec![], &None));

    files.push(("serve.mjs", server));
    files.push(("package.json", r#"{"scripts":{"start":"node serve.mjs"}}"#));
    let served = look(product(&files).path(), &routes);
    assert!(served.tried[0].failure.is_some());
    assert_eq!(served.faults[0].kind, FaultKind::Errors);
    assert!(
        served.faults[0].detail.contains("module script"),
        "{:?}",
        served.faults
    );
}

/// Vorlage mit eigener Datenbank (ADR-0064): Was eingetragen wird, übersteht
/// das Neuladen, und die Daten des Nutzers bleiben unberührt.
#[test]
fn fuehrt_die_vorlage_mit_datenbank_vor() {
    if no_browser() {
        return;
    }
    // Das Design kommt beim Anlegen aus der Wahl des Nutzers dazu.
    let dir = product(&[("design/tokens.css", "")]);
    write_starter(StarterTemplate::WebData, "Zettel", dir.path()).unwrap();
    let steps = vec![
        enter("Titel", "Hafermilch"),
        click("Hinzufügen"),
        expect("Hafermilch"),
        Step::Reload,
        expect("Hafermilch"),
    ];
    let seen = look(dir.path(), &[route("Eintragen", steps)]);
    assert_eq!((seen.faults, &seen.tried[0].failure), (vec![], &None));
    assert!(!dir.path().join("data").exists());
}

#[test]
fn leere_seiten_fallen_auf() {
    if no_browser() {
        return;
    }
    let pages = [
        r#"<div id=app></div><script src="fehlt.js"></script><script>start()</script>"#,
        r#"<body style="background:#fff;color:#fff"><h1>Weiß auf Weiß</h1>"#,
    ];
    for (i, page) in pages.iter().enumerate() {
        let dir = product(&[("index.html", page)]);
        let visit = look(dir.path(), &[route("Egal", vec![expect("x")])]);
        assert_eq!(visit.faults.len(), 1);
        assert_eq!(visit.faults[0].kind, FaultKind::Blank);
        assert!(visit.faults[0].kind.blocking() && visit.tried.is_empty());
        if i == 0 {
            assert!(visit.faults[0].detail.contains("start is not defined"));
            assert!(visit.faults[0].detail.contains("404 /fehlt.js"));
        }
    }
}

#[test]
fn meldet_fehler_fehlende_dateien_und_zu_breites() {
    if no_browser() {
        return;
    }
    let page = r#"<!doctype html><meta name=viewport content="width=device-width"><h1>Da</h1>
        <img src="bild.png" alt="Bild"><div style="width:900px">breit</div>
        <script>console.error("kein", 3); throw new Error("Absturz")</script>"#;
    let dir = product(&[("index.html", page)]);
    let faults = look(dir.path(), &[]).faults;
    let of = |kind| {
        &faults
            .iter()
            .find(|f| f.kind == kind)
            .unwrap_or_else(|| panic!("{kind:?}: {faults:?}"))
            .detail
    };
    assert!(of(FaultKind::Errors).contains("kein 3"));
    assert!(of(FaultKind::Errors).contains("Absturz"));
    assert!(of(FaultKind::Missing).contains("/bild.png"));
    assert!(of(FaultKind::Phone).contains("390"));
    assert!(faults.iter().all(|f| !f.kind.blocking()));
}

#[test]
fn ohne_seite_gibt_es_nichts_zu_sehen() {
    let dir = product(&[("main.py", "print(1)")]);
    let look = Look {
        project: dir.path(),
        language: "de",
        routes: &[],
    };
    let visit = visit(&look, None, &AtomicBool::new(false));
    assert_eq!(visit.unseen, Some(Unseen::NoPage));
}
