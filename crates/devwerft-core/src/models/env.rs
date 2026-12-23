//! Übersetzt ein Profil in Umgebungsvariablen für das Harness. Schlüssel gehen
//! nie als Programmargument mit (sonst wären sie in der Prozessliste sichtbar).

use serde_json::json;

use super::error::ModelError;
use super::profile::{ApiKind, ModelProfile};
use crate::harness::{HarnessKind, OPENCODE_CONFIG};

/// Zu setzende und zu entfernende Variablen. Werte werden nie ausgegeben.
/// `args` sind zusätzliche Programmargumente ohne Geheimnisse (z. B. das
/// Modell bei Codex); der Schlüssel geht immer über eine Variable.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct HarnessEnv {
    pub set: Vec<(String, String)>,
    pub remove: Vec<String>,
    pub args: Vec<String>,
}

/// Variable, über die Codex und OpenCode den Schlüssel des Profils lesen.
pub const MODEL_KEY_VAR: &str = "DEVWERFT_MODEL_KEY";

/// Welche APIs ein Harness als eigenes Modell-Backend annimmt. Leer: das
/// Harness nutzt nur seine eigene Anmeldung (Gemini CLI).
pub fn accepted_apis(harness: HarnessKind) -> &'static [ApiKind] {
    match harness {
        HarnessKind::Claude => &[ApiKind::Anthropic],
        HarnessKind::Qwen | HarnessKind::Codex => &[ApiKind::OpenAi],
        HarnessKind::Kimi | HarnessKind::OpenCode => &[ApiKind::OpenAi, ApiKind::Anthropic],
        HarnessKind::Gemini => &[],
    }
}

impl std::fmt::Debug for HarnessEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<_> = self.set.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("HarnessEnv")
            .field("set", &names)
            .field("remove", &self.remove)
            .field("args", &self.args)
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

    /// Schätzt der Agent die Kosten mit falschen Preisen? Claude Code rechnet
    /// bei fremden Modellen mit Claude-Preisen, auch wenn sie nichts kosten.
    pub fn guesses_cost(&self) -> bool {
        self.get("ANTHROPIC_BASE_URL").is_some_and(|url| {
            crate::url::url_host_strict(url)
                .is_none_or(|host| host != "anthropic.com" && !host.ends_with(".anthropic.com"))
        })
    }

    /// Setzt `name`; ein vorhandener Wert wird ersetzt.
    pub fn put(&mut self, name: &str, value: &str) {
        self.set.retain(|(k, _)| k != name);
        self.set.push((name.to_string(), value.to_string()));
    }
}

pub fn harness_env(
    harness: HarnessKind,
    profile: &ModelProfile,
    key: &str,
) -> Result<HarnessEnv, ModelError> {
    let accepted = accepted_apis(harness);
    if accepted.is_empty() {
        return Err(ModelError::OwnLoginOnly(harness.label().to_string()));
    }
    if !accepted.contains(&profile.api) {
        return Err(ModelError::Incompatible {
            harness: harness.label().to_string(),
            needed: accepted[0].label().to_string(),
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
        HarnessKind::Codex => {
            // Eigener Anbieter nur für diesen Lauf. Codex spricht die
            // Responses-API (`/v1/responses`), Chat-Endpunkte reichen nicht.
            env.put(MODEL_KEY_VAR, key);
            let provider = format!(
                "model_providers.devwerft={{name=\"DEVwerft\",base_url={},env_key=\"{MODEL_KEY_VAR}\",wire_api=\"responses\"}}",
                toml_quote(&profile.base_url)
            );
            env.args = vec![
                "-c".into(),
                "model_provider=\"devwerft\"".into(),
                "-c".into(),
                provider,
                "--model".into(),
                profile.model.clone(),
            ];
        }
        HarnessKind::Kimi => {
            env.put("KIMI_MODEL_NAME", &profile.model);
            env.put("KIMI_MODEL_API_KEY", key);
            env.put(
                "KIMI_MODEL_PROVIDER_TYPE",
                match profile.api {
                    ApiKind::OpenAi => "openai",
                    ApiKind::Anthropic => "anthropic",
                },
            );
            env.put("KIMI_MODEL_BASE_URL", &profile.base_url);
            env.put("KIMI_MODEL_DISPLAY_NAME", &profile.name);
        }
        HarnessKind::OpenCode => {
            env.put(MODEL_KEY_VAR, key);
            let (package, base_url) = match profile.api {
                ApiKind::OpenAi => ("@ai-sdk/openai-compatible", profile.base_url.clone()),
                // Das Anthropic-SDK erwartet die Adresse mit `/v1`.
                ApiKind::Anthropic => ("@ai-sdk/anthropic", format!("{}/v1", profile.base_url)),
            };
            let config = json!({
                "provider": {
                    "devwerft": {
                        "npm": package,
                        "name": profile.name,
                        "options": {
                            "baseURL": base_url,
                            "apiKey": format!("{{env:{MODEL_KEY_VAR}}}"),
                        },
                        "models": { profile.model.as_str(): { "name": profile.model } },
                    }
                },
                "model": format!("devwerft/{}", profile.model),
            });
            env.put(OPENCODE_CONFIG, &config.to_string());
        }
        HarnessKind::Gemini => unreachable!("oben abgelehnt"),
    }
    Ok(env)
}

/// TOML-Zeichenkette für eine Adresse (ohne Steuerzeichen, siehe Profil).
fn toml_quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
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
    fn claude_preise_gelten_nur_bei_anthropic() {
        let mut own = profile(ApiKind::Anthropic);
        assert!(
            harness_env(HarnessKind::Claude, &own, "k")
                .unwrap()
                .guesses_cost()
        );
        own.base_url = "https://api.anthropic.com".into();
        assert!(
            !harness_env(HarnessKind::Claude, &own, "k")
                .unwrap()
                .guesses_cost()
        );
        assert!(!HarnessEnv::default().guesses_cost());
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
