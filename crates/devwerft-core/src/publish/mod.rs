//! Fertige Produkte veröffentlichen (ADR-0044).
//!
//! - [`prepare`] baut aus einem gesicherten Stand die fertigen Dateien und
//!   prüft sie. Dabei verlässt nichts den Rechner.
//! - [`Host`] ist ein Ziel: [`Netlify`], der eigene [`Webspace`] oder für Produkte mit
//!   Konten der eigene [`Server`] (ADR-0163). Es bekommt
//!   genau die vorbereiteten Dateien, nachdem der Mensch zugestimmt hat.
//! - [`go_live`] überträgt, sieht online nach und holt notfalls die vorige Fassung
//!   zurück (ADR-0136).
//! - `draft` zeigt eine Fassung erst unter einer eigenen Adresse, bevor alle sie sehen (ADR-0151).
//! - `homescreen` gibt der Seite Name und Symbol für den Startbildschirm (ADR-0109).
//! - `offline` lässt die Seite nach dem ersten Besuch auch ohne Internet aufgehen (ADR-0119).
//! - [`shield`] sucht Lücken in dem, was online steht, und hält die Korrektur bereit (ADR-0162).
//!   `shipped` sagt, welche fremden Pakete überhaupt hinausgehen.
//! - [`PublishStore`] merkt sich, was wo online ist.

mod draft;
mod exchange;
mod homescreen;
mod host;
mod live;
mod model;
mod netlify;
mod offline;
mod prepare;
mod server;
pub mod shield;
mod shipped;
mod ssh;
mod webspace;

pub use draft::{Draft, DraftShelf, Entries, show_draft, withdraw_draft};
pub use exchange::{Consent, Outcome, Stage, go_live};
pub(crate) use host::title;
pub use host::{Before, Host, PublishError};
pub use live::{Doubt, Eyes, Flaw, Sight, Visitor, Wanted};
pub(crate) use model::RELEASES_KEPT;
pub use model::{Kept, Publication, PublishStore, Release, Setback, Target, WebspaceTarget};
pub use netlify::Netlify;
pub use offline::Offline;
pub use prepare::{
    Obstacle, Site, SiteFile, bill_of_commit, changed_since, export, inspect_access, prepare,
    prepare_local,
};
pub(crate) use prepare::{only_a_page, packages_at, page_folder};
pub use server::{
    Busy, Checkup, Engine, Naming, Server, ServerTarget, Step, check, connect as connect_server,
    greet, invite, set_up,
};
pub use webspace::{Webspace, connect};
