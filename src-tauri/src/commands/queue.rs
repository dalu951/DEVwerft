//! Nachsteuern, während der Agent arbeitet (ADR-0070): Nachrichten einreihen,
//! umordnen, zurückziehen und sofort sagen. Die Nachrichten stehen im Verlauf der
//! Sitzung; abgeschickt werden sie in [`super::sessions`].

use devwerft_core::attachments::Selection;
use devwerft_core::history::{HistoryStore, QueueError, Queued, SessionRecord, message_id};
use tauri::{AppHandle, State};

use super::history::history_dir;
use super::sessions::Sessions;

/// Ändert die Warteschlange einer Sitzung, ob sie läuft oder nicht, und
/// speichert sie sofort.
fn edit<T>(
    app: &AppHandle,
    sessions: &Sessions,
    history_id: &str,
    change: impl FnOnce(&mut SessionRecord) -> Result<T, QueueError>,
) -> Result<T, String> {
    let store = HistoryStore::new(&history_dir(app)?);
    // Die Sperre bleibt, bis gespeichert ist: Sonst könnte die Sitzung
    // inzwischen mit dem alten Stand starten.
    let map = sessions.live.lock().map_err(|e| e.to_string())?;
    if let Some(live) = map.get(history_id) {
        let mut live = live.lock().map_err(|e| e.to_string())?;
        let done = change(&mut live.record).map_err(|e| e.to_string())?;
        store.save(&live.record).map_err(|e| e.to_string())?;
        live.tell_queue();
        return Ok(done);
    }
    let mut record = store.load(history_id).map_err(|e| e.to_string())?;
    let done = change(&mut record).map_err(|e| e.to_string())?;
    store.save(&record).map_err(|e| e.to_string())?;
    Ok(done)
}

/// Reiht eine Nachricht hinter dem laufenden Auftrag ein und nennt ihre ID.
/// `None`, wenn der Agent gerade fertig geworden ist: Dann ist sie ein gewöhnlicher Auftrag.
#[tauri::command]
pub async fn session_queue_add(
    app: AppHandle,
    history_id: String,
    text: String,
    attachments: Option<Selection>,
    sessions: State<'_, Sessions>,
) -> Result<Option<String>, String> {
    let live = {
        let map = sessions.live.lock().map_err(|e| e.to_string())?;
        map.get(&history_id).cloned()
    };
    let Some(live) = live else { return Ok(None) };
    let mut live = live.lock().map_err(|e| e.to_string())?;
    if live.over {
        return Ok(None);
    }
    let id = message_id();
    live.record
        .enqueue(&id, &text, attachments.as_ref())
        .map_err(|e| e.to_string())?;
    HistoryStore::new(&history_dir(&app)?)
        .save(&live.record)
        .map_err(|e| e.to_string())?;
    live.tell_queue();
    Ok(Some(id))
}

/// Setzt eine Nachricht an die Stelle `to`.
#[tauri::command]
pub async fn session_queue_move(
    app: AppHandle,
    history_id: String,
    id: String,
    to: usize,
    sessions: State<'_, Sessions>,
) -> Result<Vec<Queued>, String> {
    edit(&app, &sessions, &history_id, |record| {
        record.reorder(&id, to)?;
        Ok(record.queue.clone())
    })
}

/// Zieht eine Nachricht zurück, solange der Agent sie nicht hat.
pub(super) fn withdraw(
    app: &AppHandle,
    sessions: &Sessions,
    history_id: &str,
    id: &str,
) -> Result<Vec<Queued>, String> {
    edit(app, sessions, history_id, |record| {
        record.withdraw(id)?;
        Ok(record.queue.clone())
    })
}

#[tauri::command]
pub async fn session_queue_remove(
    app: AppHandle,
    history_id: String,
    id: String,
    sessions: State<'_, Sessions>,
) -> Result<Vec<Queued>, String> {
    withdraw(&app, &sessions, &history_id, &id)
}

/// Sagt dem Agenten eine wartende Nachricht sofort, mitten in der Arbeit. Sie
/// verlässt die Warteschlange erst, wenn er sie gelesen hat.
#[tauri::command]
pub async fn session_queue_say(
    history_id: String,
    id: String,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    let live = {
        let map = sessions.live.lock().map_err(|e| e.to_string())?;
        map.get(&history_id).cloned()
    };
    let live = live.ok_or("Der Agent ist schon fertig.")?;
    // Erst vormerken, damit die Bestätigung nicht vorher ankommt. Gesagt wird
    // ohne die Sperre: Wer dem Agenten antwortet, hält die andere und wartet auf
    // diese.
    let (process, text) = {
        let mut live = live.lock().map_err(|e| e.to_string())?;
        let text = live.record.sayable(&id).map_err(|e| e.to_string())?;
        let text = text.to_string();
        live.record.mark_said(&id, true);
        live.tell_queue();
        (live.process, text)
    };
    let said = sessions.say(process, &id, &text);
    if said.is_err() {
        let mut live = live.lock().map_err(|e| e.to_string())?;
        live.record.mark_said(&id, false);
        live.tell_queue();
    }
    said
}
