//! Die Projektleitung (ADR-0110): Ein Agent spricht mit dem Menschen und verteilt
//! Arbeit an bis zu zehn Threads. Jeder arbeitet in seiner Arbeitskopie, wird
//! geprüft, bessert nach und wird übernommen.
//!
//! Dass zwei Threads nie dieselbe Datei bearbeiten, entscheidet [`Board`], nicht
//! das Modell: Bereiche überschneiden sich nie, und was ein Thread außerhalb
//! seines Bereichs ändert, muss er vor dem Übernehmen anmelden.

mod afar;
mod area;
mod board;
mod pace;
mod plan;
mod store;
mod work;

pub use afar::Glance;
pub use area::Area;
pub use board::{
    AT_ONCE, Board, Call, Due, Ending, FOLLOW_UPS, Message, Place, Settings, Sort, Speaker, State,
    Taken, Thread,
};
pub use pace::{Paced, Slot, Slots};
pub use plan::{Draft, Plan, brief, read, think};
pub use store::{LeadError, LeadStore};
pub use work::{Crew, FOREIGN_FILES, Office, Stage, Turn, carry_out, discard, sweep};
