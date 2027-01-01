//! Datenkopien der Produkte (ADR-0069), mit echten Datenbanken.

use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::vault::{Vault, VaultError, in_use, now};
use rusqlite::Connection;
use tempfile::TempDir;

struct World {
    _dir: TempDir,
    data: PathBuf,
    vault: Vault,
    folder: PathBuf,
}

fn world() -> World {
    let dir = TempDir::new().unwrap();
    let project = dir.path().join("projekt");
    let data = project.join("data");
    fs::create_dir_all(&data).unwrap();
    let folder = dir.path().join("kopien");
    World {
        vault: Vault::new(&folder, &project),
        folder,
        data,
        _dir: dir,
    }
}

/// Eine Datenbank wie die der Bausteine, die offen bleibt.
fn database(data: &Path, migrations: &[&str]) -> Connection {
    let db = Connection::open(data.join("app.sqlite")).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS _migrations (name TEXT PRIMARY KEY, checksum TEXT, applied_at TEXT);
         CREATE TABLE IF NOT EXISTS users (id TEXT);
         CREATE TABLE IF NOT EXISTS entries (title TEXT);",
    )
    .unwrap();
    for name in migrations {
        db.execute("INSERT INTO _migrations VALUES (?1, 'x', '')", [name])
            .unwrap();
    }
    db
}

fn add(db: &Connection, title: &str) {
    db.execute("INSERT INTO entries VALUES (?1)", [title])
        .unwrap();
}

#[test]
fn kopiert_ein_laufendes_produkt_vollstaendig_und_nur_bei_aenderungen() {
    let w = world();
    assert!(w.vault.keep(&w.data).unwrap().is_none());
    assert!(now(&w.data).is_none());

    let db = database(&w.data, &["1.sql"]);
    db.execute("INSERT INTO users VALUES ('u')", []).unwrap();
    add(&db, "Milch");
    fs::create_dir_all(w.data.join("bilder")).unwrap();
    fs::write(w.data.join("bilder/a.png"), "bild").unwrap();
    fs::create_dir_all(w.data.join("backups")).unwrap();
    fs::write(w.data.join("backups/alt.sqlite"), "alt").unwrap();

    let first = w.vault.keep(&w.data).unwrap().unwrap();
    assert_eq!(first.entries, Some(1), "Konten zählen nicht als Einträge");
    assert!(first.migrations.as_ref().unwrap().contains_key("1.sql"));
    assert_eq!(w.vault.keep(&w.data).unwrap().unwrap(), first);
    assert_eq!(w.vault.list().len(), 1);

    add(&db, "Brot");
    let second = w.vault.keep(&w.data).unwrap().unwrap();
    assert_eq!(second.entries, Some(2));
    assert_eq!(w.vault.list(), [second, first.clone()]);

    let dest = w.folder.join("ausgelegt");
    w.vault.lay_out(&first.id, &dest).unwrap();
    assert_eq!(now(&dest).unwrap().entries, Some(1));
    assert_eq!(
        fs::read_to_string(dest.join("bilder/a.png")).unwrap(),
        "bild"
    );
    assert!(!dest.join("backups").exists());
    assert!(!dest.join("app.sqlite-wal").exists());
}

#[test]
fn merkt_ob_das_produkt_noch_laeuft() {
    let w = world();
    let file = w.data.join("app.sqlite");
    assert!(!in_use(&file));
    let db = database(&w.data, &[]);
    add(&db, "Milch");
    assert!(in_use(&file));
    drop(db);
    assert!(!in_use(&file));
    assert_eq!(now(&w.data).unwrap().entries, Some(1));
}

#[cfg(unix)]
#[test]
fn folgt_keinen_verweisen_aus_dem_projekt() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let w = world();
    let secret = w.folder.with_file_name("geheim");
    fs::create_dir_all(&secret).unwrap();
    fs::write(secret.join("id_rsa"), "GEHEIM").unwrap();
    let foreign = database(&secret, &[]);
    add(&foreign, "fremd");
    drop(foreign);

    fs::write(w.data.join("eigen.txt"), "ja").unwrap();
    symlink(secret.join("id_rsa"), w.data.join("schluessel")).unwrap();
    symlink(&secret, w.data.join("ordner")).unwrap();
    symlink(secret.join("app.sqlite"), w.data.join("app.sqlite")).unwrap();
    let copy = w.vault.keep(&w.data).unwrap().unwrap();
    assert_eq!((copy.bytes, copy.entries), (2, None));
    let dest = w.folder.join("ausgelegt");
    w.vault.lay_out(&copy.id, &dest).unwrap();
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
    let mode = fs::metadata(&dest).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "nur für den eigenen Benutzer");

    fs::remove_dir_all(&w.data).unwrap();
    symlink(&secret, &w.data).unwrap();
    assert!(matches!(w.vault.keep(&w.data), Err(VaultError::Link)));
    assert!(now(&w.data).is_none());
}

#[test]
fn alte_kopien_gehen_nur_wenn_es_neuere_derselben_form_gibt() {
    let w = world();
    let db = database(&w.data, &["1.sql"]);
    let oldest = w.vault.keep(&w.data).unwrap().unwrap();
    db.execute("INSERT INTO _migrations VALUES ('2.sql', 'x', '')", [])
        .unwrap();
    for i in 0..32 {
        add(&db, &i.to_string());
        w.vault.keep(&w.data).unwrap();
    }
    let copies = w.vault.list();
    assert_eq!(copies.len(), 30);
    assert_eq!(copies.last(), Some(&oldest));
    assert_eq!(copies[0].entries, Some(32));
}

#[test]
fn unbekannte_kennungen_fuehren_nirgendwohin() {
    let w = world();
    fs::write(w.data.join("a"), "a").unwrap();
    w.vault.keep(&w.data).unwrap();
    for id in ["", "..", "../../projekt", "123"] {
        let dest = w.folder.join("ausgelegt");
        assert!(matches!(
            w.vault.lay_out(id, &dest),
            Err(VaultError::Missing)
        ));
        assert!(!dest.exists());
    }
}

#[test]
fn festgehaltene_kopien_bleiben_beim_aufraeumen() {
    let w = world();
    let db = database(&w.data, &["1.sql"]);
    let party = w.vault.keep(&w.data).unwrap().unwrap();
    w.vault.hold(&[&party.id, "gibt-es-nicht"]).unwrap();
    let fill = |from: i32| {
        for i in from..from + 32 {
            add(&db, &i.to_string());
            w.vault.keep(&w.data).unwrap();
        }
    };
    fill(0);
    let copies = w.vault.list();
    assert_eq!(copies.len(), 31, "Festgehaltenes nimmt keinen Platz weg");
    assert_eq!(
        copies.last().map(|c| (&c.id, c.held)),
        Some((&party.id, true))
    );

    w.vault.hold(&[]).unwrap();
    fill(100);
    let copies = w.vault.list();
    assert_eq!(copies.len(), 30);
    assert!(copies.iter().all(|c| c.id != party.id && !c.held));
}

#[test]
fn platz_schaffen_laesst_gemerktes_neues_und_einzigartiges() {
    let w = world();
    let mut ids = Vec::new();
    let old = database(&w.data, &["1.sql"]);
    add(&old, "alte Form");
    ids.push(w.vault.keep(&w.data).unwrap().unwrap().id);
    let db = database(&w.data, &["2.sql"]);
    for n in 0..6 {
        add(&db, &format!("Eintrag {n}"));
        ids.push(w.vault.keep(&w.data).unwrap().unwrap().id);
    }
    w.vault.hold(&[&ids[1]]).unwrap();
    let spare: Vec<String> = w.vault.spare().into_iter().map(|c| c.id).collect();
    assert_eq!(spare, [&*ids[3], &*ids[2]]);
    assert!(w.vault.thin().unwrap() > 0);
    let left: Vec<String> = w.vault.list().into_iter().map(|c| c.id).collect();
    assert_eq!(left, [&*ids[6], &*ids[5], &*ids[4], &*ids[1], &*ids[0]]);
    assert!(w.vault.spare().is_empty());
    // Was bleibt, lässt sich weiter zurückholen.
    let dest = w.folder.join("ausgelegt");
    w.vault.lay_out(&ids[1], &dest).unwrap();
    assert_eq!(now(&dest).unwrap().entries, Some(2));
}

#[test]
fn kopien_vom_server_stehen_fuer_sich_und_behalten_ihre_zeit() {
    let w = world();
    let db = database(&w.data, &["0001_entries.sql"]);
    add(&db, "Milch");
    let server = Vault::of_server(&w.folder, w.data.parent().unwrap());
    w.vault.keep(&w.data).unwrap().unwrap();
    let first = server.take_in(&w.data, 1_000).unwrap().unwrap();
    assert_eq!((first.at, first.entries), (1_000, Some(1)));
    // Unverändert: dieselbe Kopie, aber der Tag darauf ist belegt.
    let again = server.take_in(&w.data, 2_000).unwrap().unwrap();
    assert_eq!((again.id, again.at), (first.id, 2_000));
    assert_eq!(server.list().len(), 1);
    assert_eq!(server.list()[0].at, 2_000);
    server.clear().unwrap();
    assert!(server.list().is_empty());
    assert_eq!(w.vault.list().len(), 1);
}
