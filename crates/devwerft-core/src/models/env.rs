//! Übersetzt ein Profil in Umgebungsvariablen für das Harness. Schlüssel gehen
//! nie als Programmargument mit (sonst wären sie in der Prozessliste sichtbar).

use serde_json::{Value, json};

use super::check::{ModelCheck, ModelLimits};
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
    /// Vorgaben, die der Agent nur aus einer Datei liest: die Variable für
    /// ihren Pfad und der Inhalt. Die Datei besteht nur während des Laufs.
    pub defaults: Option<(String, String)>,
    /// Das Modell des Profils, für den Verbrauch.
    pub model: Option<String>,
    /// Adresse des Modells. Der Agent erreicht sie auch, wenn das Projekt sein
    /// Netz einschränkt (ADR-0090).
    pub endpoint: Option<String>,
}

/// Variable, über die Codex und OpenCode den Schlüssel des Profils lesen.
pub const MODEL_KEY_VAR: &str = "DEVWERFT_MODEL_KEY";

/// Welche APIs ein Harness als eigenes Modell-Backend annimmt. Leer: das
/// Harness nutzt nur seine eigene Anmeldung (Gemini CLI,
/// Antigravity CLI).
pub fn accepted_apis(harness: HarnessKind) -> &'static [ApiKind] {
    match harness {
        HarnessKind::Claude => &[ApiKind::Anthropic],
        HarnessKind::Qwen | HarnessKind::Codex => &[ApiKind::OpenAi],
        HarnessKind::Kimi | HarnessKind::OpenCode => &[ApiKind::OpenAi, ApiKind::Anthropic],
        HarnessKind::Gemini | HarnessKind::Antigravity => &[],
    }
}

impl std::fmt::Debug for HarnessEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<_> = self.set.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("HarnessEnv")
            .field("set", &names)
            .field("remove", &self.remove)
            .field("args", &self.args)
            .field("defaults", &self.defaults.as_ref().map(|(name, _)| name))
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

    let mut env = HarnessEnv {
        model: Some(profile.model.clone()),
        endpoint: Some(profile.base_url.clone()),
        ..HarnessEnv::default()
    };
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
        HarnessKind::Gemini | HarnessKind::Antigravity => unreachable!("oben abgelehnt"),
    }
    if let Some(limits) = profile.check.as_ref().and_then(ModelCheck::limits) {
        apply_limits(harness, profile.api, limits, &mut env);
    }
    if profile.images == Some(true) {
        allow_images(harness, &mut env);
    }
    Ok(env)
}

/// Datei mit Grundeinstellungen, die der Nutzer überschreiben kann.
const QWEN_DEFAULTS: &str = "QWEN_CODE_SYSTEM_DEFAULTS_PATH";

/// Gibt die Werte aus der Probe weiter (ADR-0057). Ohne sie nimmt jeder Agent
/// für ein unbekanntes Modell eigene, oft viel zu große Werte an.
fn apply_limits(harness: HarnessKind, api: ApiKind, limits: ModelLimits, env: &mut HarnessEnv) {
    let context = limits.context.to_string();
    let output = limits.output.to_string();
    let millis = u64::from(limits.timeout_secs) * 1000;
    let timeout = millis.to_string();
    match harness {
        HarnessKind::Claude => {
            env.put("CLAUDE_CODE_MAX_CONTEXT_TOKENS", &context);
            env.put("CLAUDE_CODE_MAX_OUTPUT_TOKENS", &output);
            env.put("API_TIMEOUT_MS", &timeout);
            env.put("CLAUDE_STREAM_IDLE_TIMEOUT_MS", &timeout);
            // Bricht sonst nach fünf Minuten Stille ab. Die Grenze darüber gilt weiter.
            env.put("API_FORCE_IDLE_TIMEOUT", "0");
        }
        HarnessKind::Codex => {
            for arg in &mut env.args {
                if let Some(open) = arg
                    .starts_with("model_providers.devwerft=")
                    .then(|| arg.strip_suffix('}'))
                    .flatten()
                {
                    *arg = format!("{open},stream_idle_timeout_ms={millis}}}");
                }
            }
            env.args
                .extend(["-c".into(), format!("model_context_window={context}")]);
        }
        HarnessKind::Kimi => {
            env.put(
                "KIMI_MODEL_MAX_CONTEXT_SIZE",
                &kimi_context(limits.context).to_string(),
            );
            env.put("KIMI_CODE_LLM_HEADERS_TIMEOUT_MS", &timeout);
            if api == ApiKind::Anthropic {
                env.put("KIMI_MODEL_MAX_OUTPUT_SIZE", &output);
            }
        }
        HarnessKind::OpenCode => {
            let config = env
                .get(OPENCODE_CONFIG)
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
            if let Some(mut config) = config {
                let provider = &mut config["provider"]["devwerft"];
                provider["options"]["headerTimeout"] = json!(millis);
                provider["options"]["chunkTimeout"] = json!(millis);
                for model in provider["models"].as_object_mut().into_iter().flatten() {
                    model.1["limit"] =
                        json!({ "context": limits.context, "output": limits.output });
                }
                env.put(OPENCODE_CONFIG, &config.to_string());
            }
        }
        HarnessKind::Qwen => {
            env.put("QWEN_CODE_MAX_OUTPUT_TOKENS", &output);
            env.put("QWEN_CODE_API_TIMEOUT_MS", &timeout);
            env.put("QWEN_STREAM_IDLE_TIMEOUT_MS", &timeout);
            // Den Kontext nimmt Qwen Code nur aus Einstellungen an.
            let settings = json!({
                "model": { "generationConfig": { "contextWindowSize": limits.context } }
            });
            env.defaults = Some((QWEN_DEFAULTS.into(), settings.to_string()));
        }
        HarnessKind::Gemini | HarnessKind::Antigravity => {}
    }
}

/// Unbekannte Modelle gelten bei OpenCode und Qwen Code als blind, Bilder
/// kämen dort sonst nie an (ADR-0065).
fn allow_images(harness: HarnessKind, env: &mut HarnessEnv) {
    let parse = |raw: &str| serde_json::from_str::<Value>(raw).ok();
    match harness {
        HarnessKind::OpenCode => {
            if let Some(mut config) = env.get(OPENCODE_CONFIG).and_then(parse) {
                let models = &mut config["provider"]["devwerft"]["models"];
                for (_, model) in models.as_object_mut().into_iter().flatten() {
                    model["attachment"] = json!(true);
                    model["modalities"] = json!({ "input": ["text", "image"], "output": ["text"] });
                }
                env.put(OPENCODE_CONFIG, &config.to_string());
            }
        }
        HarnessKind::Qwen => {
            let mut settings = env
                .defaults
                .as_ref()
                .and_then(|(_, raw)| parse(raw))
                .unwrap_or_else(|| json!({}));
            settings["model"]["generationConfig"]["modalities"] = json!({ "image": true });
            env.defaults = Some((QWEN_DEFAULTS.into(), settings.to_string()));
        }
        _ => {}
    }
}

/// Kimi Code hält bei mehr als 50.000 Tokens immer 50.000 frei und fasst bei
/// 64.000 schon nach jedem gelesenen Text zusammen. Bis 50.000 nutzt es 85 %,
/// bei mittleren Größen bringt der kleinere Wert also mehr.
fn kimi_context(context: u32) -> u32 {
    const RESERVED: u32 = 50_000;
    let usable = RESERVED / 100 * 85;
    if context > RESERVED && context - RESERVED < usable {
        RESERVED
    } else {
        context
    }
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
            check: None,
            images: None,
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
    fn bilder_werden_nur_nach_bestandener_probe_freigeschaltet() {
        let mut profile = profile(ApiKind::OpenAi);
        for (images, open) in [(None, false), (Some(false), false), (Some(true), true)] {
            profile.images = images;
            let env = harness_env(HarnessKind::OpenCode, &profile, "k").unwrap();
            let config: Value = serde_json::from_str(env.get(OPENCODE_CONFIG).unwrap()).unwrap();
            let model = &config["provider"]["devwerft"]["models"]["qwen3-coder"];
            assert_eq!(model["attachment"] == true, open);
            let env = harness_env(HarnessKind::Qwen, &profile, "k").unwrap();
            assert_eq!(
                env.defaults
                    .is_some_and(|(_, text)| text.contains(r#""image":true"#)),
                open
            );
        }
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
