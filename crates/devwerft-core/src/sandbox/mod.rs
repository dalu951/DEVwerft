//! Agenten abgeschottet starten (ADR-0043). Agenten und alles, was aus ihrer
//! Arbeit heraus läuft (Tests, Builds), sehen nur das Projekt, Werkzeuge und
//! ihre eigene Anmeldung. Passwörter, Schlüssel und andere Ordner bleiben
//! unsichtbar. Genutzt wird, was das Betriebssystem mitbringt:
//!
//! - Linux: bubblewrap, ersatzweise Landlock
//! - macOS: Seatbelt (`sandbox-exec`)
//! - Windows: eigenes Konto mit eigenen Dateirechten (ADR-0090)
//! - sonst: nur geheime Umgebungsvariablen entfernen
//!
//! Die App ruft einmal [`configure`] auf; danach gilt der Schutz für jeden
//! Start über [`command`], ohne dass Aufrufer daran denken müssen.

#[cfg(any(target_os = "linux", test))]
mod bwrap;
#[cfg(any(windows, test))]
mod crates;
mod detect;
mod env;
mod finish;
#[cfg(target_os = "linux")]
mod landlock;
mod launch;
mod net;
mod policy;
#[cfg(any(target_os = "macos", test))]
mod seatbelt;
mod settings;
mod tree;
#[cfg(windows)]
mod windows;

pub use detect::{Level, detect, nests, recheck};
pub(crate) use env::is_secret;
pub use finish::{Finished, Stopped, finish};
pub(crate) use finish::{GRACE, finish_gently};
pub use launch::{
    Fence, Job, Reach, Sandbox, command, command_reaching, configure, fence, filters_net,
    replaces_own_sandbox,
};
pub use net::NetRules;
pub use policy::{Access, Policy, PolicyInput};
pub(crate) use policy::{is_broad, is_secret_place, project_of};
pub use settings::{ExtraFolder, ProjectSandbox, SandboxError, SandboxStore};
#[cfg(windows)]
pub(crate) use tree::kill_tree;
pub(crate) use tree::{Tree, spawn};
pub use tree::{ending, outlast, stop_all};
#[cfg(windows)]
pub use windows::{play_role, remove, setup};
