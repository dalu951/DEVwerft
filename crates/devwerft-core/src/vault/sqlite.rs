//! Der Umgang mit der Datenbank eines Produkts. Hier wird nur gelesen und kopiert.
//! Einzelne Einträge ändert `table`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, ErrorCode, OpenFlags};

use super::{Migrations, VaultError};

const PATIENCE: Duration = Duration::from_secs(15);
/// Tabellen, die nichts enthalten, was jemand eingetragen hat.
const NOT_ENTRIES: [&str; 4] = ["users", "accounts", "sessions", "logins"];
/// Dasselbe für die Gruppen aus dem Baustein „Anmeldung“ (ADR-0108). In anderen
/// Produkten kann hinter diesen Namen ein echter Eintrag stehen, etwa im Verein.
const GROUP_TABLES: [&str; 4] = ["groups", "members", "invitations", "password_resets"];
const GROUP_MIGRATION: &str = "0002_groups.sql";
/// Und für Erinnerungen und Nachrichten (ADR-0140).
const MAIL_TABLES: [&str; 3] = ["reminders", "messages", "mail_consents"];
const MAIL_MIGRATION: &str = "0005_messages.sql";
/// Fotos und Dateien gehören zu einem Eintrag und zählen nicht extra (ADR-0153).
const FILES_TABLE: &str = "files";
/// Daran ist die Tabelle des Bausteins zu erkennen, in „Daten“ wie in „Anmeldung“.
const FILES_MARK: &str = "_files_gone";

/// Was in einer Datenbank steht.
pub(super) struct Found {
    pub entries: u64,
    pub migrations: Option<Migrations>,
}

fn open_nofollow(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    options.open(path)
}

fn has_symlink_parent(file: &Path) -> bool {
    file.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .is_some_and(|dir| {
            dir.symlink_metadata()
                .is_ok_and(|meta| meta.file_type().is_symlink())
        })
}

/// Prüft, dass weder die Datei noch ihr unmittelbarer Ordner ein Verweis ist.
/// Erst danach wird der Ordnerpfad für SQLite aufgelöst (unter macOS ist etwa `/var` ein Verweis).
pub(super) fn checked_file(file: &Path) -> Result<PathBuf, VaultError> {
    let meta = std::fs::symlink_metadata(file)?;
    if meta.file_type().is_symlink() {
        return Err(VaultError::Link);
    }
    if !meta.is_file() {
        return Err(VaultError::Io(std::io::Error::other(
            "Datenbank ist keine normale Datei.",
        )));
    }
    match (file.parent(), file.file_name()) {
        (Some(dir), Some(name)) if !dir.as_os_str().is_empty() => {
            let dir_meta = std::fs::symlink_metadata(dir)?;
            if dir_meta.file_type().is_symlink() {
                return Err(VaultError::Link);
            }
            if !dir_meta.is_dir() {
                return Err(VaultError::Io(std::io::Error::other(
                    "Der Ordner der Datenbank fehlt.",
                )));
            }
            Ok(dir.canonicalize()?.join(name))
        }
        _ => Ok(file.to_path_buf()),
    }
}

pub(super) fn is_database(file: &Path) -> bool {
    let mut start = [0u8; 16];
    !has_symlink_parent(file)
        && file.symlink_metadata().is_ok_and(|m| m.is_file())
        && open_nofollow(file).is_ok_and(|mut f| f.read_exact(&mut start).is_ok())
        && &start == b"SQLite format 3\0"
}

pub(super) fn open(file: &Path, write: bool) -> Result<Connection, VaultError> {
    // SQLite soll keinem Verweis folgen, auch nicht dem Ordner unmittelbar darüber.
    let real = checked_file(file)?;
    let mode = if write {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(
        real,
        mode | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    // Eine Datenbank aus fremder Hand darf beim Lesen nichts auslösen.
    db.execute_batch("PRAGMA trusted_schema = OFF")?;
    Ok(db)
}

/// Kopiert eine Datenbank samt allem, was noch in ihrer Nebendatei steht.
pub(super) fn copy(from: &Path, to: &Path) -> Result<(), VaultError> {
    if to
        .symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_symlink())
        || has_symlink_parent(to)
    {
        return Err(VaultError::Link);
    }
    let dest_path = match (to.parent(), to.file_name()) {
        (Some(dir), Some(name)) if !dir.as_os_str().is_empty() => dir.canonicalize()?.join(name),
        _ => to.to_path_buf(),
    };
    let source = open(from, false)?;
    let mut dest = Connection::open_with_flags(
        dest_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    {
        let backup = Backup::new(&source, &mut dest)?;
        let since = Instant::now();
        // In einem Zug, damit Schreibzugriffe die Kopie nicht neu beginnen lassen.
        while !matches!(backup.step(-1)?, StepResult::Done) {
            if since.elapsed() > PATIENCE {
                return Err(VaultError::Busy);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // Danach ist die Kopie eine einzige Datei ohne Nebendateien.
    dest.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
    dest.close().map_err(|(_, err)| err)?;
    Ok(())
}

pub(super) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(super) fn counts(db: &Connection) -> rusqlite::Result<BTreeMap<String, u64>> {
    let mut list = db.prepare("SELECT name, type FROM pragma_table_list WHERE schema = 'main'")?;
    let names = list
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    names
        .into_iter()
        .filter(|(name, kind)| kind == "table" && !name.starts_with("sqlite_"))
        .map(|(name, _)| {
            let sql = format!("SELECT count(*) FROM {}", quote(&name));
            let count: i64 = db.query_row(&sql, [], |row| row.get(0))?;
            Ok((name, count.unsigned_abs()))
        })
        .collect()
}

/// Wie viele Zeilen jede Tabelle hat. `None`, wenn sie sich nicht lesen lässt.
pub(crate) fn tables(file: &Path) -> Option<BTreeMap<String, u64>> {
    counts(&open(file, false).ok()?).ok()
}

fn migrations(db: &Connection, tables: &BTreeMap<String, u64>) -> Option<Migrations> {
    if !tables.contains_key("_migrations") {
        return None;
    }
    let mut rows = db.prepare("SELECT name, checksum FROM _migrations").ok()?;
    rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .ok()?
        .collect::<rusqlite::Result<Migrations>>()
        .ok()
}

/// Tabellen, die niemand selbst ausgefüllt hat: Verwaltung, Konten, Anmeldungen.
pub(super) fn technical(db: &Connection, tables: &BTreeMap<String, u64>) -> BTreeSet<String> {
    beside(tables, &migrations(db, tables).unwrap_or_default())
}

/// Wie viele Einträge das sind, wenn nur Tabellen und Umstellungen bekannt sind.
pub(crate) fn entries(tables: &BTreeMap<String, u64>, ran: &Migrations) -> u64 {
    let beside = beside(tables, ran);
    let own = tables.iter().filter(|(name, _)| !beside.contains(*name));
    own.map(|(_, count)| count).sum()
}

fn beside(tables: &BTreeMap<String, u64>, ran: &Migrations) -> BTreeSet<String> {
    let grouped = ran.contains_key(GROUP_MIGRATION);
    let mails = ran.contains_key(MAIL_MIGRATION);
    let stored = tables.contains_key(FILES_MARK);
    tables
        .keys()
        .filter(|name| {
            name.starts_with('_')
                || NOT_ENTRIES.contains(&name.as_str())
                || (grouped && GROUP_TABLES.contains(&name.as_str()))
                || (stored && name.as_str() == FILES_TABLE)
                || (mails && MAIL_TABLES.contains(&name.as_str()))
        })
        .cloned()
        .collect()
}

pub(super) fn look(file: &Path) -> Option<Found> {
    let db = open(file, false).ok()?;
    let tables = counts(&db).ok()?;
    let migrations = migrations(&db, &tables);
    Some(Found {
        entries: entries(&tables, &migrations.clone().unwrap_or_default()),
        migrations,
    })
}

/// Hat noch jemand die Datenbank offen, etwa das laufende Produkt? Nur wer
/// allein ist, kann das Verfahren zum Schreiben umstellen. Das Produkt stellt
/// es beim nächsten Start selbst wieder um.
pub fn in_use(file: &Path) -> bool {
    if !is_database(file) {
        return false;
    }
    let Ok(db) = open(file, true) else {
        return false;
    };
    let busy = |err: &rusqlite::Error| {
        matches!(
            err.sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
        )
    };
    let alone = db
        .busy_timeout(Duration::from_millis(500))
        .and_then(|()| {
            db.query_row("PRAGMA journal_mode = DELETE", [], |row| {
                row.get::<_, String>(0)
            })
        })
        .and_then(|mode| {
            db.execute_batch("BEGIN EXCLUSIVE; ROLLBACK")?;
            Ok(mode == "delete")
        });
    match alone {
        Ok(alone) => !alone,
        Err(err) => busy(&err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nachrichten_zaehlen_nur_im_baustein_nicht_als_eintraege() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE _migrations (name TEXT, checksum TEXT);
             CREATE TABLE messages (id TEXT); CREATE TABLE entries (id TEXT);",
        )
        .unwrap();
        let own = |db: &Connection| technical(db, &counts(db).unwrap());
        assert!(!own(&db).contains("messages"));
        db.execute("INSERT INTO _migrations VALUES (?1, 'x')", [MAIL_MIGRATION])
            .unwrap();
        assert!(own(&db).contains("messages") && !own(&db).contains("entries"));
    }

    #[test]
    fn dateien_zaehlen_nur_im_baustein_nicht_als_eintraege() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE files (id TEXT)").unwrap();
        let own = |db: &Connection| technical(db, &counts(db).unwrap());
        assert!(!own(&db).contains("files"));
        db.execute_batch("CREATE TABLE _files_gone (id TEXT)")
            .unwrap();
        assert!(own(&db).contains("files"));
    }

    #[cfg(unix)]
    #[test]
    fn verweigert_verweis_auf_datenbank_und_ordner() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("echt");
        std::fs::create_dir_all(&real_dir).unwrap();
        let db_path = real_dir.join("app.sqlite");
        Connection::open(&db_path)
            .unwrap()
            .execute_batch("CREATE TABLE t (x INT)")
            .unwrap();

        let file_link = real_dir.join("link.sqlite");
        std::os::unix::fs::symlink(&db_path, &file_link).unwrap();
        assert!(matches!(open(&file_link, false), Err(VaultError::Link)));
        assert!(!is_database(&file_link));

        let dir_link = dir.path().join("verlinkt");
        std::os::unix::fs::symlink(&real_dir, &dir_link).unwrap();
        assert!(matches!(
            open(&dir_link.join("app.sqlite"), false),
            Err(VaultError::Link)
        ));
        assert!(!is_database(&dir_link.join("app.sqlite")));
    }
}
