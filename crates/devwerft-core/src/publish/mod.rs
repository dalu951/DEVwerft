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
//! - `sharing` sorgt für Titel, Beschreibung und Bild beim Teilen, `links` findet Verweise ins
//!   Leere (ADR-0158).
//! - [`shield`] sucht Lücken in dem, was online steht, und hält die Korrektur bereit (ADR-0162).
//!   `shipped` sagt, welche fremden Pakete überhaupt hinausgehen.
//! - [`PublishStore`] merkt sich, was wo online ist.

mod draft;
mod exchange;
mod homescreen;
mod host;
mod links;
mod live;
mod markup;
mod model;
mod netlify;
mod offline;
mod prepare;
mod server;
mod sharing;
pub mod shield;
mod shipped;
mod ssh;
mod webspace;

pub use draft::{Draft, DraftShelf, Entries, show_draft, withdraw_draft};
pub use exchange::{Consent, Outcome, Stage, go_live};
pub(crate) use host::title;
pub use host::{Before, Host, PublishError};
pub use links::DeadLink;
pub use live::{Doubt, Eyes, Flaw, Sight, Visitor, Wanted};
pub(crate) use model::RELEASES_KEPT;
pub use model::{
    CopyNews, Kept, Publication, PublishStore, Release, Setback, Target, WebspaceTarget,
};
pub use netlify::Netlify;
pub use offline::Offline;
pub use prepare::{
    Obstacle, Site, SiteFile, bill_of_commit, changed_since, export, inspect_access, prepare,
    prepare_local, prepare_pictured,
};
pub(crate) use prepare::{only_a_page, packages_at, page_folder};
pub use server::{
    Busy, Checkup, CopyKind, Engine, Naming, Server, ServerCopies, ServerCopy, ServerTarget, Step,
    Trouble, bring_back, check, connect as connect_server, copies, download, greet, guard_off,
    guard_read, guard_set, guard_test_mail, hand_back, invite, set_up,
};
pub use sharing::{Camera, Gaps, Picture, Preview};
pub use webspace::{Webspace, connect};
