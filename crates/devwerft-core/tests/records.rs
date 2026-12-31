//! Einträge eines Produkts ansehen und berichtigen (ADR-0134), mit echten Datenbanken.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use devwerft_core::vault::table::{Kind, PAGE, Query, Records, Safety, TableError, Target};
use devwerft_core::vault::{Vault, now};
use rusqlite::Connection;
use tempfile::TempDir;

const SCHEMA: &str = "
    CREATE TABLE _migrations (name TEXT PRIMARY KEY, checksum TEXT, applied_at TEXT);
    INSERT INTO _migrations VALUES ('0002_groups.sql', 'x', '');
    CREATE TABLE users (id TEXT PRIMARY KEY, email TEXT, password_hash TEXT) STRICT;
    CREATE TABLE groups (id TEXT PRIMARY KEY, name TEXT NOT NULL) STRICT;
    CREATE TABLE lists (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE) STRICT;
    CREATE TABLE entries (
      id TEXT PRIMARY KEY,
      group_id TEXT REFERENCES groups (id) ON DELETE CASCADE,
      list_id TEXT REFERENCES lists (id) ON DELETE CASCADE,
      title TEXT NOT NULL CHECK (length(title) < 40),
      size TEXT NOT NULL DEFAULT 'klein' CHECK (size IN ('klein', 'groß')),
      amount INTEGER,
      price REAL,
      done INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
      due_date TEXT,
      picture BLOB,
      share_token TEXT
    ) STRICT;
    INSERT INTO users VALUES ('u', 'a@example.de', 'geheim-hash');
    INSERT INTO groups VALUES ('g', 'Familie');
    INSERT INTO lists VALUES ('l1', 'Einkauf'), ('l2', 'Garten');
    INSERT INTO entries VALUES
      ('e1', 'g', 'l1', 'Äpfel', 'klein', 3, 1.5, 0, '2026-12-31', NULL, 'geheim-token'),
      ('e2', 'g', 'l1', 'Milch', 'groß', NULL, NULL, 1, NULL, x'010203', NULL),
      ('e3', 'g', 'l2', 'Zange', 'klein', 1, 20, 0, NULL, NULL, NULL);";

struct World {
    _dir: TempDir,
    root: PathBuf,
    vault: Vault,
    safety: Safety,
}

impl World {
    fn with(schema: &str) -> Self {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("projekt");
        for (file, text) in [
            (".devwerft/project.json", r#"{"starter":"web-login"}"#),
            ("server/main.js", ""),
            ("server/db.js", ""),
        ] {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        fs::create_dir_all(root.join("data")).unwrap();
        let world = Self {
            vault: Vault::new(&dir.path().join("kopien"), &root),
            root,
            safety: Safety::default(),
            _dir: dir,
        };
        let db = world.db();
        db.execute_batch("PRAGMA journal_mode = WAL").unwrap();
        db.execute_batch(schema).unwrap();
        world
    }

    fn new() -> Self {
        Self::with(SCHEMA)
    }

    fn db(&self) -> Connection {
        Connection::open(self.root.join("data/app.sqlite")).unwrap()
    }

    fn records(&self) -> Records {
        Records::of(&self.root).unwrap()
    }

    fn titles(&self, query: Query) -> Vec<String> {
        let table = if query.table.is_empty() {
            "entries".to_string()
        } else {
            query.table.clone()
        };
        let tables = self.records().tables().unwrap();
        let columns = &tables.iter().find(|t| t.name == table).unwrap().columns;
        let at = columns.iter().position(|c| c.name == "title").unwrap();
        let page = self.records().page(&Query { table, ..query }).unwrap();
        page.lines
            .into_iter()
            .map(|l| l.cells[at].text.clone().unwrap())
            .collect()
    }

    fn target(&self, table: &str, search: &str) -> Target {
        let query = Query {
            table: table.into(),
            search: search.into(),
            ..Query::default()
        };
        let id = self.records().page(&query).unwrap().lines[0].id.clone();
        let entry = self.records().entry(table, &id.unwrap()).unwrap();
        Target {
            table: table.into(),
            id: entry.id,
            seal: entry.seal,
        }
    }

    fn change(&self, target: &Target, values: &[(&str, Option<&str>)]) -> Result<(), TableError> {
        let values: BTreeMap<_, _> = values
            .iter()
            .map(|(k, v)| (k.to_string(), v.map(str::to_string)))
            .collect();
        self.records()
            .change(target, &values, &self.safety, &self.vault)
    }

    fn one<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.db().query_row(sql, [], |r| r.get(0)).unwrap()
    }
}

#[test]
fn zeigt_eintraege_mit_namen_statt_kennungen_und_ohne_geheimes() {
    let w = World::new();
    let tables = w.records().tables().unwrap();
    let names: Vec<_> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["entries", "lists"], "Konten und Gruppen fehlen");

    let entries = &tables[0];
    assert_eq!((entries.entries, entries.hidden), (3, 1));
    let kind = |name: &str| entries.columns.iter().find(|c| c.name == name).unwrap();
    assert_eq!(kind("id").kind, Kind::Key);
    assert_eq!(kind("group_id").kind, Kind::Link);
    assert_eq!(kind("size").choices, ["klein", "groß"]);
    assert_eq!(kind("done").kind, Kind::Flag);
    assert_eq!(kind("amount").kind, Kind::Number);
    assert!(kind("title").required && !kind("price").required);
    assert!(!kind("list_id").editable && kind("title").editable);

    let query = Query {
        table: "entries".into(),
        ..Query::default()
    };
    let page = w.records().page(&query).unwrap();
    assert_eq!(page.total, 3);
    let shown = serde_json::to_string(&(&tables, &page)).unwrap();
    let whole = w.records().entry("entries", "1").unwrap();
    let shown = shown + &serde_json::to_string(&whole).unwrap();
    assert!(shown.contains("Familie") && shown.contains("Einkauf"));
    assert!(!shown.contains("geheim") && !shown.contains("share_token"));
    let picture = page.lines[1].cells.iter().find_map(|c| c.bytes);
    assert_eq!(picture, Some(3));

    for hidden in ["users", "groups", "_migrations", "sqlite_schema", "x\"; --"] {
        let query = Query {
            table: hidden.into(),
            ..Query::default()
        };
        assert!(matches!(w.records().page(&query), Err(TableError::Unknown)));
        assert!(matches!(
            w.records().entry(hidden, "1"),
            Err(TableError::Unknown)
        ));
    }
    let query = Query {
        table: "entries".into(),
        sort: Some("share_token".into()),
        ..Query::default()
    };
    assert!(
        w.records().page(&query).is_err(),
        "auch nicht zum Sortieren"
    );
}

#[test]
fn sucht_und_sortiert_wie_ein_mensch() {
    let w = World::new();
    let search = |text: &str| {
        w.titles(Query {
            search: text.into(),
            ..Query::default()
        })
    };
    assert_eq!(search(""), ["Zange", "Milch", "Äpfel"], "Neueste zuerst");
    assert_eq!(search("äPF"), ["Äpfel"]);
    assert_eq!(search(" garten "), ["Zange"], "über den Namen der Liste");
    assert!(search("geheim").is_empty() && search("%").is_empty());

    let sort = |by: &str, descending| {
        w.titles(Query {
            sort: Some(by.into()),
            descending,
            ..Query::default()
        })
    };
    assert_eq!(sort("title", false), ["Äpfel", "Milch", "Zange"]);
    assert_eq!(sort("title", true), ["Zange", "Milch", "Äpfel"]);
    assert_eq!(sort("amount", true), ["Äpfel", "Zange", "Milch"]);
    assert_eq!(sort("amount", false), ["Zange", "Äpfel", "Milch"]);
    assert_eq!(sort("list_id", false).last().unwrap(), "Zange");
}

#[test]
fn berichtigt_im_laufenden_produkt_und_hebt_vorher_eine_kopie_auf() {
    let w = World::new();
    // Das Produkt hat die Datenbank offen.
    let product = w.db();
    let _: i64 = product
        .query_row("SELECT count(*) FROM entries", [], |r| r.get(0))
        .unwrap();

    let target = w.target("entries", "Äpfel");
    w.change(
        &target,
        &[
            ("title", Some("Birnen")),
            ("amount", Some("12")),
            ("price", Some("2.25")),
            ("size", Some("groß")),
            ("done", Some("1")),
            ("due_date", Some("2027-01-02")),
        ],
    )
    .unwrap();
    let seen: String = product
        .query_row(
            "SELECT title || amount || price || size || done || due_date || share_token
             FROM entries WHERE id = 'e1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(seen, "Birnen122.25groß12027-01-02geheim-token");

    let copies = w.vault.list();
    assert_eq!(copies.len(), 1);
    let back = w.root.join("alt");
    w.vault.lay_out(&copies[0].id, &back).unwrap();
    let old: String = Connection::open(back.join("app.sqlite"))
        .unwrap()
        .query_row("SELECT title FROM entries WHERE id = 'e1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(old, "Äpfel");

    // Weitere Änderungen kurz danach verdrängen keine früheren Kopien.
    w.change(&w.target("entries", "Milch"), &[("amount", Some("2"))])
        .unwrap();
    w.change(&w.target("entries", "Milch"), &[("amount", Some(""))])
        .unwrap();
    assert_eq!(
        w.one::<Option<i64>>("SELECT amount FROM entries WHERE id = 'e2'"),
        None
    );
    assert_eq!(w.vault.list().len(), 1);
    // Kam inzwischen eine andere Kopie dazu, entsteht wieder eine eigene.
    w.vault.keep(&w.root.join("data")).unwrap();
    w.change(&w.target("entries", "Milch"), &[("amount", Some("4"))])
        .unwrap();
    w.change(&w.target("entries", "Milch"), &[("amount", Some("5"))])
        .unwrap();
    assert_eq!(w.vault.list().len(), 2);
}

#[test]
fn die_regeln_der_datenbank_gelten() {
    let w = World::new();
    w.db()
        .execute_batch(
            "CREATE TRIGGER fest BEFORE UPDATE ON entries WHEN new.title = 'Nein'
             BEGIN SELECT RAISE(ABORT, 'So nicht'); END",
        )
        .unwrap();
    let target = w.target("entries", "Äpfel");
    let refused = |column: &str, value: Option<&str>| {
        let err = w.change(&target, &[(column, value)]).unwrap_err();
        assert!(!err.to_string().is_empty());
        err
    };
    use TableError::*;
    let long = "x".repeat(50);
    assert!(matches!(refused("title", None), Empty));
    assert!(matches!(refused("title", Some(&long)), Check));
    assert!(matches!(refused("size", Some("riesig")), Check));
    assert!(matches!(refused("done", Some("2")), Check));
    assert!(matches!(refused("amount", Some("viel")), Number));
    assert!(matches!(refused("due_date", Some("31.12.2026")), Date));
    assert!(matches!(refused("title", Some("Nein")), Refused(m) if m.contains("So nicht")));
    for fixed in ["id", "group_id"] {
        assert!(matches!(refused(fixed, Some("x")), Fixed));
    }
    assert!(matches!(refused("share_token", Some("x")), Unknown));
    assert!(matches!(refused("gibtsnicht", Some("x")), Unknown));
    let twice = w.change(&w.target("lists", "Garten"), &[("name", Some("Einkauf"))]);
    assert!(matches!(twice, Err(Twice)));
    let blob = w.change(&w.target("entries", "Milch"), &[("picture", Some("x"))]);
    assert!(matches!(blob, Err(Fixed)));
    let left: String = w.one("SELECT group_concat(title || size || done) FROM entries");
    assert_eq!(left, "Äpfelklein0,Milchgroß1,Zangeklein0");
}

#[test]
fn ueberschreibt_nie_was_sich_inzwischen_geaendert_hat() {
    let w = World::new();
    let target = w.target("entries", "Zange");
    // Auch an einer Stelle, die niemand sieht.
    w.db()
        .execute("UPDATE entries SET share_token = 'neu' WHERE id = 'e3'", [])
        .unwrap();
    let stale = w.change(&target, &[("title", Some("Hammer"))]);
    assert!(matches!(stale, Err(TableError::Stale)));
    // Die Zeilennummer gehört jetzt einem anderen Eintrag.
    w.db()
        .execute_batch(
            "DELETE FROM entries WHERE id = 'e3';
             INSERT INTO entries (id, title) VALUES ('e4', 'Säge')",
        )
        .unwrap();
    let other = w.records().delete(&target, &w.safety, &w.vault);
    assert!(matches!(other, Err(TableError::Stale)));
    w.db()
        .execute("DELETE FROM entries WHERE id = 'e4'", [])
        .unwrap();
    assert!(matches!(
        w.change(&target, &[("title", Some("Hammer"))]),
        Err(TableError::Gone)
    ));
    assert!(w.vault.list().is_empty(), "ohne Änderung keine Kopie");
}

#[test]
fn loeschen_nennt_vorher_was_mitgeht() {
    let w = World::new();
    let target = w.target("lists", "Einkauf");
    let attached = w.records().attached(&target).unwrap();
    assert_eq!(attached, BTreeMap::from([("entries".into(), 2)]));
    assert_eq!(w.one::<i64>("SELECT count(*) FROM entries"), 3);
    assert!(w.vault.list().is_empty());

    w.records().delete(&target, &w.safety, &w.vault).unwrap();
    assert_eq!(now(&w.root.join("data")).unwrap().entries, Some(2));
    assert_eq!(w.vault.list()[0].entries, Some(5));
    let single = w.target("entries", "Zange");
    assert!(w.records().attached(&single).unwrap().is_empty());
}

#[test]
fn verweise_ohne_mitloeschen_halten_den_eintrag_fest() {
    let w = World::with(
        "CREATE TABLE rooms (id INTEGER PRIMARY KEY, name TEXT);
         CREATE TABLE plants (id INTEGER PRIMARY KEY, room INTEGER REFERENCES rooms, title TEXT);
         INSERT INTO rooms VALUES (1, 'Küche');
         INSERT INTO plants VALUES (1, 1, 'Farn');",
    );
    let target = w.target("rooms", "Küche");
    assert!(matches!(
        w.records().delete(&target, &w.safety, &w.vault),
        Err(TableError::Linked)
    ));
    assert_eq!(w.one::<i64>("SELECT count(*) FROM rooms"), 1);
    let entry = w.records().entry("plants", "1").unwrap();
    assert_eq!(entry.cells[1].label.as_deref(), Some("Küche"));
}

#[test]
fn kommt_mit_ungewoehnlichen_tabellen_zurecht() {
    let w = World::with(
        "CREATE TABLE \"mein \"\"Ding\"\"\" (rowid TEXT, \"a b\" , wert NUMERIC, doppelt AS (wert * 2));
         INSERT INTO \"mein \"\"Ding\"\"\" VALUES ('r', 7, 'alt');
         CREATE TABLE feste (code TEXT PRIMARY KEY, title TEXT) WITHOUT ROWID;
         INSERT INTO feste VALUES ('A', 'eins');
         PRAGMA foreign_keys = OFF;
         CREATE TABLE verwaist (id INTEGER PRIMARY KEY, weg TEXT REFERENCES gibtsnicht (id));
         INSERT INTO verwaist VALUES (1, 'x');
         CREATE TABLE leer (geheim_token TEXT);
         INSERT INTO leer VALUES ('x');
         CREATE TABLE lang (text TEXT);",
    );
    w.db()
        .execute("INSERT INTO lang VALUES (?1)", ["ä".repeat(100_001)])
        .unwrap();
    for table in w.records().tables().unwrap() {
        let mut query = Query {
            table: table.name.clone(),
            ..Query::default()
        };
        assert_eq!(w.records().page(&query).unwrap().total, 1, "{}", table.name);
        query.search = "nirgends".into();
        assert_eq!(w.records().page(&query).unwrap().total, 0, "{}", table.name);
        assert_eq!(table.editable, table.name != "feste");
    }
    let odd = "mein \"Ding\"";
    w.change(
        &w.target(odd, "7"),
        &[("a b", Some("8")), ("wert", Some("2.5"))],
    )
    .unwrap();
    let sum: f64 = w.one("SELECT \"a b\" + doppelt FROM \"mein \"\"Ding\"\"\"");
    assert!((sum - 13.0).abs() < f64::EPSILON);
    let computed = w.change(&w.target(odd, "8"), &[("doppelt", Some("1"))]);
    assert!(matches!(computed, Err(TableError::Fixed)));
    let long = w.target("lang", "ä");
    assert!(w.records().entry("lang", &long.id).unwrap().cells[0].cut);
    assert!(matches!(
        w.change(&long, &[("text", Some("kurz"))]),
        Err(TableError::Fixed)
    ));
}

#[test]
fn nur_echte_datenbanken_aus_den_bausteinen() {
    let w = World::new();
    assert!(Records::of(w.root.parent().unwrap()).is_none());
    #[cfg(unix)]
    {
        fs::rename(w.root.join("data"), w.root.join("anderswo")).unwrap();
        std::os::unix::fs::symlink(w.root.join("anderswo"), w.root.join("data")).unwrap();
        assert!(Records::of(&w.root).is_none());
    }
}

#[test]
fn hunderttausend_eintraege_bleiben_bedienbar() {
    let w = World::new();
    w.db()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100000)
             INSERT INTO entries (id, group_id, list_id, title, amount)
             SELECT 'n' || i, 'g', 'l1', 'Eintrag ' || i, i FROM n",
        )
        .unwrap();
    let query = Query {
        table: "entries".into(),
        search: "eintrag 9".into(),
        sort: Some("title".into()),
        descending: true,
        from: 11_000,
    };
    let since = Instant::now();
    let page = w.records().page(&query).unwrap();
    let took = since.elapsed();
    assert_eq!(page.total, 11_111);
    assert_eq!(page.lines.len(), PAGE as usize);
    // Großzügig für langsame Rechner in der CI und ohne Optimierung.
    assert!(took < Duration::from_secs(10), "{took:?}");
    eprintln!("Suche und Sortierung: {took:?}");
    let last = w.target("entries", "Eintrag 77777");
    w.change(&last, &[("title", Some("Gefunden"))]).unwrap();
    assert_eq!(
        w.titles(Query {
            search: "gefunden".into(),
            ..Query::default()
        }),
        ["Gefunden"]
    );
}
