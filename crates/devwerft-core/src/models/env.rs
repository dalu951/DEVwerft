//! Übersetzt ein Profil in Umgebungsvariablen für das Harness. Schlüssel gehen
//! nie als Programmargument mit (sonst wären sie in der Prozessliste sichtbar).

use super::error::ModelError;
use super::profile::{ApiKind, ModelProfile};
use crate::harness::HarnessKind;

/// Zu setzende und zu entfernende Variablen. Werte werden nie ausgegeben.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct HarnessEnv {
    pub set: Vec<(String, String)>,
    pub remove: Vec<String>,
}

impl std::fmt::Debug for HarnessEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<_> = self.set.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("HarnessEnv")
            .field("set", &names)
            .field("remove", &self.remove)
            .finish()
    }
}

impl HarnessEnv {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.set
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn put(&mut self, name: &str, value: &str) {
        self.set.push((name.to_string(), value.to_string()));
    }
}

pub fn harness_env(
    harness: HarnessKind,
    profile: &ModelProfile,
    key: &str,
) -> Result<HarnessEnv, ModelError> {
    let needed = match harness {
        HarnessKind::Claude => ApiKind::Anthropic,
        HarnessKind::Qwen => ApiKind::OpenAi,
    };
    if profile.api != needed {
        return Err(ModelError::Incompatible {
            harness: harness.label().to_string(),
            needed: needed.label().to_string(),
            profile: profile.name.clone(),
        });
    }

    let mut env = HarnessEnv::default();
    match harness {
        HarnessKind::Claude => {
            env.put("ANTHROPIC_BASE_URL", &profile.base_url);
            env.put("ANTHROPIC_AUTH_TOKEN", key);
            env.put("ANTHROPIC_MODEL", &profile.model);
            // Auch Hintergrundaufgaben und Subagenten laufen auf diesem Modell,
            // sonst fragt Claude Code Modelle an, die der Server nicht kennt.
            for alias in [
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                "CLAUDE_CODE_SUBAGENT_MODEL",
            ] {
                env.put(alias, &profile.model);
            }
            // Keine Telemetrie, Fehlerberichte oder Update-Abfragen.
            env.put("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
            env.remove = [
                "ANTHROPIC_API_KEY",
                "CLAUDE_CODE_USE_BEDROCK",
                "CLAUDE_CODE_USE_VERTEX",
                "CLAUDE_CODE_USE_FOUNDRY",
            ]
            .map(String::from)
            .to_vec();
        }
        HarnessKind::Qwen => {
            env.put("OPENAI_BASE_URL", &profile.base_url);
            env.put("OPENAI_API_KEY", key);
            env.put("OPENAI_MODEL", &profile.model);
            env.put("GEMINI_TELEMETRY_ENABLED", "false");
            env.remove = ["QWEN_MODEL", "OPENAI_WIRE_API"].map(String::from).to_vec();
        }
    }
    Ok(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(api: ApiKind) -> ModelProfile {
        ModelProfile {
            id: "xeon".into(),
            name: "Xeon".into(),
            api,
            base_url: "https://models.example.org/v1".into(),
            model: "qwen3-coder".into(),
            subscription: true,
        }
    }

    #[test]
    fn qwen_bekommt_openai_variablen() {
        let env = harness_env(HarnessKind::Qwen, &profile(ApiKind::OpenAi), "sk-1").unwrap();
        assert_eq!(
            env.get("OPENAI_BASE_URL"),
            Some("https://models.example.org/v1")
        );
        assert_eq!(env.get("OPENAI_API_KEY"), Some("sk-1"));
        assert_eq!(env.get("OPENAI_MODEL"), Some("qwen3-coder"));
        assert_eq!(env.get("GEMINI_TELEMETRY_ENABLED"), Some("false"));
        assert!(env.remove.contains(&"QWEN_MODEL".to_string()));
    }

    #[test]
    fn claude_bekommt_anthropic_variablen_ohne_telemetrie() {
        let env = harness_env(HarnessKind::Claude, &profile(ApiKind::Anthropic), "sk-2").unwrap();
        assert_eq!(env.get("ANTHROPIC_AUTH_TOKEN"), Some("sk-2"));
        assert_eq!(env.get("ANTHROPIC_MODEL"), Some("qwen3-coder"));
        assert_eq!(
            env.get("ANTHROPIC_DEFAULT_HAIKU_MODEL"),
            Some("qwen3-coder")
        );
        assert_eq!(
            env.get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"),
            Some("1")
        );
        assert!(env.remove.contains(&"ANTHROPIC_API_KEY".to_string()));
    }

    #[test]
    fn falsche_api_wird_abgelehnt() {
        let err = harness_env(HarnessKind::Claude, &profile(ApiKind::OpenAi), "k").unwrap_err();
        assert!(err.to_string().contains("Anthropic-kompatiblen"));
        assert!(harness_env(HarnessKind::Qwen, &profile(ApiKind::Anthropic), "k").is_err());
    }

    #[test]
    fn debug_zeigt_keine_werte() {
        let env = harness_env(HarnessKind::Qwen, &profile(ApiKind::OpenAi), "geheim").unwrap();
        assert!(!format!("{env:?}").contains("geheim"));
    }
}
