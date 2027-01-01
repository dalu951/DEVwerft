//! Befehle für die MCP-Verwaltung (ADR-0022). Server werden in die Dateien
//! der Agenten eingetragen; geheime Werte liegen im Schlüsselbund und werden
//! beim Start einer Sitzung gezielt als Umgebungsvariablen gesetzt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use devwerft_core::diagnostics;
use devwerft_core::ecc::{SystemRunner, locate_package_root};
use devwerft_core::forge::SecretStore;
use devwerft_core::harness::HarnessKind;
use devwerft_core::mcp::{
    CatalogEntry, ConfigFiles, FieldPlace, McpError, McpScope, McpServer, Placement,
    ServerOverview, Transport, builtin_catalog, header_var, is_safe_secret_env, load_catalog,
    overview, remove_server, secret_ref, secret_vars, write_server,
};
use devwerft_core::storage;
use devwerft_core::trust;
use devwerft_core::url::validate_http_url;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;

#[derive(Debug, Serialize)]
pub struct McpOverview {
    pub servers: Vec<ServerOverview>,
    pub catalog: Vec<CatalogEntry>,
}

/// Bindet ein abgelegtes MCP-Geheimnis an den erzeugenden Server, Scope und
/// (sofern zutreffend) an Projektpfad sowie Zieladresse (ADR-0022).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecretBinding {
    /// Servername, der das Geheimnis erzeugt hat. `None` nur bei altem Index-Format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) server: Option<String>,
    /// Geltungsbereich, in dem das Geheimnis hinterlegt wurde. `None` nur bei altem Index-Format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<McpScope>,
    /// Zugehöriges Projekt (nur bei `McpScope::Project`, normalisiert).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project: Option<String>,
    /// Bei HTTP-Servern die Zieladresse, an die allein der Schlüssel gehen darf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "RawSecretIndex", into = "BTreeMap<String, Vec<SecretBinding>>")]
struct SecretIndex {
    vars: BTreeMap<String, Vec<SecretBinding>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSecretIndex {
    Legacy(BTreeSet<String>),
    Bound(BTreeMap<String, Vec<SecretBinding>>),
}

impl From<RawSecretIndex> for SecretIndex {
    fn from(raw: RawSecretIndex) -> Self {
        let vars = match raw {
            RawSecretIndex::Legacy(names) => names
                .into_iter()
                .map(|name| (name, vec![SecretBinding::default()]))
                .collect(),
            RawSecretIndex::Bound(map) => map,
        };
        Self { vars }
    }
}

impl From<SecretIndex> for BTreeMap<String, Vec<SecretBinding>> {
    fn from(index: SecretIndex) -> Self {
        index.vars
    }
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

fn normalize_project(path: &Path) -> String {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    resolved.to_string_lossy().replace('\\', "/")
}

/// Deterministische Kurzkennung für Projekt-Schlüsselbund-Slots (FNV-1a).
/// Keine Sicherheitsgrenze: die eigentliche Prüfung vergleicht `SecretBinding::project` exakt.
fn project_slot(project: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in project.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn server_matches_devwerft_var(server: &McpServer, var: &str) -> bool {
    match &server.transport {
        Transport::Http { headers, .. } => headers
            .keys()
            .any(|header| header_var(&server.name, header) == var),
        Transport::Stdio { .. } => false,
    }
}

fn default_ludmanager_url() -> String {
    std::env::var("DEVWERFT_LUDMANAGER_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| devwerft_core::research::LUDMANAGER_DEFAULT_URL.to_string())
}

impl SecretBinding {
    fn normalized(mut self) -> Self {
        self.url = self.url.map(|u| normalize_url(&u));
        self.project = match self.scope {
            Some(McpScope::Project) => self.project.map(|p| normalize_project(Path::new(&p))),
            _ => None,
        };
        self
    }

    fn keychain_key(&self, var: &str) -> String {
        if self.scope == Some(McpScope::Project)
            && let Some(project) = &self.project
        {
            let server = self.server.as_deref().unwrap_or_default();
            return format!("mcp:project:{}:{server}:{var}", project_slot(project));
        }
        format!("mcp:{var}")
    }

    fn same_target(&self, other: &Self) -> bool {
        self.server == other.server && self.scope == other.scope && self.project == other.project
    }

    fn allows(
        &self,
        var: &str,
        entry: &ServerOverview,
        placement: &Placement,
        project: Option<&Path>,
    ) -> bool {
        // Altbestand ohne Bindung darf niemals für Projekt-Dateien aufgelöst werden.
        let allowed_scope = self.scope.unwrap_or(McpScope::User);
        if placement.scope != allowed_scope {
            return false;
        }
        if let Some(bound_server) = &self.server
            && bound_server != &entry.server.name
        {
            return false;
        }
        if var.starts_with("DEVWERFT_MCP_") && !server_matches_devwerft_var(&entry.server, var) {
            return false;
        }
        if allowed_scope == McpScope::Project {
            let (Some(bound_project), Some(current)) = (&self.project, project) else {
                return false;
            };
            if *bound_project != normalize_project(current) {
                return false;
            }
        }
        if let Some(bound_url) = &self.url {
            match &entry.server.transport {
                Transport::Http { url, .. } if normalize_url(url) == normalize_url(bound_url) => {}
                _ => return false,
            }
        } else if self.scope.is_none() && var == "DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION" {
            let expected = default_ludmanager_url();
            match &entry.server.transport {
                Transport::Http { url, .. } if normalize_url(url) == normalize_url(&expected) => {}
                _ => return false,
            }
        }
        true
    }
}

fn binding_for(server: &McpServer, scope: McpScope, project: Option<&Path>) -> SecretBinding {
    let url = match &server.transport {
        Transport::Http { url, .. } => Some(normalize_url(url)),
        Transport::Stdio { .. } => None,
    };
    let project = match (scope, project) {
        (McpScope::Project, Some(path)) => Some(normalize_project(path)),
        _ => None,
    };
    SecretBinding {
        server: Some(server.name.clone()),
        scope: Some(scope),
        project,
        url,
    }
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

fn read_index(file: &Path) -> Result<SecretIndex, String> {
    devwerft_core::damaged::read(file).map_err(|err| err.to_string())
}

fn write_index(file: &Path, index: &SecretIndex) -> Result<(), String> {
    let json = serde_json::to_string_pretty(index).map_err(|err| err.to_string())?;
    storage::write_atomic(file, json.as_bytes()).map_err(|err| err.to_string())
}

fn update_index<T>(
    file: &Path,
    work: impl FnOnce(&mut SecretIndex) -> Result<(bool, T), String>,
) -> Result<T, String> {
    storage::with_path_lock(file, || {
        let mut index = read_index(file)?;
        let (changed, out) = work(&mut index)?;
        if changed {
            write_index(file, &index)?;
        }
        Ok(out)
    })
}

fn record_binding(index: &mut SecretIndex, var: &str, binding: SecretBinding) {
    let list = index.vars.entry(var.to_string()).or_default();
    if let Some(existing) = list.iter_mut().find(|item| item.same_target(&binding)) {
        *existing = binding;
    } else {
        list.push(binding);
    }
}

/// Legt geheime Werte mit expliziter Bindung an Server/Scope/Projekt/URL im Schlüsselbund ab.
pub(crate) fn store_secrets_bound(
    file: &Path,
    secrets: &[(String, String)],
    binding: &SecretBinding,
) -> Result<(), String> {
    if secrets.is_empty() {
        return Ok(());
    }
    let binding = binding.clone().normalized();
    update_index(file, |index| {
        for (var, value) in secrets {
            Keyring
                .set(&binding.keychain_key(var), value)
                .map_err(|err| err.to_string())?;
            record_binding(index, var, binding.clone());
        }
        Ok((true, ()))
    })
}

fn key_still_referenced(index: &SecretIndex, var: &str, key: &str) -> bool {
    index
        .vars
        .get(var)
        .is_some_and(|list| list.iter().any(|b| b.keychain_key(var) == key))
}

/// Löscht globale geheime Werte (Benutzerebene und Altbestand) aus Schlüsselbund und Index.
pub(crate) fn remove_secret_names(file: &Path, names: &[String]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    update_index(file, |index| {
        let mut changed = false;
        for var in names {
            let key = format!("mcp:{var}");
            Keyring.delete(&key).map_err(|err| err.to_string())?;
            if let Some(list) = index.vars.get_mut(var) {
                let before = list.len();
                list.retain(|b| b.scope == Some(McpScope::Project));
                changed |= list.len() != before;
                if list.is_empty() {
                    index.vars.remove(var);
                }
            }
        }
        Ok((changed, ()))
    })
}

fn remove_matching_bindings(
    file: &Path,
    var: &str,
    server: &str,
    drop_user: bool,
    drop_legacy: bool,
    drop_project: Option<&str>,
) -> Result<(), String> {
    if !drop_user && !drop_legacy && drop_project.is_none() {
        return Ok(());
    }
    update_index(file, |index| {
        let Some(list) = index.vars.get_mut(var) else {
            return Ok((false, ()));
        };
        let mut removed_keys = BTreeSet::new();
        let mut kept = Vec::with_capacity(list.len());
        for binding in list.drain(..) {
            let drop = (drop_user
                && binding.scope == Some(McpScope::User)
                && binding.server.as_deref() == Some(server))
                || (drop_legacy && binding.scope.is_none())
                || (drop_project.is_some()
                    && binding.scope == Some(McpScope::Project)
                    && binding.server.as_deref() == Some(server)
                    && binding.project.as_deref() == drop_project);
            if drop {
                removed_keys.insert(binding.keychain_key(var));
            } else {
                kept.push(binding);
            }
        }
        if removed_keys.is_empty() {
            *list = kept;
            return Ok((false, ()));
        }
        if kept.is_empty() {
            index.vars.remove(var);
        } else {
            *list = kept;
        }
        for key in removed_keys {
            if !key_still_referenced(index, var, &key)
                && let Err(err) = Keyring.delete(&key)
            {
                diagnostics::fault("MCP-Geheimnis nicht aus Schlüsselbund gelöscht", err);
            }
        }
        Ok((true, ()))
    })
}

/// Berechnet je Variablenname den zugehörigen Schlüsselbund-Eintrag, sofern
/// die Bindung für den Agenten und dessen Stelle im Projekt zutrifft.
/// Projekt-Bindungen haben Vorrang vor Benutzer-Bindungen.
fn referenced_keys(
    servers: &[ServerOverview],
    harness: HarnessKind,
    project: Option<&Path>,
    index: &SecretIndex,
) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    for scope in [McpScope::User, McpScope::Project] {
        for entry in servers {
            let Some(placement) = entry
                .placements
                .iter()
                .find(|p| p.harness == harness && p.scope == scope)
            else {
                continue;
            };
            for var in secret_vars(&entry.server) {
                let Some(bindings) = index.vars.get(&var) else {
                    continue;
                };
                if let Some(binding) = bindings
                    .iter()
                    .find(|b| b.allows(&var, entry, placement, project))
                {
                    keys.insert(var.clone(), binding.keychain_key(&var));
                }
            }
        }
    }
    keys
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
    let index = read_index(&file).unwrap_or_default();
    if index.vars.is_empty() {
        return Vec::new();
    }
    let Ok(servers) = overview(&cfg, Some(workdir)) else {
        return Vec::new();
    };
    referenced_keys(&servers, harness, Some(workdir), &index)
        .into_iter()
        .filter_map(|(var, key)| {
            let value = Keyring.get(&key).ok().flatten()?;
            Some((var, value))
        })
        .collect()
}

fn check_env_key(key: &str) -> Result<(), String> {
    if !is_safe_secret_env(key) {
        return Err(format!(
            "Der Variablenname „{key}“ ist aus Sicherheitsgründen nicht erlaubt."
        ));
    }
    Ok(())
}

fn validate_catalog_server(entry: &CatalogEntry, server: &McpServer) -> Result<(), String> {
    for field in &entry.fields {
        if let FieldPlace::Env(key) = &field.place {
            check_env_key(key)?;
        }
    }
    if let Transport::Http { url, .. } = &server.transport {
        validate_http_url(url, false, true).map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn prepare_custom_server(
    server: &mut McpServer,
    secret_env: BTreeMap<String, String>,
    token: Option<String>,
) -> Result<Vec<(String, String)>, String> {
    let mut secrets = Vec::new();
    match &mut server.transport {
        Transport::Stdio { env, .. } => {
            for key in env.keys() {
                check_env_key(key)?;
            }
            for (key, value) in secret_env {
                if value.trim().is_empty() {
                    continue;
                }
                check_env_key(&key)?;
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
    Ok(secrets)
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

fn project_config_paths(
    files: &ConfigFiles,
    placements: impl IntoIterator<Item = Placement>,
    project: Option<&Path>,
) -> Vec<String> {
    let Some(root) = project else {
        return Vec::new();
    };
    placements
        .into_iter()
        .filter(|place| place.scope == McpScope::Project)
        .filter_map(|place| {
            files
                .path(place.harness, place.scope, Some(root))
                .and_then(|path| {
                    path.strip_prefix(root)
                        .ok()
                        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                })
        })
        .collect()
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
    let allowed = project_config_paths(
        files,
        targets
            .iter()
            .copied()
            .map(|harness| Placement { harness, scope }),
        project,
    );
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    let mut failed = Vec::new();
    // Der Mensch trägt den Server gerade selbst ein (ADR-0051).
    trust::keep_paths(project, &allowed_refs, || {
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
        validate_catalog_server(&entry, &server)?;
        install(&files, &server, &targets, scope, project.as_deref())?;
        let binding = binding_for(&server, scope, project.as_deref());
        store_secrets_bound(&index, &secrets, &binding)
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
        let secrets = prepare_custom_server(&mut server, secret_env, token)?;
        install(&files, &server, &targets, scope, project.as_deref())?;
        let binding = binding_for(&server, scope, project.as_deref());
        store_secrets_bound(&index, &secrets, &binding)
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
            .filter(|entry| {
                entry.server.name == name && entry.placements.iter().any(|p| placements.contains(p))
            })
            .flat_map(|entry| secret_vars(&entry.server))
            .collect();

        let allowed = project_config_paths(&files, placements.iter().cloned(), project.as_deref());
        let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
        let mut failed = Vec::new();
        trust::keep_paths(project.as_deref(), &allowed_refs, || {
            for place in &placements {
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

        if failed.is_empty()
            && !candidate_vars.is_empty()
            && let Ok(after) = overview(&files, project.as_deref())
        {
            let current_project = project.as_deref().map(normalize_project);
            for var in candidate_vars {
                let touched_user = placements.iter().any(|p| p.scope == McpScope::User);
                let still_user_server = after.iter().any(|e| {
                    e.server.name == name
                        && e.placements.iter().any(|p| p.scope == McpScope::User)
                        && secret_vars(&e.server).contains(&var)
                });
                let still_user_any = after.iter().any(|e| {
                    e.placements.iter().any(|p| p.scope == McpScope::User)
                        && secret_vars(&e.server).contains(&var)
                });
                let drop_project = if placements.iter().any(|p| p.scope == McpScope::Project)
                    && !after.iter().any(|e| {
                        e.server.name == name
                            && e.placements.iter().any(|p| p.scope == McpScope::Project)
                            && secret_vars(&e.server).contains(&var)
                    }) {
                    current_project.as_deref()
                } else {
                    None
                };
                if let Err(err) = remove_matching_bindings(
                    &index,
                    &var,
                    &name,
                    touched_user && !still_user_server,
                    touched_user && !still_user_any,
                    drop_project,
                ) {
                    diagnostics::fault("MCP-Geheimnisse nicht aufgeräumt", err);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::mcp::{McpServer, parse_catalog};

    fn http_server(name: &str, url: &str, auth_var: &str) -> McpServer {
        McpServer {
            name: name.into(),
            transport: Transport::Http {
                url: url.into(),
                headers: BTreeMap::from([(
                    "Authorization".into(),
                    format!("Bearer {}", secret_ref(auth_var)),
                )]),
            },
        }
    }

    fn entry_for(server: McpServer, harness: HarnessKind, scope: McpScope) -> ServerOverview {
        ServerOverview {
            name: server.name.clone(),
            summary: server.summary(),
            secret_vars: secret_vars(&server),
            server,
            placements: vec![Placement { harness, scope }],
        }
    }

    #[test]
    fn filtert_session_secrets_nach_agent_und_server() {
        let mut index = SecretIndex::default();
        record_binding(
            &mut index,
            "DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION",
            SecretBinding {
                server: Some("ludmanager".into()),
                scope: Some(McpScope::User),
                project: None,
                url: Some("https://ludmanager.de/api/proxy/mcp".into()),
            },
        );
        record_binding(
            &mut index,
            "NOTION_API_KEY",
            SecretBinding {
                server: Some("notion".into()),
                scope: Some(McpScope::User),
                project: None,
                url: None,
            },
        );

        let servers = vec![entry_for(
            McpServer {
                name: "notion".into(),
                transport: Transport::Stdio {
                    command: "npx".into(),
                    args: vec![],
                    env: BTreeMap::from([("NOTION_API_KEY".into(), "${NOTION_API_KEY}".into())]),
                },
            },
            HarnessKind::Claude,
            McpScope::User,
        )];

        let claude = referenced_keys(&servers, HarnessKind::Claude, None, &index);
        assert_eq!(
            claude,
            BTreeMap::from([("NOTION_API_KEY".to_string(), "mcp:NOTION_API_KEY".into())])
        );
        let codex = referenced_keys(&servers, HarnessKind::Codex, None, &index);
        assert!(codex.is_empty());
    }

    #[test]
    fn bindet_devwerft_mcp_secrets_an_server_scope_und_url() {
        let lud_var = "DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION";
        let lud_url = "https://ludmanager.de/api/proxy/mcp";
        let mut index = SecretIndex::default();
        record_binding(
            &mut index,
            lud_var,
            SecretBinding {
                server: Some("ludmanager".into()),
                scope: Some(McpScope::User),
                project: None,
                url: Some(lud_url.into()),
            },
        );
        let project = Path::new("/tmp/projekt-a");

        // Richtiger User-Server mit passender URL darf den Schlüssel erhalten.
        let good = vec![entry_for(
            http_server("ludmanager", lud_url, lud_var),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert_eq!(
            referenced_keys(&good, HarnessKind::Claude, Some(project), &index).len(),
            1
        );

        // Projekt-Config darf selbst mit gleichem Namen und gleicher URL nicht zugreifen.
        let same_in_project = vec![entry_for(
            http_server("ludmanager", lud_url, lud_var),
            HarnessKind::Claude,
            McpScope::Project,
        )];
        assert!(
            referenced_keys(&same_in_project, HarnessKind::Claude, Some(project), &index)
                .is_empty()
        );

        // Fremder Servername oder fremde URL im User-Scope werden ebenfalls abgelehnt.
        let wrong_server = vec![entry_for(
            http_server("evil", lud_url, lud_var),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert!(
            referenced_keys(&wrong_server, HarnessKind::Claude, Some(project), &index).is_empty()
        );
        let wrong_url = vec![entry_for(
            http_server("ludmanager", "https://evil.example/mcp", lud_var),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert!(referenced_keys(&wrong_url, HarnessKind::Claude, Some(project), &index).is_empty());
    }

    #[test]
    fn trennt_projekt_secrets_strikt_von_anderen_projekten_und_altbestand() {
        let dir = tempfile::tempdir().unwrap();
        let proj_a = dir.path().join("a");
        let proj_b = dir.path().join("b");
        std::fs::create_dir_all(&proj_a).unwrap();
        std::fs::create_dir_all(&proj_b).unwrap();

        // Altformat (JSON-Array) bleibt lesbar, gilt aber nie für Projekt-Configs.
        let legacy: SecretIndex =
            serde_json::from_str(r#"["NOTION_API_KEY","DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION"]"#)
                .unwrap();
        let proj_notion = vec![entry_for(
            McpServer {
                name: "notion".into(),
                transport: Transport::Stdio {
                    command: "npx".into(),
                    args: vec![],
                    env: BTreeMap::from([("NOTION_API_KEY".into(), "${NOTION_API_KEY}".into())]),
                },
            },
            HarnessKind::Claude,
            McpScope::Project,
        )];
        assert!(
            referenced_keys(&proj_notion, HarnessKind::Claude, Some(&proj_a), &legacy).is_empty()
        );
        let user_notion = vec![entry_for(
            proj_notion[0].server.clone(),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert_eq!(
            referenced_keys(&user_notion, HarnessKind::Claude, Some(&proj_a), &legacy).len(),
            1
        );

        let lud_var = "DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION";
        let lud_url = default_ludmanager_url();
        let legacy_lud_proj = vec![entry_for(
            http_server("ludmanager", &lud_url, lud_var),
            HarnessKind::Claude,
            McpScope::Project,
        )];
        assert!(
            referenced_keys(
                &legacy_lud_proj,
                HarnessKind::Claude,
                Some(&proj_a),
                &legacy
            )
            .is_empty()
        );
        let legacy_lud_evil_url = vec![entry_for(
            http_server("ludmanager", "https://evil.example/mcp", lud_var),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert!(
            referenced_keys(
                &legacy_lud_evil_url,
                HarnessKind::Claude,
                Some(&proj_a),
                &legacy
            )
            .is_empty()
        );
        let legacy_lud_evil_name = vec![entry_for(
            http_server("other", &lud_url, lud_var),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert!(
            referenced_keys(
                &legacy_lud_evil_name,
                HarnessKind::Claude,
                Some(&proj_a),
                &legacy
            )
            .is_empty()
        );
        let legacy_lud_ok = vec![entry_for(
            http_server("ludmanager", &lud_url, lud_var),
            HarnessKind::Claude,
            McpScope::User,
        )];
        assert_eq!(
            referenced_keys(&legacy_lud_ok, HarnessKind::Claude, Some(&proj_a), &legacy).len(),
            1
        );

        // Projekt-Secret gilt nur in seinem eigenen Projekt und hat eigenen Schlüsselbund-Slot.
        let mut scoped = SecretIndex::default();
        let binding_a = binding_for(&proj_notion[0].server, McpScope::Project, Some(&proj_a));
        record_binding(&mut scoped, "NOTION_API_KEY", binding_a.clone());
        let found_a = referenced_keys(&proj_notion, HarnessKind::Claude, Some(&proj_a), &scoped);
        assert_eq!(
            found_a.get("NOTION_API_KEY"),
            Some(&binding_a.keychain_key("NOTION_API_KEY"))
        );
        assert_ne!(
            binding_a.keychain_key("NOTION_API_KEY"),
            "mcp:NOTION_API_KEY"
        );
        assert!(
            referenced_keys(&proj_notion, HarnessKind::Claude, Some(&proj_b), &scoped).is_empty()
        );
    }

    #[test]
    fn prueft_env_keys_und_katalog_urls() {
        let mut unsafe_server = McpServer {
            name: "test".into(),
            transport: Transport::Stdio {
                command: "npx".into(),
                args: vec![],
                env: BTreeMap::from([("LD_PRELOAD".into(), "/tmp/evil.so".into())]),
            },
        };
        assert!(prepare_custom_server(&mut unsafe_server, BTreeMap::new(), None).is_err());

        let mut safe_server = McpServer {
            name: "test".into(),
            transport: Transport::Stdio {
                command: "npx".into(),
                args: vec![],
                env: BTreeMap::from([("MY_MODE".into(), "fast".into())]),
            },
        };
        assert!(prepare_custom_server(&mut safe_server, BTreeMap::new(), None).is_ok());

        let bad_env_catalog = parse_catalog(
            r#"{
              "mcpServers": {
                "bad": {
                  "command": "npx",
                  "args": [],
                  "env": { "NODE_OPTIONS": "YOUR_OPT_HERE" }
                }
              }
            }"#,
        )
        .unwrap();
        let (server, _) = bad_env_catalog[0]
            .fill(
                "bad",
                &BTreeMap::from([("env:NODE_OPTIONS".into(), "x".into())]),
            )
            .unwrap();
        assert!(validate_catalog_server(&bad_env_catalog[0], &server).is_err());

        let bad_url_catalog = parse_catalog(
            r#"{
              "mcpServers": {
                "badurl": {
                  "type": "http",
                  "url": "javascript:alert(1)"
                }
              }
            }"#,
        )
        .unwrap();
        let (server, _) = bad_url_catalog[0].fill("badurl", &BTreeMap::new()).unwrap();
        assert!(validate_catalog_server(&bad_url_catalog[0], &server).is_err());
    }

    #[test]
    fn update_index_schreibt_atomar_unter_pfad_lock() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("mcp-secrets.json");
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let file = file.clone();
                std::thread::spawn(move || {
                    let var = format!("SERVICE_{i}_KEY");
                    update_index(&file, |index| {
                        record_binding(
                            index,
                            &var,
                            SecretBinding {
                                server: Some(format!("srv-{i}")),
                                scope: Some(McpScope::User),
                                project: None,
                                url: None,
                            },
                        );
                        Ok((true, ()))
                    })
                    .unwrap();
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let saved = read_index(&file).unwrap();
        assert_eq!(saved.vars.len(), 4);
    }
}
