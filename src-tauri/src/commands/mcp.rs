//! Befehle für die MCP-Verwaltung (ADR-0022). Server werden in die Dateien
//! der Agenten eingetragen; geheime Werte liegen im Schlüsselbund und werden
//! beim Start einer Sitzung gezielt als Umgebungsvariablen gesetzt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use devwerft_core::ecc::{SystemRunner, locate_package_root};
use devwerft_core::forge::SecretStore;
use devwerft_core::harness::HarnessKind;
use devwerft_core::mcp::{
    CatalogEntry, ConfigFiles, McpError, McpScope, McpServer, Placement, ServerOverview, Transport,
    builtin_catalog, header_var, is_safe_secret_env, load_catalog, overview, remove_server,
    secret_ref, secret_vars, write_server,
};
use devwerft_core::trust;
use devwerft_core::url::validate_http_url;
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

fn write_index(file: &Path, index: &BTreeSet<String>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(index).map_err(|err| err.to_string())?;
    devwerft_core::storage::write_atomic(file, json.as_bytes()).map_err(|err| err.to_string())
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
    write_index(file, &index)
}

/// Löscht geheime Werte aus dem Schlüsselbund und entfernt ihre Namen aus dem Index.
pub(crate) fn remove_secret_names(file: &Path, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let mut index = read_index(file);
    let mut changed = false;
    for var in names {
        Keyring
            .delete(&keychain_key(var))
            .map_err(|err| err.to_string())?;
        changed |= index.remove(var);
    }
    if changed {
        write_index(file, &index)?;
    }
    Ok(())
}

/// Berechnet die Variablennamen, die ein gegebener Agent im Projekt tatsächlich referenziert.
fn referenced_vars(
    servers: &[ServerOverview],
    harness: HarnessKind,
    index: &BTreeSet<String>,
) -> BTreeSet<String> {
    servers
        .iter()
        .filter(|entry| entry.placements.iter().any(|p| p.harness == harness))
        .flat_map(|entry| secret_vars(&entry.server))
        .filter(|var| index.contains(var))
        .collect()
}

/// Geheime Werte der MCP-Server, die für genau diesen Agenten im Projekt
/// eingerichtet sind (für `session_start` und `flow_start`).
pub fn session_secrets(
    app: &AppHandle,
    harness: HarnessKind,
    workdir: &Path,
) -> Vec<(String, String)> {
    let (Ok(file), Ok(cfg)) = (index_file(app), files(app)) else {
        return Vec::new();
    };
    let index = read_index(&file);
    if index.is_empty() {
        return Vec::new();
    }
    let Ok(servers) = overview(&cfg, Some(workdir)) else {
        return Vec::new();
    };
    referenced_vars(&servers, harness, &index)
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
    // Der Mensch trägt den Server gerade selbst ein (ADR-0051).
    trust::keep(project, || {
        for &harness in targets {
            if let Err(err) = write_server(files, &SystemRunner, harness, scope, project, server) {
                failed.push(format!("{}: {err}", harness.label()));
            }
        }
    });
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// Richtet einen Server aus dem Katalog ein. Geheimnisse werden erst nach
/// erfolgreicher Installation gespeichert.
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
        install(&files, &server, &targets, scope, project.as_deref())?;
        store_secrets(&index, &secrets)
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
                    if !is_safe_secret_env(&key) {
                        return Err(format!(
                            "Der Variablenname „{key}“ ist aus Sicherheitsgründen nicht erlaubt."
                        ));
                    }
                    env.insert(key.clone(), secret_ref(&key));
                    secrets.push((key, value));
                }
            }
            Transport::Http { url, headers } => {
                validate_http_url(url, false, true).map_err(|err| err.to_string())?;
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
        install(&files, &server, &targets, scope, project.as_deref())?;
        store_secrets(&index, &secrets)
    })
    .await
}

/// Entfernt einen Server an den angegebenen Stellen und räumt nicht mehr
/// referenzierte Geheimnisse aus Schlüsselbund und Index auf.
#[tauri::command]
pub async fn mcp_remove(
    app: AppHandle,
    name: String,
    placements: Vec<Placement>,
    project: Option<PathBuf>,
) -> Result<(), String> {
    let files = files(&app)?;
    let index = index_file(&app)?;
    blocking(move || {
        let before = overview(&files, project.as_deref()).unwrap_or_default();
        let candidate_vars: BTreeSet<String> = before
            .iter()
            .filter(|entry| entry.server.name == name)
            .flat_map(|entry| secret_vars(&entry.server))
            .collect();

        let mut failed = Vec::new();
        trust::keep(project.as_deref(), || {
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
        });

        if failed.is_empty() && !candidate_vars.is_empty() {
            let after = overview(&files, project.as_deref()).unwrap_or_default();
            let still_used: BTreeSet<String> = after
                .iter()
                .flat_map(|entry| secret_vars(&entry.server))
                .collect();
            let orphan_vars: Vec<String> = candidate_vars
                .into_iter()
                .filter(|v| !still_used.contains(v))
                .collect();
            let _ = remove_secret_names(&index, &orphan_vars);
        }

        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed.join("\n"))
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::mcp::McpServer;

    #[test]
    fn filtert_session_secrets_nach_agent_und_server() {
        let mut index = BTreeSet::new();
        index.insert("DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION".to_string());
        index.insert("NOTION_API_KEY".to_string());

        let servers = vec![ServerOverview {
            name: "notion".into(),
            summary: "npx".into(),
            server: McpServer {
                name: "notion".into(),
                transport: Transport::Stdio {
                    command: "npx".into(),
                    args: vec![],
                    env: BTreeMap::from([("NOTION_API_KEY".into(), "${NOTION_API_KEY}".into())]),
                },
            },
            placements: vec![Placement {
                harness: HarnessKind::Claude,
                scope: McpScope::User,
            }],
            secret_vars: vec!["NOTION_API_KEY".into()],
        }];

        let claude = referenced_vars(&servers, HarnessKind::Claude, &index);
        assert_eq!(claude, BTreeSet::from(["NOTION_API_KEY".to_string()]));
        let codex = referenced_vars(&servers, HarnessKind::Codex, &index);
        assert!(codex.is_empty());
    }
}
