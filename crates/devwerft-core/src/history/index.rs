//! Verzeichnis des Verlaufs in SQLite (ADR-0066). Es ist nur ein Zwischenstand:
//! Maßgeblich bleiben die JSON-Dateien. Fehlt es oder ist es beschädigt, baut
//! es sich aus ihnen neu auf.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, Transaction, params, params_from_iter};
use serde::{Deserialize, Serialize};

use super::archive::Kind;
use super::record::Entry;
use super::{FlowRecord, HistoryError, SessionRecord, is_valid_id};
use crate::flow::FlowEvent;

/// Bei jeder Änderung an Tabellen oder am gespeicherten Text erhöhen: Ein
/// älteres Verzeichnis wird dann verworfen und neu aufgebaut.
const VERSION: i64 = 1;
/// So viele Dateien kommen in einem Zug hinein. Dazwischen kommen Liste und
/// Suche an die Reihe.
const BATCH: usize = 50;
/// Bis zu so vielen Einträgen lohnt sich gründliches Löschen Zeile für Zeile.
const FEW: usize = 20;
/// Kürzere Wörter kennt die Volltextsuche nicht, dafür wird der Text gelesen.
const TRIGRAM: usize = 3;
const MAX_HITS: usize = 60;
/// Länge des Ausschnitts um eine Fundstelle, in Zeichen.
const BEFORE: usize = 50;
const SNIPPET: usize = 190;

const OPEN: char = '\u{2}';
const CLOSE: char = '\u{3}';

/// Eine Datei des Verlaufs, wie sie im Ordner liegt.
struct Found {
    path: PathBuf,
    mtime: i64,
    size: i64,
}

impl Found {
    fn same(&self, row: &Known) -> bool {
        self.mtime == row.mtime && self.size == row.size
    }
}

/// Ein Eintrag, wie ihn das Verzeichnis kennt.
struct Known {
    rowid: i64,
    id: String,
    trashed: bool,
    mtime: i64,
    size: i64,
}

/// Ein Teil des Ausschnitts, `hit` markiert die Fundstelle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetPart {
    pub text: String,
    pub hit: bool,
}

/// Rohe Zeile aus dem Verzeichnis: Kurzform als JSON und Ausschnitt.
pub(super) struct Row {
    pub kind: Kind,
    pub summary: String,
    pub size: u64,
    pub snippet: Vec<SnippetPart>,
}

pub(super) struct Index {
    db: Connection,
}

fn sql(err: rusqlite::Error) -> HistoryError {
    HistoryError::Storage(err.to_string())
}

impl Index {
    /// Öffnet das Verzeichnis. Ein beschädigtes oder veraltetes wird ersetzt.
    pub fn open(file: &Path) -> Result<Self, HistoryError> {
        crate::storage::with_path_lock(file, || {
            Self::connect(file).or_else(|err| {
                if !replaceable(&err) {
                    return Err(sql(err));
                }
                for suffix in ["", "-wal", "-shm"] {
                    let mut name = file.as_os_str().to_os_string();
                    name.push(suffix);
                    let _ = fs::remove_file(name);
                }
                Self::connect(file).map_err(sql)
            })
        })
    }

    fn connect(file: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let db = Connection::open(file)?;
        restrict(file);
        db.busy_timeout(Duration::from_secs(20))?;
        db.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))?;
        db.pragma_update(None, "synchronous", "normal")?;
        // Was entfernt wird, soll auch in dieser Datei nicht stehen bleiben.
        db.pragma_update_and_check(None, "secure_delete", "on", |_| Ok(()))?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != VERSION {
            if version != 0 {
                return Err(rusqlite::Error::InvalidQuery);
            }
            db.execute_batch(&format!(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS items (
                   rowid INTEGER PRIMARY KEY,
                   kind TEXT NOT NULL, id TEXT NOT NULL, trashed INTEGER NOT NULL,
                   project TEXT NOT NULL, resume_id TEXT,
                   started_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                   summary TEXT NOT NULL,
                   mtime INTEGER NOT NULL, size INTEGER NOT NULL,
                   readable INTEGER NOT NULL, texted INTEGER NOT NULL,
                   UNIQUE (kind, id, trashed)
                 );
                 CREATE INDEX IF NOT EXISTS by_project ON items (trashed, project, updated_at);
                 CREATE VIRTUAL TABLE IF NOT EXISTS texts USING fts5(
                   title, body, tokenize = 'trigram remove_diacritics 1');
                 INSERT INTO texts(texts, rank) VALUES ('secure-delete', 1);
                 PRAGMA user_version = {VERSION};
                 COMMIT;"
            ))?;
        }
        // Meldet eine beschädigte Datei schon hier statt erst bei der Suche.
        db.query_row("SELECT count(*) FROM items", [], |_| Ok(()))?;
        Ok(Self { db })
    }

    /// Gleicht Verlauf und Papierkorb ab: Neues und Geändertes wird gelesen,
    /// Verschobenes nur umgetragen, Fehlendes verschwindet. Texte für die Suche
    /// liest erst [`Index::read_texts`].
    pub fn sync(&mut self, kind: Kind, live: &Path, trash: &Path) -> Result<(), HistoryError> {
        // Erst das Ziel des Aufräumens lesen. Was währenddessen dorthin wandert,
        // steht dann noch in keinem der beiden und wird beim nächsten Mal gelesen.
        let mut found = scan(trash, true)?;
        found.extend(scan(live, false)?);
        let mut left: Vec<Known> = Vec::new();
        let known = self.known(kind)?;
        let places: HashSet<(bool, String)> =
            known.iter().map(|r| (r.trashed, r.id.clone())).collect();
        for row in known {
            match found.get(&(row.trashed, row.id.clone())) {
                Some(file) if file.same(&row) => {
                    found.remove(&(row.trashed, row.id));
                }
                _ => left.push(row),
            }
        }
        let mut moved = Vec::new();
        let mut gone = Vec::new();
        for row in left {
            let there = (!row.trashed, row.id.clone());
            if found.contains_key(&(row.trashed, row.id.clone())) {
                // Geändert, wird unten neu gelesen.
            } else if !places.contains(&there)
                && found.get(&there).is_some_and(|file| file.same(&row))
            {
                found.remove(&there);
                moved.push((row.rowid, there.0));
            } else {
                gone.push(row.rowid);
            }
        }
        self.forget(&gone)?;
        for rows in moved.chunks(BATCH) {
            let tx = self.write()?;
            for (rowid, trashed) in rows {
                // Ein paralleler Abgleich kann schneller gewesen sein.
                tx.execute(
                    "UPDATE OR IGNORE items SET trashed = ?2 WHERE rowid = ?1",
                    params![rowid, trashed],
                )
                .map_err(sql)?;
            }
            tx.commit().map_err(sql)?;
        }
        let new: Vec<_> = found.into_iter().collect();
        for files in new.chunks(BATCH) {
            // Erst lesen, dann sperren: So wartet niemand auf die Festplatte.
            let read: Vec<_> = files
                .iter()
                .map(|((trashed, id), file)| (*trashed, id, file, Head::read(kind, &file.path)))
                .collect();
            let tx = self.write()?;
            for (trashed, id, file, head) in read {
                put(&tx, kind, trashed, id, file, head)?;
            }
            tx.commit().map_err(sql)?;
        }
        Ok(())
    }

    fn known(&self, kind: Kind) -> Result<Vec<Known>, HistoryError> {
        self.db
            .prepare("SELECT rowid, id, trashed, mtime, size FROM items WHERE kind = ?1")
            .and_then(|mut q| {
                q.query_map([kind.key()], |r| {
                    Ok(Known {
                        rowid: r.get(0)?,
                        id: r.get(1)?,
                        trashed: r.get(2)?,
                        mtime: r.get(3)?,
                        size: r.get(4)?,
                    })
                })?
                .collect()
            })
            .map_err(sql)
    }

    /// Entfernt Einträge samt Text, sodass auch auf der Platte nichts davon in
    /// dieser Datei bleibt.
    fn forget(&mut self, rows: &[i64]) -> Result<(), HistoryError> {
        if rows.is_empty() {
            return Ok(());
        }
        // Gründliches Löschen kostet je Zeile viel. Bei vielen Zeilen ist es
        // schneller, den Index danach einmal neu zu schreiben.
        let many = rows.len() > FEW;
        for rows in rows.chunks(BATCH) {
            let tx = self.write()?;
            secure_texts(&tx, !many)?;
            for rowid in rows {
                tx.execute("DELETE FROM texts WHERE rowid = ?1", [rowid])
                    .and_then(|_| tx.execute("DELETE FROM items WHERE rowid = ?1", [rowid]))
                    .map_err(sql)?;
            }
            secure_texts(&tx, true)?;
            tx.commit().map_err(sql)?;
        }
        if many {
            self.db
                .execute("INSERT INTO texts(texts) VALUES ('optimize')", [])
                .map_err(sql)?;
        }
        // Auch das Protokoll der Datenbank enthält noch alte Seiten. Liest
        // gerade jemand, räumt der nächste Aufruf es weg.
        let _ = self
            .db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(())
    }

    /// Nimmt die Texte aller Einträge auf, die noch nicht durchsuchbar sind.
    pub fn read_texts(&mut self, dir: impl Fn(Kind) -> PathBuf) -> Result<(), HistoryError> {
        loop {
            let open: Vec<(i64, String, String)> = self
                .db
                .prepare(
                    "SELECT rowid, kind, id FROM items
                     WHERE texted = 0 AND trashed = 0 AND readable = 1
                     ORDER BY updated_at DESC LIMIT ?1",
                )
                .and_then(|mut q| {
                    q.query_map([BATCH as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                        .collect()
                })
                .map_err(sql)?;
            if open.is_empty() {
                return Ok(());
            }
            let texts: Vec<_> = open
                .into_iter()
                .map(|(rowid, kind, id)| {
                    let text = Kind::parse(&kind)
                        .and_then(|kind| text_of(kind, &dir(kind).join(format!("{id}.json"))));
                    (rowid, id, text)
                })
                .collect();
            let tx = self.write()?;
            for (rowid, id, text) in texts {
                // Ein paralleler Abgleich kann den Eintrag inzwischen entfernt
                // oder seinen Text schon aufgenommen haben.
                let mine = tx
                    .execute(
                        "UPDATE items SET texted = 1 WHERE rowid = ?1 AND id = ?2 AND texted = 0",
                        params![rowid, id],
                    )
                    .map_err(sql)?;
                if mine == 0 {
                    continue;
                }
                match text {
                    Some((title, body)) => tx.execute(
                        "INSERT OR REPLACE INTO texts (rowid, title, body) VALUES (?1, ?2, ?3)",
                        params![rowid, title, body],
                    ),
                    None => tx.execute("DELETE FROM texts WHERE rowid = ?1", [rowid]),
                }
                .map_err(sql)?;
            }
            tx.commit().map_err(sql)?;
        }
    }

    /// Kurzformen, zuletzt benutzte zuerst.
    pub fn list(
        &self,
        kind: Option<Kind>,
        trashed: bool,
        project: Option<&Path>,
    ) -> Result<Vec<Row>, HistoryError> {
        self.db
            .prepare(
                "SELECT kind, summary, size FROM items
                 WHERE readable = 1 AND trashed = ?1
                   AND (?2 IS NULL OR kind = ?2) AND (?3 IS NULL OR project = ?3)
                 ORDER BY updated_at DESC, id",
            )
            .and_then(|mut q| {
                q.query_map(
                    params![trashed, kind.map(Kind::key), project.map(path_key)],
                    |r| row(r, Vec::new()),
                )?
                .collect()
            })
            .map_err(sql)
    }

    /// Einträge, in denen alle Wörter vorkommen, beste zuerst.
    pub fn search(&self, query: &str, project: Option<&Path>) -> Result<Vec<Row>, HistoryError> {
        let words = words(query);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let (long, short): (Vec<&String>, Vec<&String>) =
            words.iter().partition(|w| w.chars().count() >= TRIGRAM);
        let mut filter = String::new();
        let mut args: Vec<String> = Vec::new();
        if !long.is_empty() {
            let phrases: Vec<String> = long
                .iter()
                .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
                .collect();
            args.push(phrases.join(" "));
            filter.push_str(" AND texts MATCH ?1");
        }
        for word in short {
            args.push(format!("%{}%", like(word)));
            let n = args.len();
            filter.push_str(&format!(
                " AND (title LIKE ?{n} ESCAPE '\\' OR body LIKE ?{n} ESCAPE '\\')"
            ));
        }
        if let Some(project) = project {
            args.push(path_key(project));
            filter.push_str(&format!(" AND i.project = ?{}", args.len()));
        }
        // Ohne Treffer in der Volltextsuche gibt es keine Rangfolge und keine
        // markierten Stellen.
        let (marked, order) = if long.is_empty() {
            ("body", "i.updated_at DESC")
        } else {
            (
                "highlight(texts, 1, char(2), char(3))",
                "bm25(texts, 8.0, 1.0), i.updated_at DESC",
            )
        };
        self.db
            .prepare(&format!(
                "SELECT i.kind, i.summary, i.size, {marked} FROM texts
                 JOIN items i ON i.rowid = texts.rowid
                 WHERE i.trashed = 0 AND i.readable = 1 {filter} ORDER BY {order} LIMIT {MAX_HITS}"
            ))
            .and_then(|mut q| {
                q.query_map(params_from_iter(&args), |r| {
                    let text: String = r.get(3)?;
                    row(r, snippet(&text, &words))
                })?
                .collect()
            })
            .map_err(sql)
    }

    /// Älter als `before` und nicht im Papierkorb: Art, ID und Größe.
    pub fn older_than(&self, before: i64) -> Result<Vec<(Kind, String, u64)>, HistoryError> {
        self.db
            .prepare(
                "SELECT kind, id, size FROM items
                 WHERE trashed = 0 AND readable = 1 AND updated_at < ?1",
            )
            .and_then(|mut q| {
                q.query_map([before], |r| {
                    Ok((kind_of(r, 0)?, r.get(1)?, r.get::<_, i64>(2)? as u64))
                })?
                .collect()
            })
            .map_err(sql)
    }

    /// Anzahl und Größe der Dateien.
    pub fn amount(&self, trashed: bool) -> Result<(u64, u64), HistoryError> {
        self.db
            .query_row(
                "SELECT count(*), coalesce(sum(size), 0) FROM items WHERE trashed = ?1",
                [trashed],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
            )
            .map_err(sql)
    }

    /// Gehört die Unterhaltung `resume_id` eines Agenten schon zum Verlauf?
    pub fn knows(&self, resume_id: &str) -> Result<bool, HistoryError> {
        self.db
            .prepare("SELECT 1 FROM items WHERE resume_id = ?1")
            .and_then(|mut q| q.query_row([resume_id], |_| Ok(())).optional())
            .map(|found| found.is_some())
            .map_err(sql)
    }

    fn write(&mut self) -> Result<Transaction<'_>, HistoryError> {
        self.db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql)
    }
}

/// Beschädigt oder aus einer anderen Version. Eine belegte oder nicht
/// beschreibbare Datei bleibt dagegen, wo sie ist.
fn replaceable(err: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(err, rusqlite::Error::InvalidQuery)
        || matches!(
            err.sqlite_error_code(),
            Some(DatabaseCorrupt | NotADatabase)
        )
}

/// Das Verzeichnis enthält Gespräche, wie der Verlauf selbst.
fn restrict(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(file, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = file;
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn kind_of(r: &rusqlite::Row, column: usize) -> rusqlite::Result<Kind> {
    let key: String = r.get(column)?;
    Kind::parse(&key).ok_or(rusqlite::Error::InvalidQuery)
}

fn row(r: &rusqlite::Row, snippet: Vec<SnippetPart>) -> rusqlite::Result<Row> {
    Ok(Row {
        kind: kind_of(r, 0)?,
        summary: r.get(1)?,
        size: r.get::<_, i64>(2)? as u64,
        snippet,
    })
}

fn scan(dir: &Path, trashed: bool) -> Result<HashMap<(bool, String), Found>, HistoryError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        // Nie als leer behandeln, sonst fiele alles aus dem Verzeichnis.
        Err(e) => return Err(HistoryError::Storage(e.to_string())),
    };
    let mut found = HashMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if path.extension().is_none_or(|x| x != "json") || !is_valid_id(id) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i64);
        let id = id.to_string();
        found.insert(
            (trashed, id),
            Found {
                path,
                mtime,
                size: meta.len() as i64,
            },
        );
    }
    Ok(found)
}

/// Was die Liste braucht.
struct Head {
    project: String,
    resume_id: Option<String>,
    started_at: i64,
    updated_at: i64,
    summary: String,
}

impl Head {
    fn read(kind: Kind, path: &Path) -> Option<Self> {
        let text = fs::read(path).ok()?;
        match kind {
            Kind::Session => {
                let record: SessionRecord = serde_json::from_slice(&text).ok()?;
                Some(Self {
                    project: path_key(&record.project),
                    started_at: record.started_at,
                    updated_at: record.updated_at,
                    summary: serde_json::to_string(&record.summary()).ok()?,
                    resume_id: record.resume_id,
                })
            }
            Kind::Flow => {
                let record: FlowRecord = serde_json::from_slice(&text).ok()?;
                Some(Self {
                    project: path_key(&record.project),
                    resume_id: None,
                    started_at: record.started_at,
                    updated_at: record.updated_at,
                    summary: serde_json::to_string(&record.summary()).ok()?,
                })
            }
        }
    }
}

fn secure_texts(tx: &Transaction, on: bool) -> Result<(), HistoryError> {
    tx.execute(
        "INSERT INTO texts(texts, rank) VALUES ('secure-delete', ?1)",
        [on],
    )
    .map(drop)
    .map_err(sql)
}

fn put(
    tx: &Transaction,
    kind: Kind,
    trashed: bool,
    id: &str,
    file: &Found,
    head: Option<Head>,
) -> Result<(), HistoryError> {
    // Unlesbare Dateien bleiben vermerkt, damit nicht jeder Aufruf sie liest.
    let readable = head.is_some();
    let head = head.unwrap_or(Head {
        project: String::new(),
        resume_id: None,
        started_at: 0,
        updated_at: 0,
        summary: String::new(),
    });
    tx.execute(
        "INSERT INTO items (kind, id, trashed, project, resume_id, started_at, updated_at,
                            summary, mtime, size, readable, texted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)
         ON CONFLICT (kind, id, trashed) DO UPDATE SET
           project = excluded.project, resume_id = excluded.resume_id,
           started_at = excluded.started_at, updated_at = excluded.updated_at,
           summary = excluded.summary, mtime = excluded.mtime, size = excluded.size,
           readable = excluded.readable, texted = 0",
        params![
            kind.key(),
            id,
            trashed,
            head.project,
            head.resume_id,
            head.started_at,
            head.updated_at,
            head.summary,
            file.mtime,
            file.size,
            readable
        ],
    )
    .map(drop)
    .map_err(sql)
}

/// Titel und durchsuchbarer Text eines Eintrags.
fn text_of(kind: Kind, path: &Path) -> Option<(String, String)> {
    let bytes = fs::read(path).ok()?;
    let mut parts: Vec<String> = Vec::new();
    let mut add = |text: String| {
        // Das Ergebnis wiederholt meist die letzte Antwort.
        if !text.trim().is_empty() && parts.last() != Some(&text) {
            parts.push(text);
        }
    };
    let title = match kind {
        Kind::Session => {
            let record: SessionRecord = serde_json::from_slice(&bytes).ok()?;
            for entry in record.entries {
                match entry {
                    Entry::Task { text, .. } | Entry::Text { text } => add(text),
                    Entry::Tool { detail, .. } => add(detail),
                    Entry::Result { summary, .. } => add(summary),
                    Entry::Notice { .. } | Entry::Request { .. } | Entry::Reset { .. } => {}
                }
            }
            record.title
        }
        Kind::Flow => {
            let record: FlowRecord = serde_json::from_slice(&bytes).ok()?;
            add(record.goal);
            for event in record.events {
                match event {
                    FlowEvent::Plan { text } => add(text),
                    FlowEvent::Phase { detail, .. } | FlowEvent::Activity { detail, .. } => {
                        add(detail)
                    }
                    FlowEvent::Retry { reason, .. } => add(reason),
                    FlowEvent::Finished {
                        summary, branch, ..
                    } => {
                        add(summary);
                        add(branch.unwrap_or_default());
                    }
                    FlowEvent::Check { .. }
                    | FlowEvent::Hidden { .. }
                    | FlowEvent::Alarms { .. }
                    | FlowEvent::Proof { .. }
                    | FlowEvent::Limit { .. }
                    | FlowEvent::Resumed { .. } => {}
                }
            }
            record.title
        }
    };
    // Die Steuerzeichen markieren später Fundstellen.
    let body = parts.join("\n").replace([OPEN, CLOSE, '\0'], " ");
    Some((title, body))
}

/// Suchwörter; Text in Anführungszeichen bleibt zusammen.
pub(super) fn words(query: &str) -> Vec<String> {
    let mut words = Vec::new();
    for (i, part) in query
        .replace('\0', " ")
        .split(['"', '„', '“', '”'])
        .enumerate()
    {
        if i % 2 == 1 {
            words.push(part.trim().to_string());
        } else {
            words.extend(part.split_whitespace().map(String::from));
        }
    }
    words.retain(|w| !w.is_empty());
    words.truncate(12);
    words
}

fn like(word: &str) -> String {
    word.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Schneidet die Stelle aus, an der die meisten Suchwörter beieinander stehen.
fn snippet(marked: &str, words: &[String]) -> Vec<SnippetPart> {
    let mut chars: Vec<(char, bool)> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut hit = false;
    for c in marked.chars() {
        match c {
            OPEN => {
                hit = true;
                starts.push(chars.len());
            }
            CLOSE => hit = false,
            c => chars.push((if c.is_whitespace() { ' ' } else { c }, hit)),
        }
    }
    if starts.is_empty() {
        // Nur kurze Wörter: die erste Stelle von Hand suchen.
        let plain: Vec<char> = chars
            .iter()
            .map(|(c, _)| c.to_lowercase().next().unwrap_or(*c))
            .collect();
        for word in words {
            let word: Vec<char> = word.to_lowercase().chars().collect();
            if let Some(at) = plain.windows(word.len()).position(|w| w == word) {
                chars[at..at + word.len()]
                    .iter_mut()
                    .for_each(|c| c.1 = true);
                starts.push(at);
            }
        }
        starts.sort_unstable();
    }
    let distinct = |from: usize| -> usize {
        let to = (from + SNIPPET - BEFORE).min(chars.len());
        let mut seen: Vec<String> = Vec::new();
        let mut current = String::new();
        for (c, hit) in &chars[from..to] {
            if *hit {
                current.extend(c.to_lowercase());
            } else if !current.is_empty() {
                let done = std::mem::take(&mut current);
                if !seen.contains(&done) {
                    seen.push(done);
                }
            }
        }
        seen.len() + usize::from(!current.is_empty())
    };
    // Bei sehr vielen Fundstellen reichen die ersten.
    let mut best: Option<(usize, usize)> = None;
    for &start in starts.iter().take(200) {
        let score = distinct(start);
        if best.is_none_or(|(top, _)| score > top) {
            best = Some((score, start));
        }
    }
    let Some((_, start)) = best else {
        return Vec::new();
    };
    let mut from = start.saturating_sub(BEFORE);
    // Nicht mitten im Wort beginnen.
    if from > 0 {
        from = (from..start)
            .find(|i| chars[*i].0 == ' ')
            .map_or(from, |i| i + 1);
    }
    let to = (from + SNIPPET).min(chars.len());
    let mut parts: Vec<SnippetPart> = Vec::new();
    if from > 0 {
        parts.push(SnippetPart {
            text: "… ".into(),
            hit: false,
        });
    }
    for (c, hit) in &chars[from..to] {
        match parts.last_mut() {
            Some(last) if last.hit == *hit => {
                if *c != ' ' || !last.text.ends_with(' ') {
                    last.text.push(*c);
                }
            }
            _ => parts.push(SnippetPart {
                text: c.to_string(),
                hit: *hit,
            }),
        }
    }
    if to < chars.len() {
        parts.push(SnippetPart {
            text: " …".into(),
            hit: false,
        });
    }
    parts
}
