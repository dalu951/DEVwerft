//! Fertige Produkte veröffentlichen (ADR-0044).
//!
//! - [`prepare`] baut aus einem gesicherten Stand die fertigen Dateien und
//!   prüft sie. Dabei verlässt nichts den Rechner.
//! - [`Host`] ist ein Ziel: [`Netlify`] oder der eigene [`Webspace`]. Es bekommt
//!   genau die vorbereiteten Dateien, nachdem der Mensch zugestimmt hat.
//! - [`PublishStore`] merkt sich, was wo online ist.

mod host;
mod model;
mod netlify;
mod prepare;
mod webspace;

pub(crate) use host::title;
pub use host::{Host, PublishError, Reach, reach};
pub use model::{Publication, PublishStore, Release, Target, WebspaceTarget};
pub use netlify::Netlify;
pub(crate) use prepare::page_folder;
pub use prepare::{
    Obstacle, Site, SiteFile, bill_of_commit, changed_since, export, inspect_access, prepare,
};
pub use webspace::{Webspace, connect};
