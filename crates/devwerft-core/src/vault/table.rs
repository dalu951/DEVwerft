//! Die Einträge eines Produkts zeigen und einzeln berichtigen (ADR-0134).
//!
//! Was hier herauskommt, sieht nur der Mensch an diesem Rechner. Aufträge an
//! Agenten, Protokolle und das Handy bekommen nie etwas davon. Passwörter,
//! Anmeldungen und Schlüssel verlassen dieses Modul gar nicht erst.
//!
//! Geändert wird mit den Regeln der Datenbank selbst (Pflichtfelder, erlaubte
//! Werte, Verweise, Trigger) und nur, wenn der Eintrag noch so dasteht, wie ihn
//! der Mensch gesehen hat. Das Produkt darf dabei laufen.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use regex::Regex;
use rusqlite::config::DbConfig;
use rusqlite::functions::FunctionFlags;
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, ErrorCode, OptionalExtension, TransactionBehavior, ffi, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use super::sqlite::{self, counts, quote, technical};
use super::{DATA, DATABASE, Vault, VaultError};
use crate::project::Block;

/// So viele Einträge stehen auf einer Seite.
pub const PAGE: u32 = 50;
/// So viele Zeichen eines Werts zeigt die Liste.
const PREVIEW: usize = 160;
/// Längere Texte lassen sich ansehen, aber nicht hier ändern.
const LONGEST: usize = 100_000;
/// So lange darf eine Abfrage dauern. Die Form der Datenbank stammt vom Agenten.
const PATIENCE: Duration = Duration::from_secs(15);
/// So lange wartet eine Änderung, bis das laufende Produkt fertig geschrieben hat.
const WAIT: Duration = Duration::from_secs(5);
/// So lange gilt eine Datenkopie als „vor der ersten Änderung“. Eine je Klick
/// verdrängte nach 30 Änderungen alle früheren Stände.
const SITTING: Duration = Duration::from_secs(15 * 60);
/// Woran ein Eintrag zu erkennen ist, auf den ein anderer verweist.
const TITLES: [&str; 8] = [
    "name",
    "title",
    "titel",
    "label",
    "email",
    "bezeichnung",
    "description",
    "text",
];

#[derive(Debug, Error)]
pub enum TableError {
    #[error("Es ist nichts geändert. {0}")]
    Vault(#[from] VaultError),
    #[error("Diese Einträge gibt es nicht mehr. Öffne die Ansicht noch einmal.")]
    Unknown,
    #[error("Dieser Eintrag ist nicht mehr da.")]
    Gone,
    #[error(
        "Dieser Eintrag hat sich inzwischen geändert. Öffne ihn noch einmal, damit nichts verloren geht."
    )]
    Stale,
    #[error("Dieses Feld lässt sich hier nicht ändern.")]
    Fixed,
    #[error("In eines der Felder gehört eine Zahl.")]
    Number,
    #[error("Ein Datum bleibt in der Schreibweise, in der es dasteht, zum Beispiel 2026-12-31.")]
    Date,
    #[error("Ein Pflichtfeld ist leer.")]
    Empty,
    #[error("Diesen Wert lässt dein Produkt an dieser Stelle nicht zu.")]
    Check,
    #[error("Diesen Wert gibt es schon, und er darf nur einmal vorkommen.")]
    Twice,
    #[error("Andere Einträge gehören noch dazu. Lösche oder ändere zuerst diese.")]
    Linked,
    #[error("Dein Produkt lässt das nicht zu: {0}")]
    Refused(String),
    #[error("Dein Produkt schreibt gerade selbst. Versuche es gleich noch einmal.")]
    Busy,
    #[error("Das hat zu lange gedauert. Grenze die Suche ein.")]
    Slow,
    #[error("Die Einträge ließen sich nicht lesen: {0}")]
    Database(rusqlite::Error),
}

impl From<rusqlite::Error> for TableError {
    fn from(err: rusqlite::Error) -> Self {
        let rusqlite::Error::SqliteFailure(code, text) = &err else {
            return Self::Database(err);
        };
        match (code.code, code.extended_code.get()) {
            (ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked, _) => Self::Busy,
            (ErrorCode::OperationInterrupted, _) => Self::Slow,
            (_, ffi::SQLITE_CONSTRAINT_NOTNULL) => Self::Empty,
            (_, ffi::SQLITE_CONSTRAINT_CHECK | ffi::SQLITE_CONSTRAINT_DATATYPE) => Self::Check,
            (
                _,
                ffi::SQLITE_CONSTRAINT_UNIQUE
                | ffi::SQLITE_CONSTRAINT_PRIMARYKEY
                | ffi::SQLITE_CONSTRAINT_ROWID,
            ) => Self::Twice,
            (_, ffi::SQLITE_CONSTRAINT_FOREIGNKEY) => Self::Linked,
            (_, ffi::SQLITE_CONSTRAINT_TRIGGER) => Self::Refused(text.clone().unwrap_or_default()),
            _ => Self::Database(err),
        }
    }
}

type Result<T> = std::result::Result<T, TableError>;

/// Was in einer Spalte steht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Text,
    Number,
    /// Ja oder nein, gespeichert als 1 oder 0.
    Flag,
    /// Einer von wenigen erlaubten Werten.
    Choice,
    /// Verweis auf einen anderen Eintrag. Gezeigt wird dessen Name.
    Link,
    /// Die Kennung des Eintrags. Für Menschen ohne Bedeutung.
    Key,
}

/// Wie SQLite einen Wert in dieser Spalte ablegt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Affinity {
    Integer,
    Real,
    Text,
    Any,
}

impl Affinity {
    fn of(declared: &str) -> Self {
        let has = |parts: &[&str]| parts.iter().any(|p| declared.contains(p));
        if has(&["INT", "BOOL"]) {
            Self::Integer
        } else if has(&["CHAR", "CLOB", "TEXT"]) {
            Self::Text
        } else if has(&["REAL", "FLOA", "DOUB", "NUM", "DEC"]) {
            Self::Real
        } else {
            Self::Any
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
    pub choices: Vec<String>,
    pub required: bool,
    pub editable: bool,
    #[serde(skip)]
    affinity: Affinity,
    #[serde(skip)]
    parent: Option<Parent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Parent {
    table: String,
    key: String,
    title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Table {
    pub name: String,
    pub entries: u64,
    pub columns: Vec<Column>,
    /// Spalten, die verborgen bleiben, etwa Passwörter.
    pub hidden: usize,
    /// Ohne eigene Zeilennummer lässt sich nur ansehen, nicht ändern.
    pub editable: bool,
    /// So heißt die Zeilennummer in dieser Tabelle.
    #[serde(skip)]
    row: Option<&'static str>,
    /// Alle Spalten, auch die verborgenen. Aus ihnen entsteht das Siegel.
    #[serde(skip)]
    all: Vec<String>,
}

impl Table {
    fn column(&self, name: &str) -> Result<&Column> {
        let found = self.columns.iter().find(|c| c.name == name);
        found.ok_or(TableError::Unknown)
    }
}

/// Ein Wert, wie ihn die Oberfläche zeigt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct Cell {
    /// `None`, wenn das Feld leer ist oder eine Datei enthält.
    pub text: Option<String>,
    /// Größe einer Datei, die im Feld liegt.
    pub bytes: Option<u64>,
    /// Es fehlt etwas: In der Liste der Rest eines langen Texts.
    pub cut: bool,
    /// Der Name des Eintrags, auf den das Feld verweist.
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    /// Zeilennummer. Als Text, weil JavaScript große Zahlen rundet.
    pub id: Option<String>,
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Page {
    /// So viele Einträge passen zur Suche.
    pub total: u64,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Query {
    pub table: String,
    #[serde(default)]
    pub search: String,
    /// Ohne Angabe stehen die neuesten Einträge vorn.
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub descending: bool,
    #[serde(default)]
    pub from: u32,
}

/// Ein einzelner Eintrag mit ganzen Texten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: String,
    /// Prüfsumme des Eintrags. Nur wer sie nennt, darf ihn ändern.
    pub seal: String,
    pub cells: Vec<Cell>,
}

/// Welcher Eintrag gemeint ist und wie er beim Öffnen aussah.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Target {
    pub table: String,
    pub id: String,
    pub seal: String,
}

/// Die Datenbank eines Produkts aus den Bausteinen „Daten“ und „Anmeldung“.
#[derive(Debug, Clone)]
pub struct Records {
    data: PathBuf,
    file: PathBuf,
}

impl Records {
    /// `None`, wenn das Produkt keine Datenbank auf diesem Rechner hat.
    pub fn of(root: &Path) -> Option<Self> {
        Block::of(root)?;
        let data = root.join(DATA);
        let file = data.join(DATABASE);
        let real = data.symlink_metadata().is_ok_and(|m| m.is_dir());
        (real && sqlite::is_database(&file)).then_some(Self { data, file })
    }

    fn open(&self, write: bool) -> Result<Connection> {
        let mut db = sqlite::open(&self.file, write)?;
        db.busy_timeout(WAIT)?;
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        db.execute_batch("PRAGMA foreign_keys = ON")?;
        let since = Instant::now();
        db.progress_handler(10_000, Some(move || since.elapsed() > PATIENCE))?;
        let flags = FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_DIRECTONLY;
        // SQLite kennt nur Groß- und Kleinbuchstaben ohne Umlaute.
        db.create_scalar_function("devwerft_has", 2, flags, |ctx| {
            let needle = ctx.get_raw(1).as_str()?;
            Ok(match ctx.get_raw(0) {
                ValueRef::Text(t) => String::from_utf8_lossy(t).to_lowercase().contains(needle),
                ValueRef::Integer(n) => n.to_string().contains(needle),
                ValueRef::Real(n) => n.to_string().contains(needle),
                ValueRef::Null | ValueRef::Blob(_) => false,
            })
        })?;
        db.create_scalar_function("devwerft_order", 1, flags, |ctx| {
            Ok(match ctx.get_raw(0) {
                ValueRef::Text(t) => Value::Text(sort_key(&String::from_utf8_lossy(t))),
                ValueRef::Blob(_) => Value::Null,
                other => owned(other),
            })
        })?;
        Ok(db)
    }

    /// Alle Tabellen mit Einträgen der Menschen.
    pub fn tables(&self) -> Result<Vec<Table>> {
        read_tables(&self.open(false)?)
    }

    /// Eine Seite der Liste.
    pub fn page(&self, query: &Query) -> Result<Page> {
        let db = self.open(false)?;
        let table = table(&db, &query.table)?;
        let from = format!("FROM {} AS t", quote(&table.name));
        let needle = query.search.trim().to_lowercase();
        let filter = if needle.is_empty() {
            // Der Platzhalter muss vorkommen, sonst passt die Zahl der Werte nicht.
            "WHERE ?1 = ''".to_string()
        } else {
            let hits: Vec<String> = table
                .columns
                .iter()
                .filter(|c| !matches!(c.kind, Kind::Key | Kind::Flag))
                .map(|c| format!("devwerft_has({}, ?1)", meaning(c)))
                .collect();
            if hits.is_empty() {
                "WHERE ?1 IS NULL".to_string()
            } else {
                format!("WHERE {}", hits.join(" OR "))
            }
        };
        let total: i64 = db.query_row(
            &format!("SELECT count(*) {from} {filter}"),
            [&needle],
            |row| row.get(0),
        )?;

        let direction = if query.descending { "DESC" } else { "ASC" };
        let mut order = Vec::new();
        if let Some(sort) = &query.sort {
            let by = meaning(table.column(sort)?);
            // Leere Felder stehen in beiden Richtungen hinten.
            order.push(format!("{by} IS NULL"));
            order.push(format!("devwerft_order({by}) {direction}"));
        }
        if let Some(row) = table.row {
            order.push(format!("t.{row} DESC"));
        }
        let order = if order.is_empty() {
            String::new()
        } else {
            format!("ORDER BY {}", order.join(", "))
        };
        let mut wanted = vec![table.row.map_or("NULL".into(), |r| format!("t.{r}"))];
        for column in &table.columns {
            let raw = format!("t.{}", quote(&column.name));
            wanted.push(format!(
                "CASE typeof({raw}) WHEN 'text' THEN substr({raw}, 1, {}) \
                 WHEN 'blob' THEN length({raw}) ELSE {raw} END",
                PREVIEW + 1
            ));
            wanted.push(format!("typeof({raw}) = 'blob'"));
            wanted.push(label(column));
        }
        let sql = format!(
            "SELECT {} {from} {filter} {order} LIMIT {PAGE} OFFSET ?2",
            wanted.join(", ")
        );
        let mut statement = db.prepare(&sql)?;
        let lines = statement
            .query_map(params![needle, query.from], |row| {
                let mut cells = Vec::with_capacity(table.columns.len());
                for at in 0..table.columns.len() {
                    let at = 1 + at * 3;
                    let mut cell = if row.get(at + 1)? {
                        Cell {
                            bytes: Some(row.get::<_, i64>(at)?.unsigned_abs()),
                            ..Cell::default()
                        }
                    } else {
                        cell(row.get_ref(at)?, PREVIEW)
                    };
                    cell.label = text(row.get_ref(at + 2)?);
                    cells.push(cell);
                }
                let id: Option<i64> = row.get(0)?;
                Ok(Line {
                    id: id.map(|n| n.to_string()),
                    cells,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Page {
            total: total.unsigned_abs(),
            lines,
        })
    }

    /// Ein Eintrag zum Ansehen und Berichtigen.
    pub fn entry(&self, name: &str, id: &str) -> Result<Entry> {
        let db = self.open(false)?;
        let table = table(&db, name)?;
        let (seal, values) = read(&db, &table, id)?;
        let row = table.row.ok_or(TableError::Fixed)?;
        let cells = table
            .columns
            .iter()
            .map(|column| {
                let mut cell = cell(ValueRef::from(&values[&column.name]), LONGEST);
                if column.parent.is_some() {
                    let sql = format!(
                        "SELECT {} FROM {} AS t WHERE t.{row} = ?1",
                        label(column),
                        quote(&table.name)
                    );
                    cell.label = db.query_row(&sql, [number(id)?], |r| Ok(text(r.get_ref(0)?)))?;
                }
                Ok(cell)
            })
            .collect::<Result<_>>()?;
        Ok(Entry {
            id: id.to_string(),
            seal,
            cells,
        })
    }

    /// Ändert die genannten Felder eines Eintrags. `None` leert ein Feld.
    pub fn change(
        &self,
        target: &Target,
        values: &BTreeMap<String, Option<String>>,
        safety: &Safety,
        vault: &Vault,
    ) -> Result<()> {
        if values.is_empty() {
            return Ok(());
        }
        // Erst prüfen, was sich ohne Schreiben prüfen lässt. Sonst entstünde für
        // einen Tippfehler schon eine Kopie.
        self.prepare(&self.open(false)?, target, values)?;
        safety.before(vault, &self.data)?;

        let mut db = self.open(true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (table, fresh) = self.prepare(&tx, target, values)?;
        let row = table.row.ok_or(TableError::Fixed)?;
        let sets: Vec<String> = fresh
            .iter()
            .enumerate()
            .map(|(i, (name, _))| format!("{} = ?{}", quote(name), i + 2))
            .collect();
        let sql = format!(
            "UPDATE {} SET {} WHERE {row} = ?1",
            quote(&table.name),
            sets.join(", ")
        );
        let mut given = vec![Value::Integer(number(&target.id)?)];
        given.extend(fresh.into_iter().map(|(_, value)| value));
        if tx.execute(&sql, rusqlite::params_from_iter(given))? != 1 {
            return Err(TableError::Check);
        }
        tx.commit()?;
        Ok(())
    }

    /// Prüft Eintrag, Siegel und neue Werte und rechnet diese um.
    fn prepare(
        &self,
        db: &Connection,
        target: &Target,
        values: &BTreeMap<String, Option<String>>,
    ) -> Result<(Table, Vec<(String, Value)>)> {
        let table = table(db, &target.table)?;
        let old = sealed(db, &table, target)?;
        let fresh = values
            .iter()
            .map(|(name, input)| {
                let column = table.column(name)?;
                let value = convert(column, &old[name], input.as_deref())?;
                Ok((name.clone(), value))
            })
            .collect::<Result<_>>()?;
        Ok((table, fresh))
    }

    /// Was mit einem Eintrag noch verschwände: Tabelle und Zahl. Ändert nichts.
    pub fn attached(&self, target: &Target) -> Result<BTreeMap<String, u64>> {
        let mut db = self.open(true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let gone = erase(&tx, target)?;
        tx.rollback()?;
        Ok(gone)
    }

    /// Löscht einen Eintrag samt allem, was laut Datenbank daran hängt.
    pub fn delete(&self, target: &Target, safety: &Safety, vault: &Vault) -> Result<()> {
        {
            let db = self.open(false)?;
            sealed(&db, &table(&db, &target.table)?, target)?;
        }
        safety.before(vault, &self.data)?;
        let mut db = self.open(true)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        erase(&tx, target)?;
        tx.commit()?;
        Ok(())
    }
}

/// Sorgt dafür, dass vor der ersten Änderung eine Datenkopie liegt.
#[derive(Debug, Default)]
pub struct Safety {
    kept: Mutex<HashMap<PathBuf, (String, Instant)>>,
}

impl Safety {
    fn before(&self, vault: &Vault, data: &Path) -> Result<()> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let newest = vault.list().into_iter().next().map(|copy| copy.id);
        let covered = kept
            .get(data)
            .is_some_and(|(id, at)| newest.as_ref() == Some(id) && at.elapsed() < SITTING);
        if !covered {
            let copy = vault.keep(data)?.ok_or(VaultError::Missing)?;
            kept.insert(data.to_path_buf(), (copy.id, Instant::now()));
        }
        Ok(())
    }
}

/// Die Wörter eines Spaltennamens: `passwordHash` und `password_hash` sind gleich.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut small = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (small && c.is_uppercase()) {
            words.push(String::new());
        }
        if c.is_alphanumeric()
            && let Some(last) = words.last_mut()
        {
            last.extend(c.to_lowercase());
        }
        small = c.is_lowercase() || c.is_numeric();
    }
    words.retain(|w| !w.is_empty());
    words
}

/// Passwörter, Anmeldungen und Schlüssel. Im Zweifel bleibt eine Spalte verborgen.
fn secret(name: &str) -> bool {
    const PARTS: [&str; 6] = [
        "password",
        "passwd",
        "passphrase",
        "passwort",
        "kennwort",
        "credential",
    ];
    const WORDS: [&str; 12] = [
        "hash", "salt", "token", "tokens", "secret", "secrets", "session", "cookie", "otp", "totp",
        "pwd", "apikey",
    ];
    let words = words(name);
    let joined = words.concat();
    PARTS.iter().any(|p| joined.contains(p))
        || words.iter().any(|w| WORDS.contains(&w.as_str()))
        || words.windows(2).any(|w| {
            w[1] == "key" && matches!(w[0].as_str(), "api" | "private" | "access" | "encryption")
        })
}

/// Umlaute sortieren wie ihr Grundbuchstabe, Groß- und Kleinschreibung zählt nicht.
fn sort_key(text: &str) -> String {
    let mut key = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'á' | 'â' => key.push('a'),
            'ö' | 'ò' | 'ó' | 'ô' => key.push('o'),
            'ü' | 'ù' | 'ú' | 'û' => key.push('u'),
            'è' | 'é' | 'ê' | 'ë' => key.push('e'),
            'ß' => key.push_str("ss"),
            c => key.push(c),
        }
    }
    key
}

/// Erlaubte Werte aus `CHECK (spalte IN (…))`. Nur eine Hilfe beim Ausfüllen,
/// das letzte Wort hat die Datenbank.
fn allowed(sql: &str, column: &str) -> Vec<String> {
    let name = regex::escape(column);
    let pattern = format!(r#"(?i)(?:^|[\s(,"`\[]){name}["`\]]?\s+IN\s*\(([^()]*)\)"#);
    let Some(list) = Regex::new(&pattern)
        .ok()
        .and_then(|r| Some(r.captures(sql)?.get(1)?.as_str().to_string()))
    else {
        return Vec::new();
    };
    Regex::new(r"'((?:[^']|'')*)'|(-?\d+)").map_or_else(
        |_| Vec::new(),
        |items| {
            items
                .captures_iter(&list)
                .filter_map(|c| c.get(1).or_else(|| c.get(2)))
                .map(|m| m.as_str().replace("''", "'"))
                .collect()
        },
    )
}

fn read_tables(db: &Connection) -> Result<Vec<Table>> {
    let sizes = counts(db)?;
    let hidden = technical(db, &sizes);
    sizes
        .iter()
        .filter(|(name, _)| !hidden.contains(*name))
        .map(|(name, entries)| describe(db, name, *entries))
        .collect()
}

fn table(db: &Connection, name: &str) -> Result<Table> {
    let sizes = counts(db)?;
    let hidden = technical(db, &sizes);
    match sizes.get(name) {
        Some(entries) if !hidden.contains(name) => describe(db, name, *entries),
        _ => Err(TableError::Unknown),
    }
}

/// Spalten einer Tabelle: Name, Typ, Pflichtfeld, Platz im Schlüssel, berechnet.
type Raw = (String, String, bool, i64, i64);

fn raw_columns(db: &Connection, table: &str) -> Result<Vec<Raw>> {
    let mut list = db
        .prepare("SELECT name, upper(type), \"notnull\", pk, hidden FROM pragma_table_xinfo(?1)")?;
    let rows = list.query_map([table], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })?;
    // 1 sind die inneren Spalten virtueller Tabellen.
    Ok(rows
        .filter(|r| r.as_ref().map_or(true, |r| r.4 != 1))
        .collect::<rusqlite::Result<_>>()?)
}

/// Verweise, die aus genau einer Spalte bestehen.
fn parents(db: &Connection, table: &str) -> Result<BTreeMap<String, Option<Parent>>> {
    let mut list = db.prepare(
        "SELECT \"from\", \"table\", \"to\" FROM pragma_foreign_key_list(?1)
         GROUP BY id HAVING count(*) = 1",
    )?;
    let rows = list
        .query_map([table], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<Vec<(String, String, Option<String>)>>>()?;
    let mut found = BTreeMap::new();
    for (from, table, to) in rows {
        let columns = raw_columns(db, &table)?;
        let key = to.or_else(|| columns.iter().find(|c| c.3 == 1).map(|c| c.0.clone()));
        let title = TITLES.iter().find_map(|t| {
            let found = columns.iter().find(|c| c.0.eq_ignore_ascii_case(t));
            found.map(|c| c.0.clone())
        });
        let parent = key
            .filter(|key| columns.iter().any(|c| c.0.eq_ignore_ascii_case(key)))
            .zip(title)
            .map(|(key, title)| Parent { table, key, title });
        found.insert(from, parent);
    }
    Ok(found)
}

fn describe(db: &Connection, name: &str, entries: u64) -> Result<Table> {
    let (sql, without_row): (String, bool) = db.query_row(
        "SELECT coalesce(s.sql, ''), l.wr FROM sqlite_schema s
         JOIN pragma_table_list l ON l.name = s.name AND l.schema = 'main'
         WHERE s.type = 'table' AND s.name = ?1",
        [name],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let raw = raw_columns(db, name)?;
    let parents = parents(db, name)?;
    let row = ["_rowid_", "rowid", "oid"]
        .into_iter()
        .filter(|_| !without_row)
        .find(|row| !raw.iter().any(|c| c.0.eq_ignore_ascii_case(row)));
    let all: Vec<String> = raw.iter().map(|c| c.0.clone()).collect();
    let columns: Vec<Column> = raw
        .into_iter()
        .filter(|(name, ..)| !secret(name))
        .map(|(name, declared, notnull, pk, computed)| {
            let parent = parents
                .iter()
                .find(|(from, _)| from.eq_ignore_ascii_case(&name));
            let mut choices = allowed(&sql, &name);
            let kind = if parent.is_some() {
                Kind::Link
            } else if pk > 0 && ["id", "uuid"].contains(&name.to_lowercase().as_str()) {
                Kind::Key
            } else if declared.starts_with("BOOL")
                || (choices.len() == 2 && choices.iter().all(|c| c == "0" || c == "1"))
            {
                choices.clear();
                Kind::Flag
            } else if choices.len() > 1 {
                Kind::Choice
            } else {
                choices.clear();
                match Affinity::of(&declared) {
                    Affinity::Integer | Affinity::Real => Kind::Number,
                    Affinity::Text | Affinity::Any => Kind::Text,
                }
            };
            Column {
                kind,
                choices,
                required: notnull,
                editable: row.is_some() && pk == 0 && computed == 0 && parent.is_none(),
                affinity: Affinity::of(&declared),
                parent: parent.and_then(|(_, p)| p.clone()),
                name,
            }
        })
        .collect();
    Ok(Table {
        name: name.to_string(),
        entries,
        hidden: all.len() - columns.len(),
        editable: row.is_some(),
        columns,
        row,
        all,
    })
}

/// SQL für den Namen, auf den eine Spalte verweist.
fn label(column: &Column) -> String {
    column.parent.as_ref().map_or("NULL".into(), |p| {
        format!(
            "(SELECT substr(p.{}, 1, {PREVIEW}) FROM {} AS p WHERE p.{} = t.{})",
            quote(&p.title),
            quote(&p.table),
            quote(&p.key),
            quote(&column.name)
        )
    })
}

/// SQL für das, was der Mensch in der Spalte liest.
fn meaning(column: &Column) -> String {
    if column.parent.is_some() {
        label(column)
    } else {
        format!("t.{}", quote(&column.name))
    }
}

fn text(value: ValueRef) -> Option<String> {
    match value {
        ValueRef::Null | ValueRef::Blob(_) => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(n) => Some(n.to_string()),
        ValueRef::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
    }
}

/// Kaputte Zeichen in einem Text dürfen das Lesen nicht verhindern.
fn owned(value: ValueRef) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(n) => Value::Integer(n),
        ValueRef::Real(n) => Value::Real(n),
        ValueRef::Text(t) => Value::Text(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::Blob(b.to_vec()),
    }
}

fn cell(value: ValueRef, most: usize) -> Cell {
    let mut cell = Cell {
        text: text(value),
        ..Cell::default()
    };
    if let ValueRef::Blob(bytes) = value {
        cell.bytes = Some(bytes.len() as u64);
    }
    if let Some(text) = &mut cell.text
        && let Some((end, _)) = text.char_indices().nth(most)
    {
        text.truncate(end);
        cell.cut = true;
    }
    cell
}

fn number(id: &str) -> Result<i64> {
    id.parse().map_err(|_| TableError::Gone)
}

/// Alle Werte eines Eintrags samt Prüfsumme.
fn read(db: &Connection, table: &Table, id: &str) -> Result<(String, HashMap<String, Value>)> {
    let row = table.row.ok_or(TableError::Fixed)?;
    let names: Vec<String> = table.all.iter().map(|c| quote(c)).collect();
    let sql = format!(
        "SELECT {} FROM {} WHERE {row} = ?1",
        names.join(", "),
        quote(&table.name)
    );
    let values: Vec<Value> = db
        .query_row(&sql, [number(id)?], |r| {
            (0..table.all.len())
                .map(|i| Ok(owned(r.get_ref(i)?)))
                .collect()
        })
        .optional()?
        .ok_or(TableError::Gone)?;
    let mut hash = Sha256::new();
    let mut add = |kind: u8, bytes: &[u8]| {
        hash.update([kind]);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    for value in &values {
        match value {
            Value::Null => add(0, &[]),
            Value::Integer(n) => add(1, &n.to_le_bytes()),
            Value::Real(n) => add(2, &n.to_le_bytes()),
            Value::Text(t) => add(3, t.as_bytes()),
            Value::Blob(b) => add(4, b),
        }
    }
    let seal = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((seal, table.all.iter().cloned().zip(values).collect()))
}

/// Liest einen Eintrag und prüft, ob er noch so aussieht wie beim Öffnen. Das
/// schützt auch davor, dass eine Zeilennummer inzwischen neu vergeben ist.
fn sealed(db: &Connection, table: &Table, target: &Target) -> Result<HashMap<String, Value>> {
    let (seal, values) = read(db, table, &target.id)?;
    if seal == target.seal {
        Ok(values)
    } else {
        Err(TableError::Stale)
    }
}

/// Ein Datum in der Form, die das Produkt versteht: Tag, wahlweise mit Uhrzeit.
fn date_shape(text: &str) -> Option<usize> {
    let day = text.get(..10)?;
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    match text.as_bytes().get(10) {
        None => Some(10),
        Some(b'T' | b' ') => {
            let time = text.get(11..)?;
            let clock = time.get(..5)?;
            chrono::NaiveTime::parse_from_str(clock, "%H:%M").ok()?;
            time.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | '+' | '-' | 'Z'))
                .then_some(text.len())
        }
        Some(_) => None,
    }
}

fn holds_dates(name: &str) -> bool {
    const WORDS: [&str; 10] = [
        "at", "on", "am", "date", "datum", "day", "tag", "due", "until", "bis",
    ];
    words(name).iter().any(|w| WORDS.contains(&w.as_str()))
}

/// Rechnet eine Eingabe in den Wert um, den das Produkt dort erwartet.
fn convert(column: &Column, old: &Value, input: Option<&str>) -> Result<Value> {
    let too_long = matches!(old, Value::Text(t) if t.chars().count() > LONGEST);
    if !column.editable || matches!(old, Value::Blob(_)) || too_long {
        return Err(TableError::Fixed);
    }
    let Some(input) = input else {
        return Ok(Value::Null);
    };
    let whole = || input.trim().parse().ok().map(Value::Integer);
    let real = || {
        let n = input.trim().parse::<f64>().ok();
        n.filter(|n| n.is_finite()).map(Value::Real)
    };
    let numeric = match (column.affinity, old) {
        (Affinity::Integer | Affinity::Real, Value::Text(_)) => {
            // Ohne strenge Typen steht hier manchmal Text. Der bleibt möglich.
            return Ok(whole()
                .or_else(real)
                .unwrap_or_else(|| Value::Text(input.to_string())));
        }
        (Affinity::Integer | Affinity::Real, _) => true,
        (Affinity::Any, Value::Integer(_) | Value::Real(_)) => true,
        _ => false,
    };
    if numeric {
        if input.trim().is_empty() {
            return Ok(Value::Null);
        }
        return whole().or_else(real).ok_or(TableError::Number);
    }
    if let Value::Text(before) = old
        && holds_dates(&column.name)
        && let Some(shape) = date_shape(before)
        && !input.is_empty()
        && date_shape(input).is_none_or(|new| (new == 10) != (shape == 10))
    {
        return Err(TableError::Date);
    }
    Ok(Value::Text(input.to_string()))
}

/// Löscht den Eintrag und nennt, was die Datenbank dabei mitgenommen hat.
fn erase(db: &Connection, target: &Target) -> Result<BTreeMap<String, u64>> {
    let table = table(db, &target.table)?;
    sealed(db, &table, target)?;
    let row = table.row.ok_or(TableError::Fixed)?;
    let before = counts(db)?;
    let hidden: BTreeSet<String> = technical(db, &before);
    let sql = format!("DELETE FROM {} WHERE {row} = ?1", quote(&table.name));
    if db.execute(&sql, [number(&target.id)?])? != 1 {
        return Err(TableError::Check);
    }
    let after = counts(db)?;
    Ok(before
        .into_iter()
        .filter(|(name, _)| !hidden.contains(name))
        .filter_map(|(name, count)| {
            let left = after.get(&name).copied().unwrap_or(0);
            let own = u64::from(name == table.name);
            let gone = count.saturating_sub(left).saturating_sub(own);
            (gone > 0).then_some((name, gone))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geheimes_ist_am_namen_zu_erkennen() {
        for name in [
            "password",
            "password_hash",
            "passwordHash",
            "PasswortNeu",
            "token_hash",
            "session_id",
            "api_key",
            "apiKey",
            "reset_token",
            "salt",
        ] {
            assert!(secret(name), "{name}");
        }
        for name in [
            "title",
            "hashtag",
            "secretary",
            "salted",
            "key_facts",
            "note",
            "besitzer",
        ] {
            assert!(!secret(name), "{name}");
        }
    }

    #[test]
    fn erlaubte_werte_stehen_in_der_regel_der_tabelle() {
        let sql = "CREATE TABLE a (done INTEGER CHECK (done IN (0, 1)),
                   art TEXT CHECK(\"art\" in ('groß','Tim''s')), undone TEXT)";
        assert_eq!(allowed(sql, "done"), ["0", "1"]);
        assert_eq!(allowed(sql, "art"), ["groß", "Tim's"]);
        assert!(allowed(sql, "undone").is_empty());
        assert!(allowed(sql, "one").is_empty());
    }

    #[test]
    fn datum_behaelt_seine_schreibweise() {
        assert_eq!(date_shape("2026-12-31"), Some(10));
        assert!(date_shape("2026-12-31T10:00:00.000Z").is_some());
        for wrong in [
            "31.12.2026",
            "2026-02-30",
            "2026-12-31Tmorgen",
            "",
            "üüüüüüü",
        ] {
            assert_eq!(date_shape(wrong), None, "{wrong}");
        }
        assert!(holds_dates("created_at") && holds_dates("dueDate"));
        assert!(!holds_dates("title"));
    }

    #[test]
    fn umlaute_sortieren_beim_grundbuchstaben() {
        let mut list = ["Zebra", "Äpfel", "birne", "Straße", "Strasse 2"];
        list.sort_by_key(|t| sort_key(t));
        assert_eq!(list, ["Äpfel", "birne", "Straße", "Strasse 2", "Zebra"]);
    }
}
