//! Befehle für die MCP-Verwaltung (ADR-0022). Server werden in die Dateien
//! der Agenten eingetragen; geheime Werte liegen im Schlüsselbund und werden
//! beim Start einer Sitzung als Umgebungsvariablen gesetzt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use devwerft_core::ecc::{SystemRunner, locate_package_root};
use devwerft_core::forge::SecretStore;
use devwerft_core::harness::HarnessKind;
use devwerft_core::mcp::{
    CatalogEntry, ConfigFiles, McpError, McpScope, McpServer, Placement, ServerOverview, Transport,
    builtin_catalog, header_var, load_catalog, overview, remove_server, secret_ref, write_server,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;

#[derive(Debug, Serialize)]
pub struct McpOverview {
    pub servers: Vec<ServerOverview>,
    pub catalog: Vec<CatalogEntry>,
}

fn files(app: &AppHandle) -> Result<ConfigFiles, String> {
    app.path()
        .home_dir()
        .map(ConfigFiles::new)
        .map_err(|err| err.to_string())
}

pub(crate) fn index_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("mcp-secrets.json"))
        .map_err(|err| err.to_string())
}

fn keychain_key(var: &str) -> String {
    format!("mcp:{var}")
}

fn read_index(file: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Legt geheime Werte im Schlüsselbund ab und merkt sich ihre Namen.
pub(crate) fn store_secrets(file: &Path, secrets: &[(String, String)]) -> Result<(), String> {
    if secrets.is_empty() {
        return Ok(());
    }
    let mut index = read_index(file);
    for (var, value) in secrets {
        Keyring
            .set(&keychain_key(var), value)
            .map_err(|err| err.to_string())?;
        index.insert(var.clone());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
    }
    let json = serde_json::to_string_pretty(&index).map_err(|err| err.to_string())?;
    std::fs::write(file, json).map_err(|err| err.to_string())
}

/// Geheime Werte der MCP-Server für eine Sitzung (für `session_start` und
/// `flow_start`). Fehlende Einträge werden übersprungen.
pub fn session_secrets(app: &AppHandle) -> Vec<(String, String)> {
    let Ok(file) = index_file(app) else {
        return Vec::new();
    };
    read_index(&file)
        .into_iter()
        .filter_map(|var| {
            let value = Keyring.get(&keychain_key(&var)).ok().flatten()?;
            Some((var, value))
        })
        .collect()
}

/// Eigene Einträge zuerst, dann der Katalog aus ECC (falls installiert).
fn full_catalog() -> Vec<CatalogEntry> {
    let mut catalog = builtin_catalog();
    let ecc = locate_package_root(&SystemRunner)
        .and_then(|root| load_catalog(&root).ok())
        .unwrap_or_default();
    let own: Vec<String> = catalog.iter().map(|e| e.id.clone()).collect();
    catalog.extend(ecc.into_iter().filter(|e| !own.contains(&e.id)));
    catalog
}

#[tauri::command]
pub async fn mcp_overview(app: AppHandle, project: Option<PathBuf>) -> Result<McpOverview, String> {
    let files = files(&app)?;
    blocking(move || {
        let servers = overview(&files, project.as_deref())?;
        let catalog = full_catalog();
        Ok::<_, McpError>(McpOverview { servers, catalog })
    })
    .await
}

fn install(
    files: &ConfigFiles,
    server: &McpServer,
    targets: &[HarnessKind],
    scope: McpScope,
    project: Option<&Path>,
) -> Result<(), String> {
    if targets.is_empty() {
        return Err("Wähle mindestens einen Agenten.".into());
    }
    let mut failed = Vec::new();
    for &harness in targets {
        if let Err(err) = write_server(files, &SystemRunner, harness, scope, project, server) {
            failed.push(format!("{}: {err}", harness.label()));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// Richtet einen Server aus dem Katalog ein.
#[tauri::command]
pub async fn mcp_add_catalog(
    app: AppHandle,
    id: String,
    name: String,
    values: BTreeMap<String, String>,
    targets: Vec<HarnessKind>,
    scope: McpScope,
    project: Option<PathBuf>,
) -> Result<(), String> {
    let files = files(&app)?;
    let index = index_file(&app)?;
    blocking(move || {
        let entry = full_catalog()
            .into_iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| format!("„{id}“ steht nicht im Katalog."))?;
        let (server, secrets) = entry.fill(&name, &values).map_err(|e| e.to_string())?;
        store_secrets(&index, &secrets)?;
        install(&files, &server, &targets, scope, project.as_deref())
    })
    .await
}

/// Richtet einen eigenen Server ein. `secret_env` sind geheime Umgebungs-
/// variablen, `token` ein geheimer Bearer-Token für HTTP-Server.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn mcp_add_custom(
    app: AppHandle,
    server: McpServer,
    secret_env: BTreeMap<String, String>,
    token: Option<String>,
    targets: Vec<HarnessKind>,
    scope: McpScope,
    project: Option<PathBuf>,
) -> Result<(), String> {
    let files = files(&app)?;
    let index = index_file(&app)?;
    blocking(move || {
        let mut server = server;
        let mut secrets = Vec::new();
        match &mut server.transport {
            Transport::Stdio { env, .. } => {
                for (key, value) in secret_env {
                    if value.trim().is_empty() {
                        continue;
                    }
                    env.insert(key.clone(), secret_ref(&key));
                    secrets.push((key, value));
                }
            }
            Transport::Http { headers, .. } => {
                if let Some(token) = token.filter(|t| !t.trim().is_empty()) {
                    let var = header_var(&server.name, "Authorization");
                    headers.insert(
                        "Authorization".into(),
                        format!("Bearer {}", secret_ref(&var)),
                    );
                    secrets.push((var, token));
                }
            }
        }
        store_secrets(&index, &secrets)?;
        install(&files, &server, &targets, scope, project.as_deref())
    })
    .await
}

/// Entfernt einen Server an den angegebenen Stellen.
#[tauri::command]
pub async fn mcp_remove(
    app: AppHandle,
    name: String,
    placements: Vec<Placement>,
    project: Option<PathBuf>,
) -> Result<(), String> {
    let files = files(&app)?;
    blocking(move || {
        let mut failed = Vec::new();
        for place in placements {
            if let Err(err) = remove_server(
                &files,
                &SystemRunner,
                place.harness,
                place.scope,
                project.as_deref(),
                &name,
            ) {
                failed.push(format!("{}: {err}", place.harness.label()));
            }
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed.join("\n"))
        }
    })
    .await
}
