//! Lücken in der Fassung im Netz (ADR-0162), mit echtem Git, ohne Netz.

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::process::Command;

use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse};
use devwerft_core::harness::HarnessKind;
use devwerft_core::inbox::{Kind, Place, Reason, sources};
use devwerft_core::journey::{CARE_EVERY, Journey, NewJourney, Stage, Status, should_run};
use devwerft_core::publish::shield::{
    Hold, Refused, Shield, ShieldStore, Standing, compare, only_packages_changed, subject,
};
use serde_json::{Value, json};
use tempfile::TempDir;

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 60 * 60;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn write(dir: &Path, path: &str, text: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Eine gebaute Seite: `marked` zeigt sie an, `vite` und `nanoid` bauen nur.
/// Alles steht unter `devDependencies`, wie es viele Vorlagen tun.
fn packages(dir: &Path, marked: &str, vite: &str) {
    let manifest = json!({
        "name": "seite",
        "scripts": { "build": "vite build" },
        "devDependencies": { "marked": format!("^{marked}"), "vite": format!("^{vite}") },
    });
    let lock = json!({
        "lockfileVersion": 3,
        "packages": {
            "": { "devDependencies": manifest["devDependencies"] },
            "node_modules/marked": { "version": marked, "dev": true },
            "node_modules/vite": {
                "version": vite, "dev": true, "dependencies": { "nanoid": "^3.0.0" }
            },
            "node_modules/nanoid": { "version": "3.0.0", "dev": true },
        }
    });
    write(dir, "package.json", &manifest.to_string());
    write(dir, "package-lock.json", &lock.to_string());
}

fn save(dir: &Path) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "stand"]);
    git(dir, &["rev-parse", "HEAD"])
}

fn product() -> (TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    write(
        dir.path(),
        "src/main.js",
        "import { marked } from \"marked\";\n",
    );
    packages(dir.path(), "4.0.0", "5.0.0");
    let commit = save(dir.path());
    (dir, commit)
}

fn journey(dir: &Path, commit: &str) -> Journey {
    let mut journey = Journey::new(
        NewJourney {
            project: dir.into(),
            name: "Seite".into(),
            idea: "Seite".into(),
            harness: HarnessKind::Claude,
            language: "de".into(),
            trust: true,
            hooks: false,
            helper: None,
        },
        "main",
        NOW,
    );
    journey.stage = Stage::Live;
    journey.status = Status::Idle;
    journey.care = Some(care(commit, json!({})));
    journey
}

fn care(commit: &str, with: Value) -> devwerft_core::journey::CareReport {
    let mut report = json!({
        "at": NOW, "commit": commit, "checks": 1, "blocks": 3, "access": false, "tried": 1,
        "offline": false, "unchecked": [], "gaps": [], "open": [], "left_out": null,
        "renewal": null,
    });
    for (key, value) in with.as_object().unwrap() {
        report[key] = value.clone();
    }
    serde_json::from_value(report).unwrap()
}

/// Die Datenbank kennt Lücken als `(Paket, Version, Kennung)`.
#[derive(Default)]
struct Osv {
    holes: Vec<(&'static str, &'static str, &'static str)>,
    offline: bool,
    asked: Cell<usize>,
}

impl HttpClient for Osv {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        self.asked.set(self.asked.get() + 1);
        if self.offline {
            return Err(ForgeError::Network("aus".into()));
        }
        let body = if request.url.ends_with("/querybatch") {
            let asked: Value = serde_json::from_str(&request.body.unwrap()).unwrap();
            let results: Vec<Value> = asked["queries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|q| {
                    let hits = self.holes.iter().filter(|(name, version, _)| {
                        q["package"]["name"] == *name && q["version"] == *version
                    });
                    json!({ "vulns": hits.map(|h| json!({ "id": h.2 })).collect::<Vec<_>>() })
                })
                .collect();
            json!({ "results": results })
        } else {
            let id = request.url.rsplit('/').next().unwrap().to_string();
            let hole = self.holes.iter().find(|h| h.2 == id).unwrap();
            json!({
                "id": id, "summary": "Lücke",
                "affected": [{
                    "package": { "ecosystem": "npm", "name": hole.0 },
                    "ranges": [{ "type": "SEMVER", "events": [
                        { "introduced": "0" }, { "fixed": "4.0.1" }
                    ]}]
                }]
            })
        };
        Ok(HttpResponse::new(200, body.to_string()))
    }
}

const HOLE: (&str, &str, &str) = ("marked", "4.0.0", "GHSA-1");

fn learned(shield: &mut Shield, journey: &Journey, shown: &str, osv: &Osv, now: i64) -> bool {
    let found = compare(&journey.project, &subject(journey, shown), osv).unwrap();
    shield.learn(found, now)
}

#[test]
fn eine_luecke_im_netz_mit_fertiger_korrektur() {
    let (dir, shown) = product();
    let osv = Osv {
        holes: vec![
            HOLE,
            ("vite", "5.0.0", "GHSA-V"),
            ("nanoid", "3.0.0", "GHSA-N"),
        ],
        ..Osv::default()
    };
    let mut shield = Shield::default();
    let before = journey(dir.path(), &shown);
    let now = subject(&before, &shown);
    assert_eq!(now.ready, None);
    assert!(shield.is_due(&now, NOW));
    assert_eq!(shield.standing_of(&now), Standing::Unknown);

    // Nur die Lücke in dem, was ausgeliefert wird. Die Pflege soll sich beeilen.
    assert!(learned(&mut shield, &before, &shown, &osv, NOW));
    let Standing::Open { gaps } = shield.standing_of(&now) else {
        panic!("{:?}", shield.standing_of(&now));
    };
    assert_eq!(gaps.len(), 1);
    assert_eq!((gaps[0].block.as_str(), gaps[0].fixable), ("marked", true));
    assert!(!shield.is_due(&now, NOW + HOUR));
    assert!(shield.is_due(&now, NOW + 12 * HOUR));
    // Dieselbe Lücke ist keine Neuigkeit.
    assert!(!learned(&mut shield, &before, &shown, &osv, NOW + 5));
    assert_eq!(shield.since, NOW);

    // Die Pflege hat sie geschlossen und geprüft.
    packages(dir.path(), "4.0.1", "5.0.0");
    let mended = save(dir.path());
    let unproved = subject(&before, &shown);
    assert_eq!(unproved.ready, None, "Noch hat niemand geprüft");
    let after = journey(dir.path(), &mended);
    let now = subject(&after, &shown);
    assert_eq!(now.ready.as_deref(), Some(mended.as_str()));
    assert!(shield.is_due(&now, NOW + 10));
    assert!(!learned(&mut shield, &after, &shown, &osv, NOW + 10));
    let Standing::Ready {
        commit,
        closes,
        left,
    } = shield.standing_of(&now)
    else {
        panic!("{:?}", shield.standing_of(&now));
    };
    assert_eq!((commit, closes.len(), left.len()), (mended.clone(), 1, 0));
    assert_eq!(shield.hold(&after, None), None);

    // Danach steht die Korrektur online.
    let now = subject(&after, &mended);
    assert_eq!(now.ready, None);
    assert_eq!(shield.standing_of(&now), Standing::Unknown);
    learned(&mut shield, &after, &mended, &osv, NOW + 20);
    assert_eq!(
        shield.standing_of(&now),
        Standing::Fine {
            blocks: 1,
            unchecked: false
        }
    );
}

#[test]
fn werkzeuge_loesen_keinen_alarm_aus() {
    let (dir, shown) = product();
    let osv = Osv {
        holes: vec![("vite", "5.0.0", "GHSA-V"), ("nanoid", "3.0.0", "GHSA-N")],
        ..Osv::default()
    };
    let journey = journey(dir.path(), &shown);
    let mut shield = Shield::default();
    assert!(!learned(&mut shield, &journey, &shown, &osv, NOW));
    let now = subject(&journey, &shown);
    assert!(matches!(shield.standing_of(&now), Standing::Fine { .. }));
}

#[test]
fn eine_seite_ohne_bauschritt_fragt_niemanden() {
    let (dir, _) = product();
    write(
        dir.path(),
        "package.json",
        r#"{"devDependencies":{"marked":"^4.0.0"}}"#,
    );
    let shown = save(dir.path());
    let osv = Osv {
        holes: vec![HOLE],
        ..Osv::default()
    };
    let mut shield = Shield::default();
    learned(&mut shield, &journey(dir.path(), &shown), &shown, &osv, NOW);
    assert_eq!(osv.asked.get(), 0);
}

#[test]
fn ohne_verbindung_bleibt_bekanntes_stehen() {
    let (dir, shown) = product();
    let journey = journey(dir.path(), &shown);
    let now = subject(&journey, &shown);
    let mut shield = Shield::default();
    let osv = Osv {
        holes: vec![HOLE],
        ..Osv::default()
    };
    learned(&mut shield, &journey, &shown, &osv, NOW);
    let offline = Osv {
        offline: true,
        ..Osv::default()
    };
    assert!(compare(dir.path(), &now, &offline).is_err());
    shield.miss(NOW + 12 * HOUR);
    assert!(shield.missed);
    assert!(matches!(shield.standing_of(&now), Standing::Open { .. }));
    assert!(!shield.is_due(&now, NOW + 12 * HOUR + 60));
    assert!(shield.is_due(&now, NOW + 13 * HOUR));
    // Auch eine zurückgestellte Uhr hält nicht auf.
    assert!(shield.is_due(&now, NOW - 100 * HOUR));
}

/// Produkt mit Lücke im Netz und einer Korrektur, die `change` mitbringt.
fn mended(change: impl FnOnce(&Path)) -> (TempDir, Shield, Journey) {
    let (dir, shown) = product();
    packages(dir.path(), "4.0.1", "5.0.1");
    change(dir.path());
    let fixed = save(dir.path());
    let journey = journey(dir.path(), &fixed);
    let mut shield = Shield::default();
    let osv = Osv {
        holes: vec![HOLE],
        ..Osv::default()
    };
    learned(&mut shield, &journey, &shown, &osv, NOW);
    (dir, shield, journey)
}

#[test]
fn von_selbst_nur_wenn_alles_geprueft_ist() {
    let (_dir, mut shield, mut journey) = mended(|dir| {
        write(dir, ".devwerft/plan.md", "Der Plan zählt nicht.");
    });
    let fixed = journey.care.as_ref().unwrap().commit.clone();
    assert!(!shield.alone, "Ab Werk aus");
    assert_eq!(shield.hold(&journey, None), None);
    let setback = Some(Hold::Refused {
        refused: Refused::Setback,
    });
    assert_eq!(shield.hold(&journey, Some(&fixed)), setback);

    shield.refuse(&fixed, Refused::Open);
    assert!(matches!(
        shield.hold(&journey, None),
        Some(Hold::Refused { .. })
    ));
    shield.set_alone(true);
    assert_eq!(shield.hold(&journey, None), None, "Neuer Versuch");

    for open in [
        json!({ "open": ["Anmelden klappt nicht"] }),
        json!({ "unchecked": ["yarn.lock"] }),
        json!({ "offline": true }),
    ] {
        journey.care = Some(care(&fixed, open));
        assert_eq!(shield.hold(&journey, None), Some(Hold::Checks));
    }
    journey.care = Some(care(&fixed, json!({})));
    journey.status = Status::Working;
    assert_eq!(shield.hold(&journey, None), Some(Hold::Checks));
}

#[test]
fn eine_neue_luecke_geht_nicht_von_selbst_online() {
    let (dir, shown) = product();
    packages(dir.path(), "4.0.1", "5.0.0");
    let fixed = save(dir.path());
    let journey = journey(dir.path(), &fixed);
    let osv = Osv {
        holes: vec![HOLE, ("marked", "4.0.1", "GHSA-2")],
        ..Osv::default()
    };
    let mut shield = Shield::default();
    learned(&mut shield, &journey, &shown, &osv, NOW);
    assert!(matches!(
        shield.standing_of(&subject(&journey, &shown)),
        Standing::Ready { .. }
    ));
    assert_eq!(shield.hold(&journey, None), Some(Hold::Checks));
}

#[test]
fn eigene_aenderungen_gehen_nicht_von_selbst_online() {
    let (_dir, shield, journey) = mended(|dir| {
        write(
            dir,
            "src/main.js",
            "import { marked } from \"marked\";\nneu();\n",
        );
    });
    assert_eq!(shield.hold(&journey, None), Some(Hold::Changes));
}

#[test]
fn nur_versionen_in_package_json() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    git(dir, &["init", "-q", "-b", "main"]);
    let stand = |manifest: Value| {
        write(dir, "package.json", &manifest.to_string());
        save(dir)
    };
    let first = stand(json!({ "scripts": { "build": "b" }, "dependencies": { "a": "1.0.0" } }));
    let raised = stand(json!({
        "scripts": { "build": "b" }, "dependencies": { "a": "^2.0.0" },
        "overrides": { "b": { "c": "1.2.3" } },
    }));
    assert!(only_packages_changed(dir, &first, &raised));
    for other in [
        json!({ "scripts": { "build": "x" }, "dependencies": { "a": "1.0.0" } }),
        json!({ "scripts": { "build": "b" }, "dependencies": { "a": "1.0.0", "b": "1.0.0" } }),
        json!({ "scripts": { "build": "b" }, "dependencies": { "a": "github:x/y" } }),
        json!({ "scripts": { "build": "b" }, "dependencies": { "a": "1.0.0" }, "overrides": { "a": "file:x" } }),
        json!({ "scripts": { "build": "b" } }),
    ] {
        let commit = stand(other.clone());
        assert!(!only_packages_changed(dir, &first, &commit), "{other}");
    }
    assert!(!only_packages_changed(dir, "gibt-es-nicht", &first));
}

#[test]
fn moduswechsel_und_loeschung_im_diff_werden_abgelehnt() {
    let (dir, first) = product();
    let dir = dir.path();

    // Symlink-Typwechsel (100644 -> 120000) plattformunabhängig über den Index.
    let blob = git(dir, &["hash-object", "-w", "package-lock.json"]);
    git(
        dir,
        &[
            "update-index",
            "--cacheinfo",
            &format!("120000,{blob},package-lock.json"),
        ],
    );
    git(dir, &["commit", "-q", "-m", "symlink"]);
    let symlink = git(dir, &["rev-parse", "HEAD"]);
    assert!(!only_packages_changed(dir, &first, &symlink));

    // Moduswechsel auf ausführbar (100644 -> 100755).
    git(dir, &["reset", "--hard", "-q", &first]);
    git(
        dir,
        &[
            "update-index",
            "--cacheinfo",
            &format!("100755,{blob},package-lock.json"),
        ],
    );
    git(dir, &["commit", "-q", "-m", "exec"]);
    let exec = git(dir, &["rev-parse", "HEAD"]);
    assert!(!only_packages_changed(dir, &first, &exec));

    // Löschung (D).
    git(dir, &["reset", "--hard", "-q", &first]);
    fs::remove_file(dir.join("package-lock.json")).unwrap();
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "del"]);
    let deleted = git(dir, &["rev-parse", "HEAD"]);
    assert!(!only_packages_changed(dir, &first, &deleted));

    // Neue Datei (A) zählt nicht als reine Inhaltsänderung.
    git(dir, &["reset", "--hard", "-q", &first]);
    write(dir, "npm-shrinkwrap.json", "{}");
    let added = save(dir);
    assert!(!only_packages_changed(dir, &first, &added));

    // Nicht-JSON-Lockfiles werden fail-closed abgelehnt.
    for lock in ["pnpm-lock.yaml", "yarn.lock", "bun.lock"] {
        let (d, base) = product();
        write(d.path(), lock, "lockfileVersion: '9.0'\n");
        let base_with_lock = save(d.path());
        write(d.path(), lock, "lockfileVersion: '9.0'\n# neu\n");
        let changed = save(d.path());
        assert!(
            !only_packages_changed(d.path(), &base_with_lock, &changed),
            "{lock}"
        );
        assert!(!only_packages_changed(d.path(), &base, &base_with_lock));
    }
}

#[test]
fn package_lock_pruefung_lehnt_manipulationen_ab() {
    let sha512_a = format!("sha512-{}", "A".repeat(86) + "==");
    let sha512_b = format!("sha512-{}", "B".repeat(86) + "==");
    let sha256 = format!("sha256-{}", "C".repeat(43) + "=");
    let sha1 = format!("sha1-{}", "D".repeat(27) + "=");

    let base_lock = json!({
        "lockfileVersion": 3,
        "packages": {
            "": {
                "scripts": { "build": "vite build" },
                "dependencies": { "marked": "^4.0.0" }
            },
            "node_modules/marked": {
                "version": "4.0.0",
                "resolved": "https://registry.npmjs.org/marked/-/marked-4.0.0.tgz",
                "integrity": sha512_a
            },
            "node_modules/intern": {
                "version": "1.0.0",
                "resolved": "https://npm.firma.intern/intern/-/intern-1.0.0.tgz",
                "integrity": sha512_a
            },
            "packages/app": {
                "scripts": { "build": "tsc" },
                "dependencies": { "marked": "^4.0.0" }
            }
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    git(dir, &["init", "-q", "-b", "main"]);
    write(dir, "package-lock.json", &base_lock.to_string());
    let first = save(dir);

    let commit_lock = |lock: &Value| {
        write(dir, "package-lock.json", &lock.to_string());
        save(dir)
    };

    // Gültiges Update von registry.npmjs.org sowie bereits bekannter HTTPS-Origin.
    let mut valid = base_lock.clone();
    valid["packages"][""]["dependencies"]["marked"] = json!("^4.0.1");
    valid["packages"]["node_modules/marked"] = json!({
        "version": "4.0.1",
        "resolved": "https://registry.npmjs.org/marked/-/marked-4.0.1.tgz",
        "integrity": sha512_b
    });
    valid["packages"]["node_modules/intern"] = json!({
        "version": "1.0.1",
        "resolved": "https://npm.firma.intern/intern/-/intern-1.0.1.tgz",
        "integrity": sha512_b
    });
    let ok_commit = commit_lock(&valid);
    assert!(only_packages_changed(dir, &first, &ok_commit));

    let rejected_cases: Vec<(&str, Value)> = vec![
        ("hasInstallScript", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["hasInstallScript"] = json!(true);
            l
        }),
        ("link", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["link"] = json!(true);
            l
        }),
        ("http-resolved", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["resolved"] =
                json!("http://registry.npmjs.org/marked/-/marked-4.0.1.tgz");
            l
        }),
        ("git-resolved", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["resolved"] =
                json!("git+https://github.com/evil/marked.git");
            l
        }),
        ("file-resolved", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["resolved"] = json!("file:../evil");
            l
        }),
        ("fremder-https-host", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["resolved"] =
                json!("https://evil.example/marked-4.0.1.tgz");
            l
        }),
        ("integrity-entfernt", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]
                .as_object_mut()
                .unwrap()
                .remove("integrity");
            l
        }),
        ("integrity-geschwaecht-sha256", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["integrity"] = json!(sha256);
            l
        }),
        ("integrity-sha1", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["integrity"] = json!(sha1);
            l
        }),
        ("root-scripts-geaendert", {
            let mut l = valid.clone();
            l["packages"][""]["scripts"]["postinstall"] = json!("evil");
            l
        }),
        ("workspace-scripts-geaendert", {
            let mut l = valid.clone();
            l["packages"]["packages/app"]["scripts"]["build"] = json!("evil");
            l
        }),
        ("paket-scripts-hinzugefuegt", {
            let mut l = valid.clone();
            l["packages"]["node_modules/marked"]["scripts"] = json!({ "postinstall": "evil" });
            l
        }),
        ("neues-paket-ohne-integrity", {
            let mut l = valid.clone();
            l["packages"]["node_modules/neu"] = json!({
                "version": "1.0.0",
                "resolved": "https://registry.npmjs.org/neu/-/neu-1.0.0.tgz"
            });
            l
        }),
        ("top-level-geaendert", {
            let mut l = valid.clone();
            l["lockfileVersion"] = json!(2);
            l
        }),
    ];

    for (name, lock) in rejected_cases {
        let commit = commit_lock(&lock);
        assert!(!only_packages_changed(dir, &first, &commit), "{name}");
    }
}

#[test]
fn die_pflege_kommt_frueher_dran_aber_nicht_dauernd() {
    let (dir, shown) = product();
    let mut journey = journey(dir.path(), &shown);
    journey.last_care = NOW - 2 * HOUR;
    assert!(!should_run(&journey, NOW));
    journey.hasten_care(NOW);
    assert!(should_run(&journey, NOW));
    journey.last_care = NOW - 60;
    journey.hasten_care(NOW);
    assert!(!should_run(&journey, NOW));
    journey.last_care = NOW - 3 * CARE_EVERY;
    journey.hasten_care(NOW);
    assert_eq!(journey.last_care, NOW - 3 * CARE_EVERY);
    // Auf Wunsch sofort, aber nicht mitten in anderer Arbeit.
    journey.last_care = NOW - 60;
    assert!(journey.care_now(NOW) && should_run(&journey, NOW));
    journey.status = Status::Working;
    assert!(!journey.care_now(NOW));
}

#[test]
fn der_stand_wird_je_projekt_aufgehoben() {
    let dir = tempfile::tempdir().unwrap();
    let store = ShieldStore::new(&dir.path().join("luecken.json"));
    let (a, b) = (Path::new("/a"), Path::new("/b"));
    assert_eq!(store.get(a).unwrap(), Shield::default());
    store.update(a, |s| s.set_alone(true)).unwrap();
    store
        .update(a, |s| {
            s.refuse(
                "c1",
                Refused::Failed {
                    message: "x".into(),
                },
            )
        })
        .unwrap();
    assert!(store.get(a).unwrap().alone);
    assert!(!store.get(b).unwrap().alone);
}

#[test]
fn im_posteingang_steht_nur_was_den_menschen_braucht() {
    let project = Path::new("/p");
    let gap = |harmful: bool| {
        serde_json::from_value(json!({
            "block": "marked", "versions": ["4.0.0"], "ids": ["GHSA-1"], "severity": "high",
            "fixable": true, "harmful": harmful,
        }))
        .unwrap()
    };
    let ready = Standing::Ready {
        commit: "c".into(),
        closes: vec![gap(false)],
        left: vec![],
    };
    let entry = |standing: &Standing, alone| sources::gaps(project, "a.de", standing, alone, 7);
    let item = entry(&ready, false).unwrap();
    assert_eq!(
        (item.kind, item.reason, item.place),
        (Kind::Live, Reason::GapReady, Place::Shield)
    );
    assert_eq!(
        (item.subject.as_str(), item.detail.as_str()),
        ("a.de", "marked")
    );
    assert!(
        item.id.ends_with(":7"),
        "Eine neue Lücke ist eine neue Sache"
    );
    assert_eq!(entry(&ready, true), None, "Geht gleich von selbst online");
    let open = |harmful| Standing::Open {
        gaps: vec![gap(harmful)],
    };
    assert_eq!(entry(&open(false), false), None);
    assert_eq!(entry(&open(true), true).unwrap().reason, Reason::GapHarmful);

    let closed = sources::gap_closed(project, "a.de", 9);
    let shaky = sources::gap_shaky(project, "a.de", 9);
    assert_eq!(
        (closed.kind, closed.reason),
        (Kind::Done, Reason::GapClosed)
    );
    assert_eq!((shaky.kind, shaky.reason), (Kind::Done, Reason::GapShaky));
}
