//! Erkennt die Art der Anmeldung aus den Einstellungen der Agenten. Entscheidend
//! ist die Adresse: Abos haben eigene, auch wenn sie über einen „API-Schlüssel“
//! laufen. Gelesen wird in derselben Reihenfolge wie der Agent selbst.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use toml_edit::{DocumentMut, Item};

use super::Login;
use super::files::{dotenv, json, toml};
use crate::harness::HarnessKind;
use crate::models::ModelProfile;
use crate::url::{is_local_host, url_host_strict};

/// Wo nachgesehen wird. `env` ist die Umgebung, die der Agent erbt.
pub struct Look<'a> {
    pub home: &'a Path,
    pub project: Option<&'a Path>,
    pub env: &'a dyn Fn(&str) -> Option<String>,
}

impl Look<'_> {
    fn var(&self, name: &str) -> Option<String> {
        (self.env)(name).filter(|v| !v.trim().is_empty())
    }

    fn folder(&self, var: &str, usual: &str) -> PathBuf {
        self.var(var)
            .map_or_else(|| self.home.join(usual), PathBuf::from)
    }

    fn in_project(&self, file: &str) -> Option<PathBuf> {
        self.project.map(|p| p.join(file))
    }
}

/// Das Abo hinter einer Adresse, falls es eines ist, dessen Regeln wir kennen.
pub fn plan_at(url: &str) -> Option<Login> {
    let host = url_host_strict(url)?;
    let path = url.trim().split_once("://")?.1;
    let path = path.split_once('/').map_or("", |(_, path)| path);
    let kimi = ["api.kimi.com", "api.kimi.ai"].contains(&host.as_str());
    if kimi && path.to_ascii_lowercase().starts_with("coding") {
        return Some(Login::KimiPlan);
    }
    let coding = host.starts_with("coding") && host.ends_with(".dashscope.aliyuncs.com");
    let tokens = host.starts_with("token-plan")
        && [
            ".maas.aliyuncs.com",
            ".maas.qianwenaiapi.com",
            ".maas.qwencloudapi.com",
        ]
        .iter()
        .any(|end| host.ends_with(end));
    (coding || tokens).then_some(Login::AlibabaPlan)
}

/// Anmeldung an einer fremden oder eigenen Adresse.
fn login_at(url: &str) -> Login {
    plan_at(url).unwrap_or_else(|| {
        if url_host_strict(url).is_some_and(|host| is_local_host(&host)) {
            Login::OwnServer
        } else {
            Login::ApiKey
        }
    })
}

/// Alibaba erkennt man auch am Schlüssel.
fn login_by_key(key: &str) -> Login {
    if key.trim().starts_with("sk-sp-") {
        Login::AlibabaPlan
    } else {
        Login::ApiKey
    }
}

fn text(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

/// Anmeldung eines Laufs mit einem Modell-Profil.
pub fn profile_login(harness: HarnessKind, profile: &ModelProfile, look: &Look<'_>) -> Login {
    // Claude Code zieht die Adresse aus seinen Einstellungen der Umgebung vor.
    let own = (harness == HarnessKind::Claude)
        .then(|| claude_setting(look, "ANTHROPIC_BASE_URL"))
        .flatten();
    login_at(own.as_deref().unwrap_or(&profile.base_url))
}

/// Kimi Code und OpenCode geben Teilaufgaben auf Wunsch an ein zweites Modell.
/// Das bleibt auch dann eingestellt, wenn der Lauf selbst ein Profil nutzt.
pub fn helper_login(harness: HarnessKind, look: &Look<'_>) -> Option<Login> {
    match harness {
        HarnessKind::Kimi => kimi_helpers(look),
        HarnessKind::OpenCode => strictest(&OpenCode::read(look).helpers()),
        _ => None,
    }
}

fn kimi_helpers(look: &Look<'_>) -> Option<Login> {
    let config = toml(&kimi_config(look))?;
    let pool = config.get("secondary_model")?;
    let more = pool.get("models").and_then(Item::as_table_like);
    let names = more
        .into_iter()
        .flat_map(|t| t.iter().map(|(name, _)| name.to_string()))
        .chain(
            ["default_model", "model"]
                .iter()
                .filter_map(|key| Some(pool.get(key)?.as_str()?.to_string())),
        );
    let logins: Vec<Login> = names.map(|name| kimi_model(&config, &name)).collect();
    strictest(&logins)
}

/// Die eigene Anmeldung eines Agenten.
pub fn read_login(harness: HarnessKind, look: &Look<'_>) -> Login {
    match harness {
        HarnessKind::Claude => claude(look),
        HarnessKind::Codex => codex(look),
        HarnessKind::Kimi => kimi(look),
        HarnessKind::OpenCode => opencode(look),
        HarnessKind::Gemini => gemini(look),
        HarnessKind::Antigravity => antigravity(look),
        HarnessKind::Qwen => qwen(look),
    }
}

fn claude_files(look: &Look<'_>) -> Vec<Value> {
    let home = look.folder("CLAUDE_CONFIG_DIR", ".claude");
    // Was zuletzt kommt, gilt.
    [
        look.in_project(".claude/settings.local.json"),
        look.in_project(".claude/settings.json"),
        Some(home.join("settings.json")),
    ]
    .iter()
    .flatten()
    .map(|file| json(file))
    .collect()
}

fn claude_setting(look: &Look<'_>, name: &str) -> Option<String> {
    claude_files(look)
        .iter()
        .find_map(|file| text(&file["env"][name]).map(String::from))
}

fn claude(look: &Look<'_>) -> Login {
    let get = |name: &str| claude_setting(look, name).or_else(|| look.var(name));
    if ["BEDROCK", "VERTEX", "FOUNDRY"]
        .iter()
        .any(|c| get(&format!("CLAUDE_CODE_USE_{c}")).is_some_and(|v| v != "0" && v != "false"))
    {
        return Login::Cloud;
    }
    if let Some(url) = get("ANTHROPIC_BASE_URL")
        && !url_host_strict(&url).is_some_and(|h| h == "api.anthropic.com")
    {
        return login_at(&url);
    }
    let helper = claude_files(look)
        .iter()
        .any(|file| text(&file["apiKeyHelper"]).is_some());
    if helper || get("ANTHROPIC_AUTH_TOKEN").is_some() || get("ANTHROPIC_API_KEY").is_some() {
        return Login::ApiKey;
    }
    let home = look.folder("CLAUDE_CONFIG_DIR", ".claude");
    let signed_in = json(&home.join(".credentials.json"))["claudeAiOauth"].is_object();
    if signed_in || get("CLAUDE_CODE_OAUTH_TOKEN").is_some() {
        return Login::ClaudePlan;
    }
    let state = look.var("CLAUDE_CONFIG_DIR").map_or_else(
        || look.home.join(".claude.json"),
        |d| Path::new(&d).join(".claude.json"),
    );
    if text(&json(&state)["primaryApiKey"]).is_some() {
        return Login::ApiKey;
    }
    Login::Unknown
}

/// Hat der Mensch dem Agenten selbst ein Modell vorgegeben, oder läuft er über
/// eine Adresse, deren Modelle DEVwerft nicht kennt? Dann bleibt alles, wie es
/// ist (ADR-0137). Bei Agenten ohne kleineres Modell gilt das immer.
pub fn own_model(harness: HarnessKind, look: &Look<'_>) -> bool {
    match harness {
        HarnessKind::Claude => {
            let set = |name: &str| {
                claude_setting(look, name)
                    .or_else(|| look.var(name))
                    .is_some()
            };
            let named = |file: &Value| text(&file["model"]).is_some_and(|m| m != "default");
            claude(look) == Login::Cloud
                || claude_files(look).iter().any(named)
                || [
                    "ANTHROPIC_BASE_URL",
                    "ANTHROPIC_MODEL",
                    "ANTHROPIC_DEFAULT_MODEL",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL",
                ]
                .into_iter()
                .any(set)
        }
        HarnessKind::Codex => codex_configs(look).iter().any(|config| {
            // Ein Profil kann ein Modell vorgeben, im Zweifel gilt es als gewählt.
            ["model", "model_provider", "profile", "openai_base_url"]
                .iter()
                .any(|key| config.get(key).is_some())
        }),
        _ => true,
    }
}

/// Liest die Antwort von `claude auth status`. Sie nennt auch die Mailadresse,
/// deshalb zählt nur die Art, und der Text gehört in kein Protokoll.
pub fn claude_status(answer: &str) -> Login {
    let status: Value = serde_json::from_str(answer.trim()).unwrap_or_default();
    match status["authMethod"].as_str() {
        Some("claude.ai" | "oauth_token") => Login::ClaudePlan,
        Some("api_key") => Login::ApiKey,
        _ => Login::Unknown,
    }
}

fn codex_configs(look: &Look<'_>) -> Vec<DocumentMut> {
    let home = look.folder("CODEX_HOME", ".codex");
    [
        look.in_project(".codex/config.toml"),
        Some(home.join("config.toml")),
    ]
    .iter()
    .flatten()
    .filter_map(|file| toml(file))
    .collect()
}

fn codex(look: &Look<'_>) -> Login {
    let home = look.folder("CODEX_HOME", ".codex");
    let configs = codex_configs(look);
    let find = |path: &[&str]| {
        configs.iter().find_map(|config| {
            let mut item = config.as_item();
            for key in path {
                item = item.get(key)?;
            }
            item.as_str().map(String::from)
        })
    };
    let profile = find(&["profile"]);
    let provider = profile
        .and_then(|name| find(&["profiles", &name, "model_provider"]))
        .or_else(|| find(&["model_provider"]))
        .filter(|id| id != "openai");
    let url = match &provider {
        Some(id) => find(&["model_providers", id, "base_url"]),
        None => find(&["openai_base_url"]),
    };
    if let Some(url) = url {
        return login_at(&url);
    }
    if provider.is_some() {
        // `ollama`, `lmstudio` oder ein Anbieter ohne bekannte Adresse.
        return Login::Unknown;
    }
    if look.var("CODEX_API_KEY").is_some() {
        return Login::ApiKey;
    }
    let auth = json(&home.join("auth.json"));
    if auth["tokens"].is_object() {
        Login::ChatGpt
    } else if text(&auth["OPENAI_API_KEY"]).is_some() {
        Login::ApiKey
    } else {
        Login::Unknown
    }
}

fn kimi_config(look: &Look<'_>) -> PathBuf {
    look.folder("KIMI_CODE_HOME", ".kimi-code")
        .join("config.toml")
}

fn kimi(look: &Look<'_>) -> Login {
    if look.var("KIMI_MODEL_NAME").is_some() {
        return look
            .var("KIMI_MODEL_BASE_URL")
            .map_or(Login::ApiKey, |url| login_at(&url));
    }
    let Some(config) = toml(&kimi_config(look)) else {
        return Login::Unknown;
    };
    config
        .get("default_model")
        .and_then(Item::as_str)
        .map_or(Login::Unknown, |name| kimi_model(&config, name))
}

fn kimi_model(config: &DocumentMut, name: &str) -> Login {
    let Some(id) = config
        .get("models")
        .and_then(|m| m.get(name)?.get("provider")?.as_str())
    else {
        return Login::Unknown;
    };
    if id.starts_with("managed:kimi-code") {
        return Login::KimiPlan;
    }
    let Some(provider) = config.get("providers").and_then(|p| p.get(id)) else {
        return Login::Unknown;
    };
    let url = provider
        .get("base_url")
        .or_else(|| provider.get("env")?.get("KIMI_BASE_URL"))
        .and_then(Item::as_str);
    match url {
        // Eine Anmeldung ohne Schlüssel gibt es nur beim Abo.
        _ if provider.get("oauth").is_some() => Login::KimiPlan,
        Some(url) => login_at(url),
        None => Login::ApiKey,
    }
}

/// Abos unter ihren Namen in OpenCode, samt der Variable für ihren Schlüssel.
const OPENCODE_PLANS: [(&str, &str, Login); 3] = [
    ("kimi-", "KIMI_API_KEY", Login::KimiPlan),
    (
        "alibaba-coding-plan",
        "ALIBABA_CODING_PLAN_API_KEY",
        Login::AlibabaPlan,
    ),
    (
        "alibaba-token-plan",
        "ALIBABA_TOKEN_PLAN_API_KEY",
        Login::AlibabaPlan,
    ),
];

struct OpenCode {
    configs: Vec<Value>,
    auth: Value,
}

impl OpenCode {
    fn read(look: &Look<'_>) -> Self {
        let home = look.folder("XDG_CONFIG_HOME", ".config").join("opencode");
        let named = ["opencode.json", "opencode.jsonc"];
        let configs = named
            .iter()
            .filter_map(|name| look.in_project(name))
            .chain(look.var("OPENCODE_CONFIG").map(PathBuf::from))
            .chain(named.iter().map(|name| home.join(name)))
            .map(|file| json(&file))
            .collect();
        let data = look.folder("XDG_DATA_HOME", ".local/share");
        Self {
            configs,
            auth: json(&data.join("opencode/auth.json")),
        }
    }

    fn model(&self) -> Option<&str> {
        self.configs.iter().find_map(|c| text(&c["model"]))
    }

    /// Modelle für Unteragenten und Nebenaufgaben. Sie gelten auch, wenn der
    /// Lauf selbst ein Modell-Profil nutzt.
    fn helpers(&self) -> Vec<Login> {
        let mut models = Vec::new();
        for config in &self.configs {
            for (key, value) in config.as_object().into_iter().flatten() {
                if key != "model" {
                    collect_models(key, value, &mut models);
                }
            }
        }
        models.iter().map(|m| self.at_model(m)).collect()
    }

    fn at_model(&self, model: &str) -> Login {
        self.at_provider(model.split('/').next().unwrap_or_default())
    }

    fn at_provider(&self, id: &str) -> Login {
        let url = self
            .configs
            .iter()
            .find_map(|c| text(&c["provider"][id]["options"]["baseURL"]));
        if let Some(url) = url {
            return login_at(url);
        }
        if let Some((.., plan)) = OPENCODE_PLANS.iter().find(|p| id.starts_with(p.0)) {
            return *plan;
        }
        let auth = &self.auth[id];
        match (id, auth["type"].as_str()) {
            ("openai", Some("oauth")) => Login::ChatGpt,
            (_, Some("api")) => login_by_key(auth["key"].as_str().unwrap_or_default()),
            _ => Login::Unknown,
        }
    }
}

fn opencode(look: &Look<'_>) -> Login {
    let setup = OpenCode::read(look);
    if let Some(model) = setup.model() {
        return setup.at_model(model);
    }
    // Dann nimmt OpenCode eines der angemeldeten Konten.
    let accounts = setup.auth.as_object().into_iter().flatten();
    let keys = OPENCODE_PLANS
        .iter()
        .filter(|(_, var, _)| look.var(var).is_some())
        .map(|(.., plan)| *plan);
    let found: Vec<Login> = accounts
        .map(|(id, _)| setup.at_provider(id))
        .chain(keys)
        .collect();
    strictest(&found).unwrap_or(Login::Unknown)
}

fn collect_models(key: &str, value: &Value, out: &mut Vec<String>) {
    match (key, value) {
        ("model" | "small_model", Value::String(model)) => out.push(model.clone()),
        ("provider", _) => {}
        (_, Value::Object(map)) => {
            for (key, value) in map {
                collect_models(key, value, out);
            }
        }
        _ => {}
    }
}

/// Kommen mehrere in Frage, zählt das strengste Abo.
fn strictest(found: &[Login]) -> Option<Login> {
    let strict = [Login::KimiPlan, Login::AlibabaPlan];
    found
        .iter()
        .find(|l| strict.contains(l))
        .or(found.first())
        .copied()
}

fn gemini(look: &Look<'_>) -> Login {
    let home = look.folder("GEMINI_CLI_HOME", "").join(".gemini");
    let env = env_file(look, ".gemini");
    let get = |name: &str| look.var(name).or_else(|| env.get(name).cloned());
    let kind = [
        look.in_project(".gemini/settings.json"),
        Some(home.join("settings.json")),
    ]
    .iter()
    .flatten()
    .find_map(|file| {
        let file = json(file);
        text(&file["security"]["auth"]["selectedType"])
            .or_else(|| text(&file["selectedAuthType"]))
            .map(String::from)
    });
    match kind.as_deref() {
        Some("gemini-api-key") => Login::ApiKey,
        Some("vertex-ai" | "compute-default-credentials" | "cloud-shell") => Login::Cloud,
        Some("oauth-personal") => Login::GoogleAccount,
        Some(_) => Login::Unknown,
        None if get("GOOGLE_GENAI_USE_GCA").is_some_and(|v| v == "true") => Login::GoogleAccount,
        None if get("GOOGLE_GENAI_USE_VERTEXAI").is_some_and(|v| v == "true") => Login::Cloud,
        None if get("GEMINI_API_KEY").is_some() => Login::ApiKey,
        None => Login::Unknown,
    }
}

/// Ohne diese Einstellung gilt das Google-Konto, auch wenn ein Schlüssel in der
/// Umgebung steht.
fn antigravity(look: &Look<'_>) -> Login {
    let settings = json(&look.home.join(".gemini/antigravity-cli/settings.json"));
    match text(&settings["modelProvider"]) {
        None => Login::GoogleAccount,
        Some("gemini") => Login::ApiKey,
        Some(_) => Login::Unknown,
    }
}

/// Die erste `.env`, die Gemini CLI und Qwen Code finden, gilt allein.
fn env_file(look: &Look<'_>, dir: &str) -> HashMap<String, String> {
    look.project
        .into_iter()
        .flat_map(Path::ancestors)
        .chain([look.home])
        .flat_map(|at| [at.join(dir).join(".env"), at.join(".env")])
        .find_map(|file| dotenv(&file))
        .unwrap_or_default()
}

fn qwen(look: &Look<'_>) -> Login {
    let files: Vec<Value> = [
        look.in_project(".qwen/settings.json"),
        Some(look.home.join(".qwen/settings.json")),
    ]
    .iter()
    .flatten()
    .map(|file| json(file))
    .collect();
    let env = env_file(look, ".qwen");
    let get = |name: &str| {
        look.var(name)
            .or_else(|| env.get(name).cloned())
            .or_else(|| {
                files
                    .iter()
                    .find_map(|f| text(&f["env"][name]).map(String::from))
            })
    };
    let auth = |field: &str| {
        files
            .iter()
            .find_map(|f| text(&f["security"]["auth"][field]).map(String::from))
    };
    let kind = auth("selectedType");
    if kind.as_deref() == Some("qwen-oauth") {
        return Login::QwenAccount;
    }
    let (prefix, usual) = match kind.as_deref() {
        Some("anthropic") => ("ANTHROPIC", "anthropic"),
        Some("gemini") => ("GEMINI", "gemini"),
        _ => ("OPENAI", "openai"),
    };
    // Eingetragene Modelle, das gewählte zuerst.
    let model = get(&format!("{prefix}_MODEL")).or_else(|| {
        files
            .iter()
            .find_map(|f| text(&f["model"]["name"]).map(String::from))
    });
    let listed: Vec<&Value> = files
        .iter()
        .filter_map(|f| f["modelProviders"][usual].as_array())
        .flatten()
        .collect();
    let chosen: Vec<&Value> = listed
        .iter()
        .copied()
        .filter(|m| model.is_some() && m["id"].as_str() == model.as_deref())
        .collect();
    let entries = if chosen.is_empty() { &listed } else { &chosen };
    let mut found: Vec<Login> = entries
        .iter()
        .filter_map(|m| {
            let key = m["envKey"].as_str().and_then(get);
            let by_key = key.as_deref().map(login_by_key);
            match text(&m["baseUrl"]).map(login_at) {
                Some(Login::ApiKey) | None => by_key,
                at => at,
            }
        })
        .collect();
    if chosen.is_empty() {
        let url = get(&format!("{prefix}_BASE_URL")).or_else(|| auth("baseUrl"));
        let key = get(&format!("{prefix}_API_KEY")).or_else(|| auth("apiKey"));
        found.extend(url.as_deref().map(login_at));
        found.extend(key.as_deref().map(login_by_key));
    }
    strictest(&found).unwrap_or(Login::Unknown)
}
