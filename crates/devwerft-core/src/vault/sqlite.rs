//! Der Umgang mit der Datenbank eines Produkts. Gelesen und kopiert wird nur;
//! SQL aus dem Projekt führt DEVwerft hier nie aus.

use std::collections::BTreeMap;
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

/// Was in einer Datenbank steht.
pub(super) struct Found {
    pub entries: u64,
    pub migrations: Option<Migrations>,
}

pub(super) fn is_database(file: &Path) -> bool {
    let mut start = [0u8; 16];
    file.symlink_metadata().is_ok_and(|m| m.is_file())
        && File::open(file).is_ok_and(|mut f| f.read_exact(&mut start).is_ok())
        && &start == b"SQLite format 3\0"
}

fn open(file: &Path, write: bool) -> Result<Connection, VaultError> {
    // SQLite soll keinem Verweis folgen, auch nicht dem Ordner darüber.
    let real: PathBuf = match (file.parent(), file.file_name()) {
        (Some(dir), Some(name)) => dir.canonicalize()?.join(name),
        _ => file.to_path_buf(),
    };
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
    let source = open(from, false)?;
    let mut dest = Connection::open(to)?;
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

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn counts(db: &Connection) -> rusqlite::Result<BTreeMap<String, u64>> {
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

pub(super) fn look(file: &Path) -> Option<Found> {
    let db = open(file, false).ok()?;
    let tables = counts(&db).ok()?;
    let migrations = tables.contains_key("_migrations").then(|| {
        let mut rows = db.prepare("SELECT name, checksum FROM _migrations")?;
        rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Migrations>>()
    });
    let migrations: Option<Migrations> = migrations.and_then(Result::ok);
    let grouped = migrations
        .as_ref()
        .is_some_and(|m| m.contains_key(GROUP_MIGRATION));
    let technical = |name: &str| {
        name.starts_with('_')
            || NOT_ENTRIES.contains(&name)
            || (grouped && GROUP_TABLES.contains(&name))
    };
    Some(Found {
        entries: tables
            .iter()
            .filter(|(name, _)| !technical(name))
            .map(|(_, count)| count)
            .sum(),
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
