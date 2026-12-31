//! Das kleinere Modell zum starken, bei demselben Anbieter und derselben
//! Anmeldung (ADR-0137). Namen veralten: Claude Code kennt feste Kurznamen für
//! das jeweils neueste Modell, bei Codex steht die Auswahl in seinem Katalog.

use serde::Deserialize;

use super::env::HarnessEnv;
use crate::harness::HarnessKind;

/// Agenten, die DEVwerft auf ein kleineres Modell stellen kann.
pub fn has_lighter(harness: HarnessKind) -> bool {
    matches!(harness, HarnessKind::Claude | HarnessKind::Codex)
}

/// `strong` ist das Modell, das der Agent selbst gemeldet hat, `catalog` die
/// Antwort von [`CODEX_CATALOG`]. `None`, wenn schon das starke klein ist oder
/// sich nichts Sicheres sagen lässt.
pub fn lighter(
    harness: HarnessKind,
    strong: Option<&str>,
    catalog: impl FnOnce() -> Option<String>,
) -> Option<String> {
    match harness {
        HarnessKind::Claude => {
            let strong = strong?.to_lowercase();
            ["opus", "fable"]
                .iter()
                .any(|name| strong.contains(name))
                .then(|| "sonnet".into())
        }
        HarnessKind::Codex => codex_lighter(&catalog()?),
        _ => None,
    }
}

/// Nennt alle Modelle, die das angemeldete Konto nutzen darf.
pub const CODEX_CATALOG: [&str; 2] = ["debug", "models"];

/// Codex meldet sein Modell nicht. Ohne eigene Wahl nimmt es das erste im
/// Katalog. „Sol“ heißt dort die Reihe für alltägliche Arbeit.
fn codex_lighter(catalog: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Catalog {
        models: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        slug: String,
        #[serde(default)]
        visibility: String,
        #[serde(default)]
        priority: i64,
    }
    let mut models = serde_json::from_str::<Catalog>(catalog).ok()?.models;
    models.retain(|m| m.visibility == "list");
    models.sort_by_key(|m| m.priority);
    let everyday = |m: &Entry| m.slug.ends_with("-sol");
    if everyday(models.first()?) {
        return None;
    }
    models.into_iter().find(everyday).map(|m| m.slug)
}

impl HarnessEnv {
    /// Derselbe Zugang mit einem anderen Modell des Anbieters.
    pub fn with_model(mut self, model: &str) -> Self {
        self.args.extend(["--model".into(), model.into()]);
        self.model = Some(model.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"{"models":[
        {"slug":"gpt-6.2-sol","visibility":"list","priority":2},
        {"slug":"gpt-6.3-astra","visibility":"list","priority":1,"neu":true},
        {"slug":"gpt-geheim-sol","visibility":"hide","priority":0},
        {"slug":"gpt-6.1-sol","visibility":"list","priority":5}]}"#;

    #[test]
    fn claude_bekommt_sonnet_nur_unter_einem_groesseren_modell() {
        let find = |strong| lighter(HarnessKind::Claude, strong, || None);
        assert_eq!(find(Some("claude-opus-5-6")).as_deref(), Some("sonnet"));
        assert_eq!(find(Some("claude-fable-5-2")).as_deref(), Some("sonnet"));
        for strong in [
            Some("claude-sonnet-5-6"),
            Some("claude-haiku-5-5"),
            Some("qwen3"),
            None,
        ] {
            assert_eq!(find(strong), None, "{strong:?}");
        }
    }

    #[test]
    fn codex_nimmt_das_neueste_alltagsmodell_aus_dem_katalog() {
        let find = |text: &str| lighter(HarnessKind::Codex, None, || Some(text.into()));
        assert_eq!(find(CATALOG).as_deref(), Some("gpt-6.2-sol"));
        // Darf das Konto nur das kleinere, gibt es darunter nichts.
        assert_eq!(find(&CATALOG.replace("gpt-6.3-astra", "gpt-6.3-sol")), None);
        assert_eq!(find(r#"{"models":[]}"#), None);
        assert_eq!(find("kein JSON"), None);
        assert_eq!(lighter(HarnessKind::Codex, None, || None), None);
        assert_eq!(
            lighter(HarnessKind::Gemini, Some("gemini-4"), || None),
            None
        );
    }
}
