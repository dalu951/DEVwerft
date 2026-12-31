pub mod archive;
pub mod attachments;
pub mod automation;
pub mod autopilot;
pub mod awake;
pub mod backup;
pub mod care;
pub mod checkpoints;
pub mod checks;
pub mod ciwatch;
pub mod damaged;
pub mod design;
pub mod diagnostics;
pub mod ecc;
pub mod evals;
pub mod explain;
pub mod files;
pub mod flow;
pub mod forge;
pub mod git;
pub mod git_sync;
pub mod health;
pub mod history;
pub mod hunks;
pub mod hunt;
pub mod ideas;
pub mod inbox;
pub mod journey;
pub mod keys;
pub mod lead;
pub mod leaks;
pub mod learn;
pub mod licenses;
pub mod link;
pub mod local_models;
pub mod logins;
pub mod mcp;
pub mod models;
pub mod own_server;
pub mod packages;
pub mod parallel;
pub mod preview;
pub mod project;
pub mod projects;
pub mod proof;
pub mod publish;
pub mod queue;
pub mod records;
pub mod remote;
pub mod research;
pub mod resume;
pub mod review;
pub mod roadmap;
pub mod sandbox;
pub mod security_watch;
pub mod server_copies;
pub mod server_guard;
pub mod sessions;
pub mod setup;
pub mod share;
pub mod shield;
pub mod skills;
pub mod space;
pub mod speech;
pub mod suggest;
pub mod system;
pub mod takeover;
pub mod talks;
pub mod taste;
pub mod terminal;
pub mod toolbox;
pub mod trust;
pub mod updates;
pub mod upgrade;
pub mod uptime;

/// Führt blockierende Arbeit außerhalb des UI-Threads aus und wandelt Fehler
/// in Text für die Oberfläche um.
pub async fn blocking<T, E, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    E: std::fmt::Display + Send + 'static,
    F: FnOnce() -> Result<T, E> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| format!("Abgebrochen: {err}"))?
        .map_err(|err| err.to_string())
}
