//! Probelauf im echten Browser (ADR-0063). Tests und Builds beweisen nicht,
//! dass ein Mensch etwas sieht. Dieses Modul öffnet das fertige Produkt so,
//! wie es ein Besucher täte, klickt jede Funktion einmal durch und hält das
//! Ergebnis mit Bildern fest.
//!
//! - [`find_browser`] nimmt einen vorhandenen Browser, [`fetch`] lädt auf
//!   Wunsch einen nach.
//! - [`Route`] ist ein Klickweg. Der Agent schlägt ihn vor, ausgeführt und
//!   beurteilt wird er hier, ohne Modell.
//! - [`kept`] liest bestandene Klickwege aus dem Projekt. Sie gelten als
//!   dauerhafte Tests (ADR-0125).
//! - [`Usability`] sagt, wo das Produkt Menschen aussperrt: automatische Regeln
//!   und ein Durchgang nur mit der Tastatur (ADR-0072).
//! - [`Shot`] hält fest, wie die Startseite aussieht, damit eine ungewollte
//!   Änderung daran auffällt (ADR-0138).
//! - [`Weight`] sagt, wie viel die Startseite am Handy lädt und wie lange das bei
//!   langsamem Netz dauert (ADR-0155).
//! - `live` sieht eine veröffentlichte Seite an, ohne dort etwas zu hinterlassen
//!   (ADR-0136).
//! - `portrait` macht ein Bild der Startseite zum Weitergeben, ohne Netz (ADR-0158).
//! - [`visit`] ist ein ganzer Besuch: Produkt bereitstellen, ansehen, abbauen.

pub(crate) mod browser;
mod fetch;
mod find;
mod keep;
mod live;
mod model;
pub(crate) mod page;
pub(crate) mod portrait;
mod route;
pub(crate) mod serve;
pub(crate) mod sight;
pub(crate) mod stage;
mod usable;
pub(crate) mod visit;
mod weigh;

pub use fetch::{FetchError, Source, WebSource, fetch};
pub use find::find_browser;
pub(crate) use keep::parse as parse_kept;
pub use keep::{KEPT, follow, keep, kept};
pub(crate) use live::{Seen, look_at};
pub use model::{
    DIR, Failure, FailureKind, Fault, FaultKind, Report, Shown, Unseen, picture_file, save,
};
pub use route::{Answer, Proposal, Route, Step, parse_routes};
pub(crate) use route::{Guarded, ask_again, ask_routes};
pub use sight::{Area, Shot, View};
pub use usable::{Barrier, BarrierKind, Place, Usability};
pub use visit::{Look, Tried, Visit, visit, visit_with};
pub use weigh::{Light, Load, Weight};
