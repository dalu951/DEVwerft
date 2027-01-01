//! Modell-Backends: eigene oder abonnierte Modelle hinter einem OpenAI- oder
//! Anthropic-kompatiblen Endpunkt (ADR-0014). Devwerft speichert nur die
//! Verbindungsdaten, nie Eingaben oder Antworten. Schlüssel liegen im
//! Schlüsselbund des Betriebssystems.

mod check;
mod env;
mod error;
mod light;
pub mod local;
mod probe;
mod profile;
mod store;

pub use check::{
    CheckEvent, CheckStep, Finding, GOOD_CONTEXT, Grade, MIN_CONTEXT, ModelCheck, ModelLimits,
    ServerKind, StepKind, check, sees_images,
};
pub use env::{HarnessEnv, MODEL_KEY_VAR, accepted_apis, harness_env};
pub use error::ModelError;
pub use light::{CODEX_CATALOG, has_lighter, lighter};
pub use probe::{ProbeResult, Usage, probe, usage};
pub use profile::{ApiKind, ModelProfile, NewProfile, keyless, normalize_base_url};
pub use store::{ModelSettings, ModelStore};
