//! Womit ein Agent angemeldet ist und was der Anbieter damit erlaubt (ADR-0081).
//! Manche Abos gelten nur für Arbeit, bei der jemand dabei ist. Läufe ohne
//! Aufsicht (Automationen, CI-Wächter, Vorgemerktes …) gehen dann an ein Modell,
//! das der Mensch dafür gewählt hat, oder sie unterbleiben.
//!
//! Von Zugangsdaten interessiert hier nur die Art. Kein Schlüssel verlässt
//! [`detect`], auch nicht in Fehlermeldungen oder im Protokoll.

mod detect;
mod files;
mod rules;

pub use detect::{
    Look, claude_status, helper_login, own_model, plan_at, profile_login, read_login,
};
pub use rules::{Rule, Stance, rule_for};

use serde::Serialize;

use crate::harness::HarnessKind;
use crate::models::{ModelProfile, ModelSettings, harness_env};

/// Art der Anmeldung, nie die Zugangsdaten selbst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Login {
    /// Claude Pro, Max, Team …
    ClaudePlan,
    ChatGpt,
    KimiPlan,
    /// „Coding Plan“ oder „Token Plan“ von Alibaba Cloud und QwenCloud.
    AlibabaPlan,
    QwenAccount,
    GoogleAccount,
    /// Abrechnung nach Verbrauch.
    ApiKey,
    /// Bedrock, Vertex AI und Ähnliches.
    Cloud,
    /// Ein Server im eigenen Rechner oder Netz.
    OwnServer,
    /// Nicht angemeldet oder nicht zu erkennen.
    Unknown,
}

impl Login {
    pub fn label(self) -> &'static str {
        match self {
            Login::ClaudePlan => "Claude-Abo",
            Login::ChatGpt => "ChatGPT-Konto",
            Login::KimiPlan => "Kimi-Abo",
            Login::AlibabaPlan => "Alibaba-Abo (Coding Plan oder Token Plan)",
            Login::QwenAccount => "Qwen-Konto",
            Login::GoogleAccount => "Google-Konto",
            Login::ApiKey => "API-Schlüssel",
            Login::Cloud => "Cloud-Zugang",
            Login::OwnServer => "eigener Server",
            Login::Unknown => "unbekannte Anmeldung",
        }
    }
}

/// Ob beim Start ein Mensch dabei ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    /// Der Mensch hat diesen Lauf gerade selbst angestoßen.
    Present,
    /// Zeitplan, Ereignis oder Vormerkung haben ihn gestartet.
    Alone,
}

/// Ein Vergleich von Modellen arbeitet viele Aufgaben am Stück ab. Er beginnt
/// zwar von Hand, aber strenge Abos schließen solche Stapel ausdrücklich aus.
pub fn batch(
    settings: &ModelSettings,
    harness: HarnessKind,
    profile: Option<&String>,
    look: &Look<'_>,
) -> Result<(), String> {
    let profile = profile.and_then(|id| settings.profiles.iter().find(|p| &p.id == id));
    let (login, rule) = standing(harness, profile, look);
    if rule.stance != Stance::AttendedOnly {
        return Ok(());
    }
    Err(format!(
        "Der Anbieter erlaubt mit dieser Anmeldung ({}) keine Vergleiche, bei denen viele Aufgaben am Stück laufen. Wähle ein Modell mit API-Schlüssel oder ein eigenes.",
        login.label()
    ))
}

/// Ein Lauf ohne Aufsicht, den der Anbieter nicht erlaubt.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.explain())]
pub struct Barred {
    pub harness: HarnessKind,
    pub login: Login,
    pub rule: Rule,
}

impl Barred {
    fn explain(&self) -> String {
        let agent = self.harness.label();
        let login = self.login.label();
        let reason = match self.rule.stance {
            Stance::Unknown => format!(
                "DEVwerft erkennt nicht, womit {agent} angemeldet ist, und startet ihn deshalb nicht ohne dich."
            ),
            Stance::Unclear => format!(
                "{agent} startet mit dieser Anmeldung ({login}) nicht ohne dich, weil der Anbieter solche Läufe nicht klar erlaubt."
            ),
            _ => format!(
                "{agent} startet mit dieser Anmeldung ({login}) nicht ohne dich, weil der Anbieter nur Arbeit erlaubt, bei der jemand dabei ist."
            ),
        };
        if crate::models::accepted_apis(self.harness).is_empty() {
            format!(
                "{reason} Melde ihn mit einem API-Schlüssel an oder wähle einen anderen Agenten."
            )
        } else {
            format!(
                "{reason} Unter „Modelle“ kannst du ein anderes Modell für Läufe ohne Aufsicht wählen."
            )
        }
    }
}

/// Anmeldung und Regel für einen Lauf mit `profile` (`None`: eigene Anmeldung).
pub fn standing(
    harness: HarnessKind,
    profile: Option<&ModelProfile>,
    look: &Look<'_>,
) -> (Login, Rule) {
    let login = match profile {
        Some(profile) => profile_login(harness, profile, look),
        None => read_login(harness, look),
    };
    // Unteragenten können an einem anderen Konto hängen, das Strengere zählt.
    let login = helper_login(harness, look)
        .filter(|helper| !rule_for(harness, *helper).alone())
        .unwrap_or(login);
    (login, rule_for(harness, login))
}

/// Profile, die dieser Agent ohne Aufsicht nutzen dürfte.
pub fn detours<'s>(
    settings: &'s ModelSettings,
    harness: HarnessKind,
    look: &Look<'_>,
) -> Vec<&'s ModelProfile> {
    settings
        .profiles
        .iter()
        .filter(|p| harness_env(harness, p, "x").is_ok())
        .filter(|p| standing(harness, Some(p), look).1.alone())
        .collect()
}

/// Das Profil, mit dem der Agent startet (`None`: eigene Anmeldung). Ohne
/// Aufsicht führt der Weg notfalls zu dem Modell, das der Mensch dafür gewählt
/// hat. Von selbst sucht DEVwerft keines aus: Es könnte Geld kosten und den
/// Code an einen anderen Anbieter schicken.
pub fn route(
    settings: &ModelSettings,
    harness: HarnessKind,
    watch: Watch,
    look: &Look<'_>,
) -> Result<Option<String>, Barred> {
    let find = |id: &String| settings.profiles.iter().find(|p| &p.id == id);
    let chosen = settings.use_for.get(&harness);
    let usual = Ok(chosen.cloned());
    if watch == Watch::Present {
        return usual;
    }
    let profile = chosen.and_then(find);
    if chosen.is_some() && profile.is_none() {
        // Das gewählte Profil fehlt. Den Grund nennt das Laden des Profils.
        return usual;
    }
    let (login, rule) = standing(harness, profile, look);
    if rule.alone() {
        return usual;
    }
    settings
        .alone
        .get(&harness)
        .and_then(find)
        .filter(|p| standing(harness, Some(p), look).1.alone())
        .map(|p| Some(p.id.clone()))
        .ok_or(Barred {
            harness,
            login,
            rule,
        })
}
