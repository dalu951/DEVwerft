//! Die Bausteine „Daten“ und „Anmeldung“ vor dem Fremdenblick (ADR-0064): Beide
//! bestehen ihn, und eingebaute Lücken fallen auf. Das Produkt läuft dabei wirklich.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use devwerft_core::care::SystemDirRunner;
use devwerft_core::project::{NewProject, ProjectKind, StarterTemplate, Template, create_project};
use devwerft_core::publish::{Obstacle, export, inspect_access, prepare};
use devwerft_core::stranger::{Audience, Doubt, Report};
use tempfile::TempDir;

struct Product {
    _dir: TempDir,
    root: PathBuf,
}

fn product(starter: StarterTemplate) -> Product {
    let dir = TempDir::new().unwrap();
    let request = NewProject {
        kind: ProjectKind::App,
        parent: dir.path().to_path_buf(),
        name: "Notizen".into(),
        starter,
        design: None,
    };
    let made = create_project(&request, &SystemDirRunner, None, &Template::game_studios());
    Product {
        root: made.unwrap().path,
        _dir: dir,
    }
}

impl Product {
    fn change(&self, file: &str, from: &str, to: &str) -> &Self {
        let path = self.root.join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(from), "{file}: {from}");
        fs::write(path, text.replace(from, to)).unwrap();
        self
    }

    fn add(&self, file: &str, text: &str) -> &Self {
        fs::write(self.root.join(file), text).unwrap();
        self
    }

    fn save(&self) {
        for args in [
            &["add", "-A"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "x",
            ],
        ] {
            let status = Command::new("git")
                .current_dir(&self.root)
                .args(args)
                .status();
            assert!(status.unwrap().success());
        }
    }

    fn look(&self) -> Report {
        look(&self.root).expect("das Produkt startet")
    }
}

fn look(root: &Path) -> Option<Report> {
    inspect_access(root, "HEAD", &SystemDirRunner, &AtomicBool::new(false))
}

fn found(report: &Report) -> Vec<(&str, Audience, bool, bool)> {
    report
        .exposures
        .iter()
        .map(|e| (e.name.as_str(), e.audience, e.change, e.seen))
        .collect()
}

#[test]
fn der_baustein_anmeldung_trennt_zwei_nutzer() {
    let app = product(StarterTemplate::WebLogin);
    let report = app.look();
    assert!(report.clear(), "{report:?}");
    assert!(report.visited && report.shared && !report.no_second_user && !report.only_here);
    // Ein Mitglied derselben Gruppe sieht den Eintrag, ein drittes Konto nicht.
    assert!(report.grouped);
    assert_eq!(report.open_sign_up, Some(false));
    // Weder im Projekt noch in dessen Daten bleibt etwas zurück.
    assert!(!app.root.join("data").exists());
}

#[test]
fn der_baustein_daten_antwortet_nur_diesem_rechner() {
    let app = product(StarterTemplate::WebData);
    let report = app.look();
    assert!(report.clear() && report.only_here, "{report:?}");

    // Wer die Sperre lockert, macht alles für jeden auf.
    app.change("server/config.js", "!LOCAL.includes(host)", "false")
        .save();
    let report = app.look();
    assert!(!report.only_here);
    let all = Audience::Everyone;
    assert_eq!(
        found(&report),
        [
            ("/api/entries", all, false, true),
            ("/api/entries/:id", all, true, true),
            ("/api/files", all, false, true),
            ("/api/files/:id", all, true, true),
        ]
    );
    assert!(report.exposures[0].fields.contains(&"title".to_string()));
}

#[test]
fn luecken_zwischen_nutzern_fallen_auf() {
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/entries.js",
        "FROM entries WHERE ${ALLOWED} AND id = ?`",
        "FROM entries WHERE ? IS NOT NULL AND id = ?`",
    )
    .change(
        "server/entries.js",
        "DELETE FROM entries WHERE ${WRITABLE} AND id = ?`",
        "DELETE FROM entries WHERE ? IS NOT NULL AND id = ?`",
    )
    .save();
    // Die Liste ist dicht, der einzelne Eintrag und sein Löschen nicht.
    let report = app.look();
    assert_eq!(
        found(&report),
        [("/api/entries/:id", Audience::Members, true, true)]
    );
}

#[test]
fn gruppen_schuetzen_nicht_wenn_jeder_hineinkommt() {
    // Wer nur nachsieht, ob es die Gruppe gibt, lässt jedes Konto hinein.
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/entries.js",
        "SELECT group_id FROM members WHERE user_id = ?",
        "SELECT id FROM groups WHERE ? IS NOT NULL",
    )
    .change(
        "server/entries.js",
        "SELECT group_id FROM members WHERE ${WRITERS} AND user_id = ?",
        "SELECT id FROM groups WHERE ? IS NOT NULL",
    )
    .save();
    let report = app.look();
    let members = Audience::Members;
    assert_eq!(
        found(&report),
        [
            ("/api/entries", members, false, true),
            ("/api/entries/:id", members, true, true),
            // Dateien richten sich nach dem Eintrag, also auch nach dessen Lücke.
            ("/api/entries/:id/files", members, true, false),
            ("/api/files", members, false, true),
            ("/api/files/:id", members, true, true),
        ],
        "{report:?}"
    );
}

#[test]
fn fremde_koennen_niemanden_aus_einer_gruppe_werfen() {
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/groups.js",
        "if (userId !== user.id || membership.get(id, user.id)?.personal !== 0) owned(user, id);",
        "",
    )
    .save();
    let report = app.look();
    assert_eq!(
        found(&report),
        [(
            "/api/groups/:group/members/:user",
            Audience::Members,
            true,
            false
        )],
        "{report:?}"
    );
}

#[test]
fn wer_nur_lesen_darf_aendert_nichts() {
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/entries.js",
        "role IN ('owner', 'member')",
        "role IS NOT NULL",
    )
    .change(
        "server/groups.js",
        "if (group.role === \"reader\")",
        "if (false)",
    )
    .save();
    let report = app.look();
    let readers = Audience::Readers;
    assert_eq!(
        found(&report),
        [
            ("/api/entries", readers, true, false),
            ("/api/entries/:id", readers, true, false),
            ("/api/entries/:id/files", readers, true, false),
            ("/api/entries/import", readers, true, false),
            ("/api/files/:id", readers, true, false),
        ],
        "{report:?}"
    );
}

#[test]
fn nur_wer_verwaltet_aendert_rollen_mitglieder_und_links() {
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/groups.js",
        "if (found.role !== \"owner\")",
        "if (found.role === \"reader\")",
    )
    .save();
    let report = app.look();
    let writers = Audience::Writers;
    assert_eq!(
        found(&report),
        [
            ("/api/groups/:group/invitation", writers, true, false),
            ("/api/groups/:group/members/:user", writers, true, false),
            // So steht dieselbe Adresse in der Seite.
            ("/api/groups/:id/invitation", writers, true, false),
        ],
        "{report:?}"
    );
}

#[test]
fn niemand_befoerdert_sich_selbst() {
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/groups.js",
        "      setRole(id, userId, role) {\n        owned(user, id);",
        "      setRole(id, userId, role) {\n        if (userId !== user.id) owned(user, id);",
    )
    .save();
    let report = app.look();
    let place = "/api/groups/:group/members/:user";
    assert_eq!(
        found(&report),
        [
            (place, Audience::Writers, true, false),
            (place, Audience::Readers, true, false),
        ],
        "{report:?}"
    );
}

#[test]
fn nur_wer_die_app_betreibt_sperrt_konten() {
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/accounts.js",
        "  function chosen({ user, params }) {\n    onlyAdmin(user);",
        "  function chosen({ params }) {",
    )
    .save();
    let report = app.look();
    let members = Audience::Members;
    assert_eq!(
        found(&report),
        [
            ("/api/accounts/:id/reset", members, true, false),
            ("/api/accounts/:user/block", members, true, false),
            ("/api/accounts/:user/unblock", members, true, false),
        ],
        "{report:?}"
    );
}

/// Der Stand von ADR-0108, wie ihn schon gebaute Produkte haben: ohne Rollen
/// `reader`, ohne Sperre.
#[test]
fn produkte_mit_gruppen_ohne_rollen_bestehen_weiter() {
    let app = product(StarterTemplate::WebLogin);
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/login-0108");
    for file in ["accounts.js", "app.js", "entries.js", "groups.js"] {
        fs::copy(old.join(file), app.root.join("server").join(file)).unwrap();
    }
    // Auch Nachrichten, Erinnerungen und Dateien gab es damals nicht.
    for file in [
        "0004_roles.sql",
        "0005_messages.sql",
        "0006_files.sql",
        "0007_reports.sql",
    ] {
        fs::remove_file(app.root.join("migrations").join(file)).unwrap();
    }
    app.save();
    let report = app.look();
    assert!(report.clear() && report.grouped, "{report:?}");
}

/// Ein Produkt nach dem Muster vor den Gruppen: Jeder Eintrag gehört einem Konto,
/// und wer die Adresse kennt, legt sich eines an.
#[test]
fn aeltere_produkte_mit_offener_anmeldung_bestehen_weiter() {
    let app = product(StarterTemplate::WebLogin);
    let entries = "CREATE TABLE entries (id TEXT PRIMARY KEY,
        user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE, title TEXT NOT NULL,
        note TEXT NOT NULL DEFAULT '', done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
        created_at TEXT NOT NULL) STRICT;";
    let store = fs::read_to_string(app.root.join("server/entries.js"))
        .unwrap()
        .replace(
            "group_id IN (SELECT group_id FROM members WHERE user_id = ?)",
            "user_id = ?",
        )
        .replace("group_id IN (SELECT group_id FROM members WHERE ${WRITERS} AND user_id = ?)", "user_id = ?")
        .replace("created_at, created_by)", "created_at)")
        .replace("(id, group_id,", "(id, user_id,")
        .replace("id, group_id, title", "id, user_id AS group_id, title")
        .replace(
            "SELECT ?, group_id, ?, ?, ?, ?, user_id FROM members WHERE ${WRITERS} AND user_id = ? AND group_id = ?",
            "SELECT ?, id, ?, ?, ?, ? FROM users WHERE id = ? AND ? IS NOT NULL",
        );
    // Erinnerungen gab es damals nicht.
    let reminders = "export const createReminders = () =>
        ({ of: () => ({ list: () => [] }), check() {} });";
    app.add("migrations/0003_entries.sql", entries)
        .add("server/entries.js", &store)
        .add("server/reminders.js", reminders)
        .change("server/config.js", "env.OPEN_SIGN_UP === \"yes\"", "true")
        .save();
    let report = app.look();
    assert!(report.clear(), "{report:?}");
    assert!(!report.grouped && !report.no_second_user);
    assert_eq!(report.open_sign_up, Some(true));
}

#[test]
fn neue_tabellen_werden_mitgeprueft() {
    let app = product(StarterTemplate::WebLogin);
    app.add(
        "migrations/0005_more.sql",
        "CREATE TABLE lists (id INTEGER PRIMARY KEY, owner_id TEXT NOT NULL REFERENCES users (id),
           kind TEXT NOT NULL CHECK (kind IN ('privat', 'geteilt')), label TEXT NOT NULL);
         CREATE TABLE points (id TEXT PRIMARY KEY, list_id INTEGER NOT NULL REFERENCES lists (id), label TEXT);
         CREATE TABLE hidden (id TEXT PRIMARY KEY, label TEXT NOT NULL);",
    )
    .change(
        "server/app.js",
        "  const close = async",
        "  app.get(\"/api/lists/:list/points\", ({ params }) =>
             db.prepare(\"SELECT * FROM points WHERE list_id = ?\").all(params.list), { open: true });
         app.get(\"/api/lists\", ({ user }) => db.prepare(\"SELECT * FROM lists WHERE owner_id = ?\").all(user.id));
         app.delete(\"/api/lists\", () => { db.exec(\"DELETE FROM points\"); });
         const close = async",
    )
    .save();
    let report = app.look();
    assert_eq!(
        found(&report),
        [
            ("/api/lists/:list/points", Audience::Everyone, false, true),
            ("/api/lists", Audience::Members, true, false),
        ],
        "{report:?}"
    );
    let untried = Doubt::Untried {
        name: "hidden".into(),
    };
    assert_eq!(report.doubts, [untried]);
    // Ein späterer Blick in eine Datenbank im Netz vergisst davon nichts.
    let asleep = Report {
        doubts: vec![Doubt::Server],
        ..Report::default()
    };
    let both = asleep.with_trial(&report);
    assert_eq!(found(&both), found(&report));
    assert_eq!(both.doubts, report.doubts);
}

/// Was fällig wird, ändert das Produkt selbst. Das darf nicht wie ein fremder Eingriff aussehen.
#[test]
fn erinnerungen_stoeren_die_probe_nicht_und_eine_luecke_darin_faellt_auf() {
    let app = product(StarterTemplate::WebLogin);
    app.change("server/app.js", "every = 30_000", "every = 20")
        .save();
    let report = app.look();
    assert!(report.clear(), "{report:?}");

    app.change(
        "server/reminders.js",
        "group_id IN (SELECT group_id FROM members WHERE user_id = ?)",
        "? IS NOT NULL",
    )
    .save();
    assert_eq!(
        found(&app.look()),
        [("/api/reminders", Audience::Members, false, true)]
    );
}

#[test]
fn luecken_bei_fotos_und_dateien_fallen_auf() {
    // Der Inhalt ist mit einer erratenen Adresse zu haben, die Liste bleibt dicht.
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/files.js",
        "const one = db.prepare(`${seen} AND files.id = ?`)",
        "const one = db.prepare(\"SELECT * FROM files WHERE ? IS NOT NULL AND id = ?\")",
    )
    .save();
    let report = app.look();
    assert_eq!(
        found(&report),
        [("/api/files/:id", Audience::Members, false, true)]
    );

    // Wer nur lesen darf, hängt etwas an und löscht es.
    let app = product(StarterTemplate::WebLogin);
    app.change("server/files.js", "${WRITABLE}", "${ALLOWED}")
        .save();
    let report = app.look();
    let readers = Audience::Readers;
    assert_eq!(
        found(&report),
        [
            ("/api/entries/:id/files", readers, true, false),
            ("/api/files/:id", readers, true, false),
        ]
    );

    // Kommt der Inhalt bei niemandem an, ist auch nichts geprüft.
    let app = product(StarterTemplate::WebLogin);
    app.change(
        "server/storage.js",
        "path.join(dataDir, \"files\")",
        "path.join(dataDir, \"anderswo\")",
    )
    .save();
    let untried = Doubt::Untried {
        name: "files".into(),
    };
    assert_eq!(app.look().doubts, [untried]);
}

#[test]
fn was_nicht_startet_gilt_nicht_als_geprueft() {
    let app = product(StarterTemplate::WebLogin);
    app.add("server/db.js", "kaputt").save();
    assert_eq!(look(&app.root), None);
    let other = product(StarterTemplate::NodeTs);
    assert_eq!(look(&other.root), None);
}

#[test]
fn online_geht_nur_mit_anmeldung_und_als_paket_fuer_den_eigenen_server() {
    let app = product(StarterTemplate::WebData);
    let blocked = prepare(&app.root, "HEAD", &SystemDirRunner).unwrap();
    assert_eq!(blocked.unwrap_err(), Obstacle::NeedsLogin);

    let app = product(StarterTemplate::WebLogin);
    fs::remove_file(app.root.join("compose.yaml")).unwrap();
    let keys =
        r#"{"keys":[{"name":"KARTEN_API_KEY","service":"Karten","purpose":"Zeigt Karten."}]}"#;
    fs::create_dir_all(app.root.join(".devwerft")).unwrap();
    fs::write(app.root.join(".devwerft/keys.json"), keys).unwrap();
    app.save();
    let site = prepare(&app.root, "HEAD", &SystemDirRunner)
        .unwrap()
        .unwrap();
    assert!(site.server && !site.needs_server && site.no_legal && site.app);
    assert!(site.survey.report.doubts.contains(&Doubt::Server));
    assert!(site.trial(&AtomicBool::new(false)).unwrap().clear());

    let folder = export(&site, app.root.parent().unwrap(), "paket").unwrap();
    for file in [
        "server/main.js",
        "public/index.html",
        "public/app-manifest.json",
        "public/app-icon-512.png",
        "design/tokens.css",
        "Dockerfile",
        "compose.yaml",
        ".dockerignore",
        "README.md",
        "E-MAILS.md",
        "ZUGANGSSCHLUESSEL.md",
    ] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    // Ein fester Name, damit die nächste Fassung dieselben Daten findet.
    let compose = fs::read_to_string(folder.join("compose.yaml")).unwrap();
    assert!(compose.contains("    environment:\n      KARTEN_API_KEY: ${KARTEN_API_KEY:-}\n"));
    assert!(compose.lines().any(|l| l.starts_with("name: ")) && !compose.contains("{{"));
    for file in ["test", ".git", ".devwerft", "AGENTS.md"] {
        assert!(!folder.join(file).exists(), "{file}");
    }
}
