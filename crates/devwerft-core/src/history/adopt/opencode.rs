//! OpenCode führt seine Gespräche in einer SQLite-Datei. Version 1 und 2
//! teilen sie sich, nutzen darin aber eigene Tabellen.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{Draft, MAX_OFFERS, Offer, detail_of, offer, str_at};
use crate::harness::HarnessKind;

struct Tables {
    session: &'static str,
    /// Nachrichten mit Teilen: ID der Nachricht, Art, Angaben der Nachricht,
    /// Angaben des Teils.
    parts: &'static str,
}

const VERSIONS: [Tables; 2] = [
    Tables {
        session: "session_v2",
        parts: "SELECT m.type, m.data, p.data FROM session_message m
                LEFT JOIN session_part p ON p.message_id = m.id
                WHERE m.session_id = ?1 ORDER BY m.seq, p.ordinal",
    },
    Tables {
        session: "session",
        parts: "SELECT json_extract(m.data, '$.role'), m.data, p.data FROM message m
                LEFT JOIN part p ON p.message_id = m.id
                WHERE m.session_id = ?1 ORDER BY m.time_created, m.id, p.id",
    },
];

fn open(home: &Path) -> Option<Connection> {
    let file = home.join(".local/share/opencode/opencode.db");
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.busy_timeout(Duration::from_secs(2)).ok()?;
    Some(db)
}

pub fn find(home: &Path, project: &Path) -> Vec<Offer> {
    let Some(db) = open(home) else {
        return Vec::new();
    };
    let mut offers: Vec<Offer> = Vec::new();
    for tables in &VERSIONS {
        for (id, headless, modified) in sessions(&db, tables, project).unwrap_or_default() {
            if offers.iter().any(|o| o.id == id) {
                continue;
            }
            if let Ok(mut draft) = conversation(&db, tables, &id) {
                draft.headless = headless;
                draft.cwd = Some(project.to_path_buf());
                offers.extend(offer(HarnessKind::OpenCode, &draft, project, modified));
            }
        }
    }
    offers
}

pub fn read(home: &Path, project: &Path, id: &str) -> Option<Draft> {
    let db = open(home)?;
    VERSIONS.iter().find_map(|tables| {
        sessions(&db, tables, project)
            .ok()?
            .iter()
            .any(|(known, headless, _)| known == id && !headless)
            .then(|| conversation(&db, tables, id).ok())
            .flatten()
    })
}

/// ID, ob ohne Oberfläche gestartet, letzte Änderung.
type Found = (String, bool, i64);

fn sessions(db: &Connection, tables: &Tables, project: &Path) -> rusqlite::Result<Vec<Found>> {
    let real: PathBuf = project
        .canonicalize()
        .unwrap_or_else(|_| project.to_path_buf());
    db.prepare(&format!(
        "SELECT id, permission, time_updated FROM {}
         WHERE directory IN (?1, ?2) AND parent_id IS NULL AND time_archived IS NULL
         ORDER BY time_updated DESC LIMIT {MAX_OFFERS}",
        tables.session
    ))?
    .query_map([project.to_string_lossy(), real.to_string_lossy()], |r| {
        let permission: Option<String> = r.get(1)?;
        // `opencode run` verbietet Rückfragen, die Oberfläche im Terminal nicht.
        let headless = permission.is_some_and(|p| p.contains("\"plan_enter\""));
        Ok((r.get(0)?, headless, r.get::<_, i64>(2)? / 1000))
    })?
    .collect()
}

fn conversation(db: &Connection, tables: &Tables, id: &str) -> rusqlite::Result<Draft> {
    let mut draft = Draft {
        id: id.to_string(),
        ..Draft::default()
    };
    let mut query = db.prepare(tables.parts)?;
    let mut rows = query.query([id])?;
    while let Some(row) = rows.next()? {
        let json = |column| -> rusqlite::Result<Value> {
            let text: Option<String> = row.get(column)?;
            Ok(text
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default())
        };
        let role: Option<String> = row.get(0)?;
        let (message, part) = (json(1)?, json(2)?);
        let created = message.pointer("/time/created").and_then(Value::as_i64);
        draft.at(created.map(|ms| ms / 1000));
        // Von OpenCode ergänzte Texte sind keine Worte des Nutzers.
        if part.get("synthetic") == Some(&Value::Bool(true)) {
            continue;
        }
        let text = str_at(&part, "/text").or_else(|| str_at(&message, "/text"));
        match (role.as_deref(), str_at(&part, "/type")) {
            (Some("user"), None | Some("text")) => draft.task(text.unwrap_or("")),
            (Some("assistant"), Some("text")) => {
                let model = str_at(&message, "/modelID").or_else(|| str_at(&message, "/model/id"));
                draft.uses(model);
                draft.text(text.unwrap_or(""));
            }
            (Some("assistant"), Some("tool")) => {
                let name = str_at(&part, "/tool").or_else(|| str_at(&part, "/name"));
                let call = str_at(&part, "/callID").or_else(|| str_at(&part, "/id"));
                let detail = part.pointer("/state/input").map(detail_of);
                draft.tool(call, name.unwrap_or(""), detail.unwrap_or_default());
                if str_at(&part, "/state/status") == Some("error") {
                    draft.call_failed(call);
                }
            }
            _ => {}
        }
    }
    Ok(draft)
}
