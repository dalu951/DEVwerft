//! Probelauf mit einem echten Browser (ADR-0063), ohne Netz und ohne Agent.
//! Fehlt auf dem Rechner ein Browser, entfallen diese Tests.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use devwerft_core::project::{StarterTemplate, write_starter};
use devwerft_core::trial::{
    DIR, FailureKind, FaultKind, Look, Route, Shot, Step, Unseen, View, Visit, find_browser, visit,
    visit_with,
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
        earlier: &[],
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
/// Rückt beim ersten Blick auf den Knopf alles nach unten, wie eine Seite, die
/// gerade noch etwas nachlädt.
const LATE: &str = r#"<!doctype html><meta name=viewport content="width=device-width">
<title>Spät</title><h1>Konto</h1><div id=hint></div><button id=b>Öffnen</button><p id=p></p>
<script>
const at = document.elementFromPoint.bind(document);
document.elementFromPoint = (x, y) => { const el = at(x, y); if (el === b) hint.style.height = "200px"; return el; };
b.onclick = () => { p.textContent = "Geöffnet"; };
</script>"#;

#[test]
fn klickt_erst_wenn_nichts_mehr_verrutscht() {
    if no_browser() {
        return;
    }
    let dir = product(&[("index.html", LATE)]);
    let routes = [route("Öffnen", vec![click("Öffnen"), expect("Geöffnet")])];
    let visit = look(dir.path(), &routes);
    assert!(visit.tried[0].failure.is_none(), "{visit:#?}");
}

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
        earlier: &[],
    };
    let visit = visit(&look, None, &AtomicBool::new(false));
    assert_eq!(visit.unseen, Some(Unseen::NoPage));
}

/// Der eingetippte Text steht noch im Feld. Das beweist nicht, dass der Knopf
/// etwas tut.
#[test]
fn eingetipptes_allein_ist_kein_beweis() {
    if no_browser() {
        return;
    }
    let page = |script: &str| {
        let html = format!(
            "<label>Was? <input id=i></label><button id=b>Los</button><p id=p></p><script>{script}</script>"
        );
        let dir = product(&[("index.html", &html)]);
        let steps = vec![enter("Was?", "Milch"), click("Los"), expect("Milch")];
        let visit = look(dir.path(), &[route("Eintragen", steps)]);
        visit.tried[0].failure.as_ref().map(|f| f.kind)
    };
    assert_eq!(page(""), Some(FailureKind::NotShown));
    assert_eq!(page("b.onclick = () => { p.textContent = i.value; }"), None);
}

/// Zehn Verstöße, die eine Maschine erkennt, jeder von anderer Art.
const BARRIERS: &str = r##"<!doctype html><html><head>
<meta name=viewport content="width=device-width, user-scalable=no">
<style>
body { background: #fff; color: #222; font: 16px sans-serif }
.pale { color: #bbb } .none:focus-visible { outline: 2px solid transparent } .fake { cursor: pointer; width: 6em }
.tiny { display: inline-block; width: 12px; height: 12px; overflow: hidden; padding: 0; border: 0; margin: 0 }
@media (prefers-color-scheme: dark) { .night { color: #444; background: #333 } }
</style></head><body><main>
<h1>Einkauf</h1>
<p class=pale>Noch nichts eingetragen</p>
<p class=night>Nur nachts schlecht zu lesen</p>
<img src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" width=40 height=40>
<input id=i> <button id=b class=none>Hinzufügen</button>
<button id=n><svg width=20 height=20><circle r=9 cx=10 cy=10 /></svg></button>
<div class=fake id=f>Leeren</div>
<button class=tiny>a</button><button class=tiny>b</button>
<ul id=l></ul>
</main><script>
b.onclick = () => { const li = document.createElement("li"); li.textContent = i.value; l.append(li); };
f.onclick = () => { l.innerHTML = ""; };
</script></body></html>"##;

const REPAIRED: &str = r##"<!doctype html><html lang=de><head><title>Einkauf</title>
<meta name=viewport content="width=device-width">
<style>
body { background: #fff; color: #222; font: 16px sans-serif } button { min-width: 32px; min-height: 32px }
</style></head><body><main>
<h1>Einkauf</h1><p>Noch nichts eingetragen</p><p>Nur nachts schlecht zu lesen</p>
<img alt="Einkaufskorb" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" width=40 height=40>
<label>Was fehlt? <input id=i></label> <button id=b>Hinzufügen</button>
<button id=n aria-label="Hilfe"><svg width=20 height=20><circle r=9 cx=10 cy=10 /></svg></button>
<button id=f>Leeren</button><button>a</button><button>b</button>
<ul id=l></ul>
</main><script>
b.onclick = () => { const li = document.createElement("li"); li.textContent = i.value; l.append(li); };
f.onclick = () => { l.innerHTML = ""; };
</script></body></html>"##;

fn rules(visit: &Visit) -> Vec<&str> {
    let usability = visit.usability.as_ref().unwrap();
    assert!(!usability.partial);
    let mut rules: Vec<&str> = usability.barriers.iter().map(|b| b.rule.as_str()).collect();
    rules.sort_unstable();
    rules
}

#[test]
fn findet_zehn_verstoesse_und_keinen_nach_der_reparatur() {
    if no_browser() {
        return;
    }
    let add = |field: &str| {
        let steps = vec![enter(field, "Milch"), click("Hinzufügen"), expect("Milch")];
        [route("Eintragen", steps)]
    };
    let bad = look(
        product(&[("index.html", BARRIERS)]).path(),
        &add("css:input"),
    );
    assert_eq!(
        rules(&bad),
        [
            "button-name",
            "color-contrast",
            "document-title",
            "focus-hidden",
            "html-has-lang",
            "image-alt",
            "keyboard-unreachable",
            "label",
            "meta-viewport",
            "target-size",
        ]
    );
    let of = |rule: &str| {
        let all = &bad.usability.as_ref().unwrap().barriers;
        &all.iter().find(|b| b.rule == rule).unwrap().places
    };
    let labels = |rule| {
        of(rule)
            .iter()
            .map(|p| p.label.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(labels("keyboard-unreachable"), ["Leeren"]);
    assert_eq!(labels("focus-hidden"), ["Hinzufügen"]);
    let contrast = of("color-contrast");
    assert_eq!(contrast.len(), 2);
    assert!(!contrast[0].dark && contrast[1].dark);
    assert_eq!(of("button-name")[0].element, "button");
    assert_eq!(of("html-has-lang")[0].element, "page");

    let good = look(
        product(&[("index.html", REPAIRED)]).path(),
        &add("Was fehlt?"),
    );
    assert_eq!(rules(&good), [""; 0]);
    assert_eq!((good.faults, &good.tried[0].failure), (vec![], &None));
}

/// Bedienbares, das anders gebaut ist als üblich, ist kein Verstoß.
#[test]
fn tastaturdurchgang_kennt_die_ueblichen_muster() {
    if no_browser() {
        return;
    }
    let page = |body: &str| {
        let head = "<!doctype html><html lang=de><title>T</title>\
                    <meta name=viewport content='width=device-width'>";
        let dir = product(&[("index.html", &format!("{head}<body><main>{body}</main>"))]);
        let visit = look(dir.path(), &[]);
        rules(&visit).join(" ")
    };
    let fine = r##"
<div role=tablist aria-label=Ansicht><button role=tab aria-selected=true>Eins</button><button role=tab tabindex=-1 aria-selected=false>Zwei</button></div>
<fieldset><legend>Art</legend><label><input type=radio name=a checked> Obst</label><br><label><input type=radio name=a> Gemüse</label></fieldset>
<label>Tag <input type=datetime-local></label>
<style>.s{position:absolute;opacity:0;width:44px;height:24px} .k{display:inline-block;width:44px;height:24px;background:#777;transition:box-shadow .3s} .s:focus-visible+.k{box-shadow:0 0 0 3px #005} .card{cursor:pointer}</style>
<label class=card style="display:inline-block;margin:20px"><input class=s type=checkbox><span class=k></span> Erinnern</label>
<div class=card><h2>Karte</h2><a href="#x">Öffnen</a></div>
<button disabled>Gesperrt</button>"##;
    assert_eq!(page(fine), "");
    let modal = r#"<button>Dahinter</button><dialog id=d aria-label=Frage><button>Ja</button></dialog><script>d.showModal()</script>"#;
    assert_eq!(page(modal), "");
    let trap = r#"<label>Code <textarea id=t></textarea></label> <button>Weiter</button>
<script>t.onkeydown = (e) => { if (e.key === "Tab") { e.preventDefault(); t.value += " "; } }</script>"#;
    assert_eq!(page(trap), "keyboard-trap");
}

/// Was DEVwerft selbst als Grundlage liefert, besteht die eigene Messung.
#[test]
fn eigene_vorlagen_sind_bedienbar() {
    if no_browser() {
        return;
    }
    let add = || {
        vec![
            enter("Titel", "Hafermilch"),
            click("Hinzufügen"),
            expect("Hafermilch"),
            click("Tabelle einlesen oder speichern"),
            expect("Als Tabelle speichern"),
        ]
    };
    let mut join = vec![
        click("Neues Konto anlegen"),
        enter("E-Mail-Adresse", "mia@example.org"),
        enter("Passwort", "vier kleine Enten"),
        click("css:#submit"),
        expect("Neuer Eintrag"),
        click("Konto"),
        expect("Passwort ändern"),
    ];
    join.extend(add());
    for (template, steps) in [
        (StarterTemplate::WebStatic, None),
        (StarterTemplate::WebData, Some(add())),
        (StarterTemplate::WebLogin, Some(join)),
    ] {
        let dir = product(&[]);
        write_starter(template, "Zettel", dir.path()).unwrap();
        devwerft_core::design::write(dir.path(), &Default::default()).unwrap();
        let routes: Vec<Route> = steps.map(|s| route("Eintragen", s)).into_iter().collect();
        let visit = look(dir.path(), &routes);
        assert!(
            visit.tried.iter().all(|t| t.failure.is_none()),
            "{visit:#?}"
        );
        assert_eq!(
            rules(&visit),
            [""; 0],
            "{template:?}: {:#?}",
            visit.usability
        );
    }
}

/// Baut sich die Seite nach dem Anmelden vor den Augen auf, rutscht alles nach
/// unten und ein Klick geht daneben.
#[test]
fn anmeldung_zeigt_erst_die_fertige_seite() {
    if no_browser() {
        return;
    }
    let dir = product(&[]);
    write_starter(StarterTemplate::WebLogin, "Zettel", dir.path()).unwrap();
    devwerft_core::design::write(dir.path(), &Default::default()).unwrap();
    let page = dir.path().join("public/index.html");
    let html = fs::read_to_string(&page).unwrap();
    let watched = html.replace(
        "<script type=\"module\"",
        "<script src=\"watch.js\"></script>\n  <script type=\"module\"",
    );
    assert_ne!(html, watched);
    fs::write(&page, watched).unwrap();
    fs::write(
        dir.path().join("public/watch.js"),
        r#"const home = document.getElementById("home");
new MutationObserver((_, watch) => {
  if (home.hidden) return;
  watch.disconnect();
  const ready = document.getElementById("group").options.length > 0;
  document.body.append(ready ? "Gleich fertig" : "Noch leer");
}).observe(home, { attributes: true });"#,
    )
    .unwrap();
    let steps = vec![
        click("Neues Konto anlegen"),
        enter("E-Mail-Adresse", "mia@example.org"),
        enter("Passwort", "vier kleine Enten"),
        click("css:#submit"),
        expect("Neuer Eintrag"),
        expect("Gleich fertig"),
    ];
    let visit = look(dir.path(), &[route("Anmelden", steps)]);
    assert!(
        visit.tried.iter().all(|t| t.failure.is_none()),
        "{visit:#?}"
    );
}

/// Ein Server, der den Schlüssel an `/leck` verrät, an `/fern` in eine Adresse
/// schreibt und ihn sonst nur benutzt.
const KEYED: &str = r#"import { createServer } from "node:http";
const key = process.env.KARTEN_KEY ?? "";
const WAY = "/gut";
createServer((req, res) => {
  if (req.url === "/") return res.end(`<!doctype html><title>Karte</title><h1>Karte</h1><p id=p>…</p>
    <script>fetch("${WAY}").then((r) => r.text()).then((x) => {
      p.textContent = x.length > 20 ? "Antwort" : x;
      if (x.startsWith("/")) fetch(x);
    })</script>`);
  console.log(`Anfrage mit ${key}`);
  if (req.url === "/leck") return res.end(JSON.stringify({ lang: "x".repeat(20), key }));
  if (req.url === "/fern") return res.end(`/k?${encodeURIComponent(key).slice(0, 19)}`);
  res.end(key ? "Schlüssel da" : "fehlt");
}).listen(Number(process.env.PORT), "127.0.0.1", () => console.log(`http://localhost:${process.env.PORT}`));
"#;

#[test]
fn der_schluessel_erreicht_das_produkt_aber_nie_den_browser() {
    if no_browser() {
        return;
    }
    let env = [("KARTEN_KEY".to_string(), "ab/c-geheim-1234".to_string())];
    let start = r#"{"scripts":{"start":"node serve.mjs"}}"#;
    let run = |way: &str, env: &[(String, String)]| {
        let source = KEYED.replace("/gut", way);
        let dir = product(&[("package.json", start), ("serve.mjs", &source)]);
        let routes = [route("Karte", vec![expect("Schlüssel da")])];
        let look = Look {
            project: dir.path(),
            language: "de",
            routes: &routes,
            earlier: &[],
        };
        let visit = visit_with(&look, env, None, &AtomicBool::new(false));
        assert_eq!(visit.unseen, None);
        assert!(!format!("{visit:?}").contains("geheim"));
        visit
    };
    let good = run("/gut", &env);
    assert!(!good.leaked && good.tried[0].failure.is_none(), "{good:?}");
    assert!(!good.pictures.is_empty() || good.tried[0].after.is_some());
    for way in ["/leck", "/fern"] {
        let bad = run(way, &env);
        assert!(bad.leaked && bad.pictures.is_empty(), "{way}: {bad:?}");
        assert_eq!(bad.tried[0].after, None);
    }
}

/// Eine Startseite mit Uhr, zufälliger Farbfläche und einer Liste. Jeder Besuch
/// beginnt mit leerem Speicher. Nur aus sehr vielen Farben kommt deshalb nicht
/// manchmal zweimal dieselbe, die dann wie eine gewollte aussähe.
fn front(style: &str, time: &str) -> String {
    let rows: String = [
        "Milch kaufen",
        "Brot holen",
        "Post wegbringen",
        "Blumen gießen",
    ]
    .map(|r| format!("<li>{r}</li>"))
    .concat();
    format!(
        "<!doctype html><html lang=de><meta name=viewport content='width=device-width'>\
         <title>Tag</title><style>body{{font:20px sans-serif;margin:24px}} li{{margin:12px 0}}\
         #c{{font-size:64px;text-align:center}} #s{{height:32px}}\
         @keyframes k{{to{{transform:translateX(80px)}}}} #k{{width:40px;height:40px;background:#06c;animation:k 1s infinite}}\
         {style}</style><h1>Mein Tag</h1><p id=c>{time}</p><p id=s></p><div id=k></div><ul>{rows}</ul>\
         <script>s.style.background = `rgb(${{crypto.getRandomValues(new Uint8Array(3)).join(' ')}})`</script></html>"
    )
}

#[test]
fn bemerkt_eine_verschobene_seite_aber_keine_andere_uhrzeit() {
    if no_browser() {
        return;
    }
    let dir = product(&[("index.html", &front("", "9:59 Uhr"))]);
    let visit_with = |page: &str, earlier: &[Shot]| {
        fs::write(dir.path().join("index.html"), page).unwrap();
        let look = Look {
            project: dir.path(),
            language: "de",
            routes: &[],
            earlier,
        };
        visit(&look, None, &AtomicBool::new(false))
    };
    let first = visit_with(&front("", "9:59 Uhr"), &[]);
    assert_eq!(first.shots.len(), 2, "{first:?}");
    assert_eq!(first.changed, []);
    let place = dir.path().join(DIR);
    let earlier: Vec<Shot> = first
        .shots
        .into_iter()
        .map(|shot| {
            let picture = format!("alt-{}", shot.picture);
            fs::copy(place.join(&shot.picture), place.join(&picture)).unwrap();
            Shot { picture, ..shot }
        })
        .collect();

    let later = visit_with(&front("", "10:00 Uhr"), &earlier);
    assert_eq!((later.changed, later.faults), (vec![], vec![]));
    let moved = visit_with(&front("ul{margin-left:45%}", "10:00 Uhr"), &earlier);
    assert_eq!(moved.changed, [View::Computer, View::Phone]);
    assert!(moved.shots.iter().all(|s| s.overlaps.is_empty()));
    // Nur in Handygröße.
    let narrow = "@media(max-width:500px){ul{margin-top:200px}}";
    let phone = visit_with(&front(narrow, "7:00 Uhr"), &earlier);
    assert_eq!(phone.changed, [View::Phone]);
}

#[test]
fn nur_sichtbar_uebereinanderliegende_texte_sind_ein_bruch() {
    if no_browser() {
        return;
    }
    let found = |body: &str| {
        let page = format!(
            "<!doctype html><html lang=de><meta name=viewport content='width=device-width'>\
             <title>T</title><style>body{{font:20px sans-serif}} .on{{position:absolute;top:0;left:0}}\
             .box{{position:relative}}</style>{body}</html>"
        );
        let dir = product(&[("index.html", &page)]);
        let mut visit = look(dir.path(), &[]);
        assert_eq!(visit.shots.len(), 2, "{body}: {:?}", visit.faults);
        visit.shots.remove(0).overlaps
    };
    let below = "<div style='height:1500px'></div>";
    let on_top = "<div class=box><p style='margin:0'>Rechnung</p><p class=on style='margin:0'>Angebot</p></div>";
    assert_eq!(found(on_top), ["„Rechnung“ / „Angebot“"]);
    assert_eq!(
        found(&format!("<h1>Oben</h1>{below}{on_top}{below}")).len(),
        1
    );
    // Text läuft aus seinem zu niedrigen Kasten in den nächsten.
    let spill = "<div style='height:20px;width:120px'>Ein langer Text über viele Zeilen hinweg</div>\
                 <div style='background:#eee'><p style='margin:0'>Der nächste Abschnitt</p></div>";
    assert_eq!(found(spill).len(), 1);

    for fine in [
        // Ein Fenster, eine feste Kopfzeile und Unsichtbares.
        "<p>Rechnung</p><div style='position:fixed;inset:0;background:#fff'><p>Angebot</p></div>",
        "<header style='position:fixed;top:0;left:0;right:0;background:#fff'>Kopf</header><p>Rechnung</p>",
        "<div class=box><p>Rechnung</p><p class=on style='opacity:0'>Angebot</p></div>",
        "<div class=box><p>Rechnung</p><p class=on style='clip-path:inset(50%);overflow:hidden;width:1px;height:1px'>Angebot</p></div>",
        "<div class=box><p>Rechnung</p><p class=on aria-hidden=true>Angebot</p></div>",
        "<h1 style='line-height:0.9;width:200px'>Eine enge <b>Überschrift</b> über viele Zeilen</h1>",
    ] {
        assert_eq!(found(fine), Vec::<String>::new(), "{fine}");
    }
}

/// Ein Foto von rund 8 MB, wie es aus einer Kamera kommt.
fn photo() -> Vec<u8> {
    let (width, height) = (1800u32, 1500u32);
    let pixel = |i: u32| {
        let (x, y) = (i % width, i / width);
        [(x / 8) as u8, (y / 8) as u8, 120]
    };
    let pixels: Vec<u8> = (0..width * height).flat_map(pixel).collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::NoCompression);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn misst_ein_grosses_bild_und_legt_eine_kleinere_fassung_bereit() {
    if no_browser() {
        return;
    }
    let page = |picture: &str| {
        format!(
            "<!doctype html><html lang=de><meta name=viewport content='width=device-width'>\
             <title>Verein</title><h1>Unser Fest</h1><p>Kommt alle.</p>{picture}</html>"
        )
    };
    let dir = product(&[("index.html", &page(""))]);
    let light = look(dir.path(), &[]).weight.unwrap();
    assert!(light.bytes > 100 && light.bytes < 2_000, "{light:?}");
    assert_eq!(light.files[0].path, "/");
    // Zwei Wege zum Server und zurück sind das Mindeste.
    assert!(light.millis.unwrap() >= 150 && !light.endless, "{light:?}");

    fs::write(dir.path().join("fest 1.png"), photo()).unwrap();
    let picture = "<img src='fest 1.png' alt=Fest style='width:100%'>";
    fs::write(dir.path().join("index.html"), page(picture)).unwrap();
    let heavy = look(dir.path(), &[]).weight.unwrap();
    assert!(heavy.bytes > 8_000_000, "{heavy:?}");
    // Mit 200 KB je Sekunde dauert das 40 Sekunden.
    assert!(heavy.endless && heavy.millis.is_none(), "{heavy:?}");
    let file = &heavy.files[0];
    assert!(file.picture && file.path == "/fest%201.png", "{file:?}");
    let small = file.light.as_ref().unwrap();
    assert_eq!((small.width, small.height), (1600, 1333));
    assert!(small.bytes < 300_000, "{small:?}");
    let made = fs::read(dir.path().join(DIR).join(&small.name)).unwrap();
    assert!(made.starts_with(b"RIFF") && made.len() as u64 == small.bytes);

    // Mit der kleineren Fassung ist die Seite wieder schnell.
    fs::write(dir.path().join("fest.webp"), made).unwrap();
    let picture = "<img src=fest.webp alt=Fest style='width:100%'>";
    fs::write(dir.path().join("index.html"), page(picture)).unwrap();
    let after = look(dir.path(), &[]).weight.unwrap();
    assert!(after.bytes < 320_000 && !after.endless, "{after:?}");
    // Das Bild braucht mindestens einen Weg mehr. Ein Vergleich mit der leichten Seite wäre
    // Zufall: Auf einem ausgelasteten Rechner dauert jede Messung verschieden lang.
    assert!(after.millis.unwrap() >= 225, "{after:?}");
}
