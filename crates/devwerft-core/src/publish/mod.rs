//! Fertige Produkte veröffentlichen (ADR-0044).
//!
//! - [`prepare`] baut aus einem gesicherten Stand die fertigen Dateien und
//!   prüft sie. Dabei verlässt nichts den Rechner.
//! - [`Host`] ist ein Ziel: [`Netlify`] oder der eigene [`Webspace`]. Es bekommt
//!   genau die vorbereiteten Dateien, nachdem der Mensch zugestimmt hat.
//! - `homescreen` gibt der Seite Name und Symbol für den Startbildschirm (ADR-0109).
//! - `offline` lässt die Seite nach dem ersten Besuch auch ohne Internet aufgehen (ADR-0119).
//! - [`PublishStore`] merkt sich, was wo online ist.

mod homescreen;
mod host;
mod model;
mod netlify;
mod offline;
mod prepare;
mod webspace;

pub(crate) use host::title;
pub use host::{Host, PublishError, Reach, reach};
pub(crate) use model::RELEASES_KEPT;
pub use model::{Publication, PublishStore, Release, Target, WebspaceTarget};
pub use netlify::Netlify;
pub use offline::Offline;
pub use prepare::{
    Obstacle, Site, SiteFile, bill_of_commit, changed_since, export, inspect_access, prepare,
    prepare_local,
};
pub(crate) use prepare::{only_a_page, packages_at, page_folder};
pub use webspace::{Webspace, connect};
