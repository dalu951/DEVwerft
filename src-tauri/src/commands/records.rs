//! Einträge eines Produkts ansehen und berichtigen (ADR-0134). Nur für die
//! Oberfläche an diesem Rechner: Weder das Handy noch ein Agent kommt hierher,
//! und Fehler stehen nie im Protokoll, denn darin könnten Einträge stehen.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use devwerft_core::vault::Vault;
use devwerft_core::vault::table::{Entry, Page, Query, Records, Safety, Table, TableError, Target};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::journey::{known, reserve_briefly, vault};

fn records(app: &AppHandle, project: &Path) -> Result<Records, String> {
    known(app, project)?;
    Records::of(project).ok_or_else(|| TableError::Unknown.to_string())
}

async fn read<T: Send + 'static>(
    app: AppHandle,
    project: PathBuf,
    work: impl FnOnce(&Records) -> Result<T, TableError> + Send + 'static,
) -> Result<T, String> {
    blocking(move || work(&records(&app, &project)?).map_err(|e| e.to_string())).await
}

/// Ändert, solange niemand sonst im Projekt arbeitet. Das laufende Produkt stört nicht.
async fn write(
    app: AppHandle,
    project: PathBuf,
    work: impl FnOnce(&Records, &Safety, &Vault) -> Result<(), TableError> + Send + 'static,
) -> Result<(), String> {
    blocking(move || {
        let records = records(&app, &project)?;
        let slot = reserve_briefly(&app, &project)?;
        let done = work(&records, &app.state::<Safety>(), &vault(&app, &project)?);
        // Meldet der Oberfläche auch gleich den neuen Stand.
        drop(slot);
        done.map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn records_tables(app: AppHandle, project: PathBuf) -> Result<Vec<Table>, String> {
    read(app, project, Records::tables).await
}

#[tauri::command]
pub async fn records_page(app: AppHandle, project: PathBuf, query: Query) -> Result<Page, String> {
    read(app, project, move |r| r.page(&query)).await
}

#[tauri::command]
pub async fn records_entry(
    app: AppHandle,
    project: PathBuf,
    table: String,
    id: String,
) -> Result<Entry, String> {
    read(app, project, move |r| r.entry(&table, &id)).await
}

/// Was beim Löschen noch verschwände. Ändert nichts.
#[tauri::command]
pub async fn records_attached(
    app: AppHandle,
    project: PathBuf,
    target: Target,
) -> Result<BTreeMap<String, u64>, String> {
    read(app, project, move |r| r.attached(&target)).await
}

#[tauri::command]
pub async fn records_change(
    app: AppHandle,
    project: PathBuf,
    target: Target,
    values: BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    write(app, project, move |r, safety, vault| {
        r.change(&target, &values, safety, vault)
    })
    .await
}

#[tauri::command]
pub async fn records_delete(
    app: AppHandle,
    project: PathBuf,
    target: Target,
) -> Result<(), String> {
    write(app, project, move |r, safety, vault| {
        r.delete(&target, safety, vault)
    })
    .await
}
