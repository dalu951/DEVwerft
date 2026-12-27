//! Wandelbares Design für die Software, die Nutzer mit Devwerft bauen
//! (ADR-0041). Jedes Projekt mit Oberfläche trägt in `design/design.json` die
//! Wahl des Nutzers. Daraus entstehen `design/tokens.css` und
//! `design/tokens.json`. Der Code des Projekts nennt nur Variablen, nie feste
//! Farben oder Schriften, deshalb lässt sich das Aussehen jederzeit wechseln.

mod adjust;
mod brief;
mod choice;
mod color;
mod store;
mod tokens;
mod usage;

use std::io;

pub use adjust::{Knob, adjust};
pub use brief::{brief, migrate_brief, wish_brief};
pub use choice::{
    Density, DesignChoice, Font, MAX_RADIUS, Mode, Motion, Overrides, Shadow, Style, TextSize,
    Tint, Width, styles,
};
pub(crate) use color::on;
pub use color::{Rgb, contrast};
pub use store::{
    CHOICE_FILE, CSS_FILE, DESIGN_DIR, DesignVersion, JSON_FILE, SaveResult, history, load, save,
    sync, write,
};
pub use tokens::{ContrastProblem, TokenSet, Tokens, Value, contrast_problems, css, derive, dtcg};
pub use usage::{FileUsage, Usage, usage};

#[derive(Debug, thiserror::Error)]
pub enum DesignError {
    #[error("Die Design-Datei design/design.json ist ungültig: {0}")]
    Invalid(String),
    #[error(
        "In design/tokens.css steht etwas Eigenes, das DEVwerft nicht übernehmen kann ({0}). \
         Verschiebe es in eine andere CSS-Datei."
    )]
    HandEdited(String),
    #[error("Der Ordner „design“ führt aus dem Projekt heraus.")]
    Outside,
    #[error("Das Design konnte nicht gespeichert werden: {0}")]
    Io(#[from] io::Error),
}
