//! Diktieren auf dem Gerät (ADR-0074): Das Mikrofon schreibt nur in den
//! Arbeitsspeicher, whisper.cpp macht daraus Text, danach ist die Aufnahme weg.
//! Ins Netz geht nur der einmalige Download des Sprachmodells.
#![cfg_attr(not(test), warn(clippy::print_stderr))]

mod audio;
mod dictation;
mod error;
mod microphone;
mod model;
mod recognizer;

pub use audio::{MAX_RATE, MIN_RATE, RATE, Tape, resample};
pub use dictation::{Dictation, Progress};
pub use error::SpeechError;
pub use microphone::{Microphone, Open, SystemMicrophone};
pub use model::{Models, SpeechModel, catalog, voice};
pub use recognizer::{Job, Language, ModelFiles, Recognizer, Whisper, supported};
