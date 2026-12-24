//! Was die Anbieter erlauben, mit Quelle und Prüfdatum. Alle Quellen wurden im
//! Original gelesen. Ändert sich eine, hier Urteil und Datum anpassen.

use serde::Serialize;

use super::Login;
use crate::harness::HarnessKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stance {
    Allowed,
    /// Der Anbieter verbietet Läufe, bei denen niemand dabei ist.
    AttendedOnly,
    /// Die Bedingungen lassen es offen. Dann gilt das Strengere.
    Unclear,
    /// Die Anmeldung ist nicht erkennbar und könnte ein strenges Abo sein.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub stance: Stance,
    /// Seite des Anbieters, auf der es steht.
    pub source: Option<&'static str>,
    /// Tag der letzten Prüfung (JJJJ-MM-TT).
    pub checked: Option<&'static str>,
}

impl Rule {
    /// Darf der Agent ohne Aufsicht arbeiten?
    pub fn alone(&self) -> bool {
        self.stance == Stance::Allowed
    }
}

const CHECKED: &str = "2026-12-24";

fn stated(stance: Stance, source: &'static str) -> Rule {
    Rule {
        stance,
        source: Some(source),
        checked: Some(CHECKED),
    }
}

pub fn rule_for(harness: HarnessKind, login: Login) -> Rule {
    let plain = |stance| Rule {
        stance,
        source: None,
        checked: None,
    };
    match login {
        // Für Skripte gibt es dort `claude setup-token`, ausdrücklich mit dem Abo.
        Login::ClaudePlan => stated(
            Stance::Allowed,
            "https://code.claude.com/docs/en/authentication",
        ),
        // Empfohlen wird ein API-Schlüssel, das Konto ist beschrieben und erlaubt.
        Login::ChatGpt => stated(
            Stance::Allowed,
            "https://learn.chatgpt.com/docs/non-interactive-mode",
        ),
        Login::KimiPlan => stated(
            Stance::AttendedOnly,
            "https://www.kimi.com/code/docs/en/kimi-code/community-guidelines.html",
        ),
        Login::AlibabaPlan => stated(
            Stance::AttendedOnly,
            "https://www.alibabacloud.com/help/en/model-studio/coding-plan-faq",
        ),
        Login::QwenAccount => stated(
            Stance::Unclear,
            "https://qwenlm.github.io/qwen-code-docs/en/users/configuration/auth/",
        ),
        // „running the unmodified Antigravity CLI in headless mode (agy -p) […] is
        // permitted“, seit dem 1. Dezember 2026 auch in den Bedingungen (ADR-0093).
        Login::GoogleAccount if harness == HarnessKind::Antigravity => {
            stated(Stance::Allowed, "https://antigravity.google/docs/faq")
        }
        Login::GoogleAccount => stated(
            Stance::Unclear,
            "https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/tos-privacy.md",
        ),
        Login::ApiKey | Login::Cloud | Login::OwnServer => plain(Stance::Allowed),
        // Bei diesen Agenten könnte dahinter ein Abo stecken, das es verbietet.
        Login::Unknown => plain(match harness {
            HarnessKind::Kimi
            | HarnessKind::Qwen
            | HarnessKind::Gemini
            | HarnessKind::Antigravity => Stance::Unknown,
            HarnessKind::Claude | HarnessKind::Codex | HarnessKind::OpenCode => Stance::Allowed,
        }),
    }
}
