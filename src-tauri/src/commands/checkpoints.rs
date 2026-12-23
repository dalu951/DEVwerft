//! In jeder freien Sitzung zurückgehen und abzweigen (ADR-0075).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use devwerft_core::checkpoint::{CheckpointError, Checkpoints, Outlook};
use devwerft_core::diagnostics;
use devwerft_core::harness::HarnessKind;
use devwerft_core::history::handoff::{Language, State as ProjectState, branch_brief};
use devwerft_core::history::{Archive, Entry, HistoryStore, SessionRecord};
use devwerft_core::project::{Block, belongs_to};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::history::{history_dir, now, project_of};
use super::projects::Agents;
use super::sessions::{PARALLEL, Sessions};

/// Unter Linux sperrt `sandbox::policy` diesen Ordner für Agenten.
const FOLDER: &str = "sitzungsstaende";

pub(super) fn store(app: &AppHandle) -> Result<Checkpoints, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(Checkpoints::new(&dir.join(FOLDER)))
}

/// Hält die Dateien vor einem Auftrag fest.
pub async fn take(
    app: &AppHandle,
    workdir: &Path,
    session: &str,
) -> Result<Option<String>, String> {
    let store = store(app)?;
    let (workdir, session) = (workdir.to_path_buf(), session.to_string());
    let made = blocking(move || store.create(&workdir, &session, now())).await;
    if let Err(err) = &made {
        diagnostics::fault("Stand vor dem Auftrag nicht festgehalten", err);
    }
    made
}

/// Räumt Stände weg, deren Sitzung es nicht mehr gibt.
pub fn sweep(app: &AppHandle, archive: &Archive) {
    let done = store(app).and_then(|store| {
        let known = archive.session_ids().map_err(|e| e.to_string())?;
        store.sweep(&known, now()).map_err(|e| e.to_string())
    });
    if let Err(err) = done {
        diagnostics::fault("Stände nicht aufgeräumt", err);
    }
}

/// Löscht die Stände der Sitzungen, die nicht mehr im Verlauf oder Papierkorb
/// stehen.
pub fn forget(app: &AppHandle, archive: &Archive, sessions: HashSet<String>) {
    let done = store(app).and_then(|store| {
        let left = archive.session_ids().map_err(|e| e.to_string())?;
        let gone = sessions.difference(&left).cloned().collect();
        store.forget(&gone).map_err(|e| e.to_string())
    });
    if let Err(err) = done {
        diagnostics::fault("Stände nicht gelöscht", err);
    }
}

/// Die Sitzung, falls einer ihrer Einträge diesen Stand nennt.
fn session(app: &AppHandle, id: &str, checkpoint: &str) -> Result<SessionRecord, String> {
    let record = HistoryStore::new(&history_dir(app)?)
        .load(id)
        .map_err(|e| e.to_string())?;
    if record.knows(checkpoint) {
        Ok(record)
    } else {
        Err("Diesen Stand gibt es nicht mehr.".into())
    }
}

#[derive(serde::Serialize)]
pub struct Look {
    #[serde(flatten)]
    files: Outlook,
    /// Ein Produkt mit eigenen Daten: Dafür ist das Zurückgehen in „Mein
    /// Produkt“ gemacht (ADR-0069).
    has_data: bool,
}

/// Was ein Zurücksetzen änderte.
#[tauri::command]
pub async fn checkpoint_outlook(
    app: AppHandle,
    history_id: String,
    checkpoint: String,
) -> Result<Look, String> {
    blocking(move || {
        let record = session(&app, &history_id, &checkpoint)?;
        let files = store(&app)?
            .outlook(&record.project, &history_id, &checkpoint)
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(Look {
            files,
            has_data: Block::of(&record.project).is_some(),
        })
    })
    .await
}

/// Setzt die Dateien zurück und liefert den Eintrag, der das im Verlauf zeigt.
#[tauri::command]
pub async fn checkpoint_restore(
    app: AppHandle,
    history_id: String,
    checkpoint: String,
) -> Result<Entry, String> {
    blocking(move || {
        let record = session(&app, &history_id, &checkpoint)?;
        if app.state::<Sessions>().live_ids().contains(&history_id) {
            return Err("Hier arbeitet gerade ein Agent. Halte ihn zuerst an.".to_string());
        }
        let project = project_of(&record.project);
        let busy = app
            .state::<Arc<Agents>>()
            .list()
            .iter()
            .any(|a| a.kind != PARALLEL && belongs_to(&project, &a.workdir));
        if busy {
            return Err(
                "In diesem Projekt arbeitet gerade ein Agent. Warte, bis er fertig ist, oder halte ihn an."
                    .into(),
            );
        }
        let before = store(&app)?
            .restore(&record.project, &history_id, &checkpoint, now());
        let (before, failed) = match before {
            Ok(before) => (before, None),
            // Auch dann muss der Stand von eben erreichbar bleiben.
            Err(err) => match &err {
                CheckpointError::Halfway { safe, .. } => (safe.clone(), Some(err.to_string())),
                _ => return Err(err.to_string()),
            },
        };
        // Neu lesen: Inzwischen kann sich die Warteschlange geändert haben.
        let mut record = session(&app, &history_id, &checkpoint)?;
        let entry = record
            .reset(&checkpoint, &before, now())
            .map_err(|e| e.to_string())?;
        HistoryStore::new(&history_dir(&app)?)
            .save(&record)
            .map_err(|e| e.to_string())?;
        failed.map_or(Ok(entry), Err)
    })
    .await
}

#[derive(serde::Serialize)]
pub struct Branch {
    project: PathBuf,
    harness: HarnessKind,
    brief: String,
}

/// Kurzfassung für eine neue Sitzung, die vor diesem Auftrag abzweigt.
/// `discarded`: Die Dateien stehen schon wieder auf diesem Stand.
#[tauri::command]
pub async fn checkpoint_branch(
    app: AppHandle,
    history_id: String,
    checkpoint: String,
    discarded: bool,
    language: Language,
) -> Result<Branch, String> {
    blocking(move || {
        let record = session(&app, &history_id, &checkpoint)?;
        let mut state = ProjectState::of(&record.project, record.started_at);
        if discarded
            && let Some(state) = &mut state
            && let Some(head) = store(&app)?.head(&record.project, &history_id, &checkpoint)
        {
            state.discard_after(&head);
        }
        let brief = branch_brief(&record, &checkpoint, state.as_ref(), language)
            .ok_or("Diesen Auftrag gibt es nicht mehr.")?;
        Ok::<_, String>(Branch {
            brief,
            harness: record.harness,
            project: record.project,
        })
    })
    .await
}
