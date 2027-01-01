//! Konten und Abo-Regeln je Agent (ADR-0081): Womit ist er angemeldet, und darf
//! er damit ohne Aufsicht arbeiten?

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use devwerft_core::forge::{ForgeError, SecretStore};
use devwerft_core::harness::HarnessKind::{self, *};
use devwerft_core::logins::{
    Barred, Login, Look, Stance, Watch, batch, claude_status, detours, own_model, plan_at,
    read_login, route, rule_for, standing,
};
use devwerft_core::models::{ApiKind, ModelSettings, ModelStore, NewProfile};

struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _: &str) -> Result<Option<String>, ForgeError> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> Result<(), ForgeError> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), ForgeError> {
        Ok(())
    }
}

/// Ein Rechner mit eigenem Benutzerordner, Projekt und eigener Umgebung.
struct Desk {
    home: tempfile::TempDir,
    project: tempfile::TempDir,
    env: HashMap<&'static str, String>,
    settings: ModelSettings,
}

impl Desk {
    fn new() -> Self {
        Self {
            home: tempfile::tempdir().unwrap(),
            project: tempfile::tempdir().unwrap(),
            env: HashMap::new(),
            settings: ModelSettings::default(),
        }
    }

    fn home(self, file: &str, text: &str) -> Self {
        write(self.home.path(), file, text);
        self
    }

    fn project(self, file: &str, text: &str) -> Self {
        write(self.project.path(), file, text);
        self
    }

    fn var(mut self, name: &'static str, value: &str) -> Self {
        self.env.insert(name, value.into());
        self
    }

    fn look<T>(&self, work: impl FnOnce(&Look<'_>) -> T) -> T {
        work(&Look {
            home: self.home.path(),
            project: Some(self.project.path()),
            env: &|name| self.env.get(name).cloned(),
        })
    }

    fn login(&self, harness: HarnessKind) -> Login {
        self.look(|look| read_login(harness, look))
    }

    fn route(&self, harness: HarnessKind, watch: Watch) -> Result<Option<String>, Barred> {
        self.look(|look| route(&self.settings, harness, watch, look))
    }

    /// Speichert ein Profil wie die App und liefert seine ID.
    fn profile(&mut self, api: ApiKind, url: &str) -> String {
        let profile = NewProfile {
            id: None,
            name: format!("Modell {}", self.settings.profiles.len()),
            api,
            base_url: url.into(),
            model: "m".into(),
            subscription: false,
        }
        .validate()
        .unwrap();
        self.settings.profiles.push(profile.clone());
        profile.id
    }
}

fn write(root: &std::path::Path, file: &str, text: &str) {
    let file = root.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

const KIMI_PLAN: &str = r#"
default_model = "kimi-code/k3"
[providers."managed:kimi-code"]
type = "kimi"
base_url = "https://api.kimi.com/coding/v1"
api_key = ""
[providers."managed:kimi-code".oauth]
storage = "file"
key = "oauth/kimi-code"
[models."kimi-code/k3"]
provider = "managed:kimi-code"
model = "k3"
"#;

fn kimi_key(url: &str) -> String {
    format!(
        "default_model = \"a/k\"\n[providers.a]\ntype = \"kimi\"\napi_key = \"sk-geheim\"\nbase_url = \"{url}\"\n[models.\"a/k\"]\nprovider = \"a\"\nmodel = \"k\"\n"
    )
}

#[test]
fn abos_erkennt_man_an_ihrer_adresse() {
    for (url, plan) in [
        ("https://api.kimi.com/coding/v1", Some(Login::KimiPlan)),
        ("https://api.kimi.com/coding/", Some(Login::KimiPlan)),
        ("https://API.kimi.ai/Coding/v1", Some(Login::KimiPlan)),
        ("https://api.moonshot.ai/v1", None),
        ("https://api.kimi.com.example.org/coding/v1", None),
        (
            "https://coding-intl.dashscope.aliyuncs.com/v1",
            Some(Login::AlibabaPlan),
        ),
        (
            "https://coding.dashscope.aliyuncs.com/apps/anthropic",
            Some(Login::AlibabaPlan),
        ),
        (
            "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
            Some(Login::AlibabaPlan),
        ),
        (
            "https://token-plan.maas.qwencloudapi.com/compatible-mode/v1",
            Some(Login::AlibabaPlan),
        ),
        (
            "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
            None,
        ),
        ("kein Link", None),
    ] {
        assert_eq!(plan_at(url), plan, "{url}");
    }
}

#[test]
fn mit_kimi_abo_startet_nichts_ohne_aufsicht_mit_api_schluessel_schon() {
    let plan = Desk::new().home(".kimi-code/config.toml", KIMI_PLAN);
    assert_eq!(plan.login(Kimi), Login::KimiPlan);
    assert_eq!(plan.route(Kimi, Watch::Present), Ok(None));
    let barred = plan.route(Kimi, Watch::Alone).unwrap_err();
    assert_eq!(
        (barred.login, barred.rule.stance),
        (Login::KimiPlan, Stance::AttendedOnly)
    );
    let reason = barred.to_string();
    assert!(
        reason.contains("Kimi Code") && reason.contains("Kimi-Abo"),
        "{reason}"
    );
    assert!(reason.contains("„Modelle“"), "{reason}");

    let key = Desk::new().home(
        ".kimi-code/config.toml",
        &kimi_key("https://api.moonshot.ai/v1"),
    );
    assert_eq!(key.login(Kimi), Login::ApiKey);
    assert_eq!(key.route(Kimi, Watch::Alone), Ok(None));

    // Auch das Abo gibt Schlüssel aus. Entscheidend ist die Adresse.
    let plan_key = Desk::new().home(
        ".kimi-code/config.toml",
        &kimi_key("https://api.kimi.com/coding/v1"),
    );
    assert!(plan_key.route(Kimi, Watch::Alone).is_err());
}

#[test]
fn unbekanntes_gilt_nur_dort_als_streng_wo_ein_strenges_abo_moeglich_ist() {
    let empty = Desk::new();
    for (harness, starts) in [
        (Claude, true),
        (Codex, true),
        (OpenCode, true),
        (Kimi, false),
        (Qwen, false),
        (Gemini, false),
    ] {
        assert_eq!(empty.login(harness), Login::Unknown, "{harness:?}");
        assert_eq!(empty.route(harness, Watch::Alone).is_ok(), starts);
        assert!(empty.route(harness, Watch::Present).is_ok());
    }
    let broken = Desk::new().home(".kimi-code/config.toml", "default_model = ");
    let reason = broken.route(Kimi, Watch::Alone).unwrap_err().to_string();
    assert!(reason.contains("erkennt nicht"), "{reason}");
    // Antigravity CLI arbeitet ohne Angaben mit dem Google-Konto.
    assert_eq!(empty.login(Antigravity), Login::GoogleAccount);
    // Gemini nimmt keine Profile, der Ausweg ist ein anderer.
    let gemini = empty.route(Gemini, Watch::Alone).unwrap_err().to_string();
    assert!(!gemini.contains("„Modelle“") && gemini.contains("API-Schlüssel"));
}

#[test]
fn mit_antigravity_erlaubt_google_laeufe_ohne_aufsicht() {
    const SETTINGS: &str = ".gemini/antigravity-cli/settings.json";
    let settings = |text: &str| Desk::new().home(SETTINGS, text);
    // Ein Schlüssel in der Umgebung allein ändert nichts an der Anmeldung.
    let account = settings(r#"{"colorScheme":"dark"}"#).var("GEMINI_API_KEY", "k");
    assert_eq!(account.login(Antigravity), Login::GoogleAccount);
    assert_eq!(account.route(Antigravity, Watch::Alone), Ok(None));
    let rule = rule_for(Antigravity, Login::GoogleAccount);
    assert_eq!(rule.stance, Stance::Allowed);
    assert!(
        rule.source
            .is_some_and(|s| s.starts_with("https://antigravity.google/"))
    );
    // Dasselbe Konto bleibt bei Gemini CLI ungeklärt.
    assert_eq!(
        rule_for(Gemini, Login::GoogleAccount).stance,
        Stance::Unclear
    );

    let key = settings(r#"{"modelProvider":"gemini"}"#);
    assert_eq!(key.login(Antigravity), Login::ApiKey);
    let other = settings(r#"{"modelProvider":"neu"}"#);
    assert_eq!(other.login(Antigravity), Login::Unknown);
    assert!(other.route(Antigravity, Watch::Alone).is_err());
}

#[test]
fn umgeleitet_wird_nur_auf_das_gewaehlte_und_erlaubte_modell() {
    let mut desk = Desk::new().home(".kimi-code/config.toml", KIMI_PLAN);
    let fine = desk.profile(ApiKind::OpenAi, "http://127.0.0.1:11434/v1");
    let plan = desk.profile(ApiKind::OpenAi, "https://api.kimi.com/coding/v1");
    // Ein vorhandenes Modell nimmt DEVwerft nicht von selbst.
    assert!(desk.route(Kimi, Watch::Alone).is_err());
    let names: Vec<String> = desk.look(|look| {
        detours(&desk.settings, Kimi, look)
            .iter()
            .map(|p| p.id.clone())
            .collect()
    });
    assert_eq!(names, std::slice::from_ref(&fine));

    desk.settings.alone.insert(Kimi, plan.clone());
    assert!(desk.route(Kimi, Watch::Alone).is_err());
    desk.settings.alone.insert(Kimi, fine.clone());
    assert_eq!(desk.route(Kimi, Watch::Alone), Ok(Some(fine.clone())));
    // Ist jemand dabei, bleibt alles beim Alten.
    assert_eq!(desk.route(Kimi, Watch::Present), Ok(None));

    // Ein erlaubtes Profil für alles braucht keinen Umweg.
    desk.settings.alone.clear();
    desk.settings.use_for.insert(Kimi, fine.clone());
    assert_eq!(desk.route(Kimi, Watch::Alone), Ok(Some(fine)));
    // Ein Profil am Abo ist dagegen genauso gesperrt wie die Anmeldung.
    desk.settings.use_for.insert(Kimi, plan);
    let barred = desk.route(Kimi, Watch::Alone).unwrap_err();
    assert_eq!(barred.login, Login::KimiPlan);
    // Fehlt das Profil, sagt das Laden, was los ist.
    desk.settings.use_for.insert(Kimi, "weg".into());
    assert_eq!(desk.route(Kimi, Watch::Alone), Ok(Some("weg".into())));
}

#[test]
fn unteragenten_am_abo_zaehlen_mit() {
    let config = format!(
        "{}\n[secondary_model]\ndefault_model = \"kimi-code/k3\"\n[models.\"kimi-code/k3\"]\nprovider = \"managed:kimi-code\"\nmodel = \"k3\"\n",
        kimi_key("https://api.moonshot.ai/v1")
    );
    let mut desk = Desk::new().home(".kimi-code/config.toml", &config);
    let own = desk.profile(ApiKind::OpenAi, "http://localhost:1/v1");
    desk.settings.use_for.insert(Kimi, own);
    assert_eq!(desk.login(Kimi), Login::ApiKey);
    assert_eq!(
        desk.route(Kimi, Watch::Alone).unwrap_err().login,
        Login::KimiPlan
    );

    let mut desk = Desk::new().home(
        ".config/opencode/opencode.json",
        r#"{"model":"openai/x","agent":{"review":{"model":"kimi-for-coding/k3"}}}"#,
    );
    let own = desk.profile(ApiKind::OpenAi, "http://localhost:1/v1");
    desk.settings.use_for.insert(OpenCode, own);
    assert!(desk.route(OpenCode, Watch::Alone).is_err());
}

#[test]
fn claude_code_kann_an_fremden_abos_haengen() {
    let signed_in = r#"{"claudeAiOauth":{"accessToken":"geheim"}}"#;
    let own = Desk::new().home(".claude/.credentials.json", signed_in);
    assert_eq!(own.login(Claude), Login::ClaudePlan);
    assert_eq!(own.route(Claude, Watch::Alone), Ok(None));

    let kimi = r#"{"env":{"ANTHROPIC_BASE_URL":"https://api.kimi.com/coding/"}}"#;
    let mut desk = Desk::new()
        .home(".claude/.credentials.json", signed_in)
        .home(".claude/settings.json", kimi);
    assert_eq!(desk.login(Claude), Login::KimiPlan);
    // Die Einstellungsdatei schlägt bei Claude Code die Umgebung, also auch ein
    // Profil (nachgestellt mit 2.1.357).
    let own = desk.profile(ApiKind::Anthropic, "http://localhost:1");
    desk.settings.use_for.insert(Claude, own);
    assert!(desk.route(Claude, Watch::Alone).is_err());
    // Das Projekt geht vor.
    let desk = desk.project(
        ".claude/settings.json",
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://api.anthropic.com"}}"#,
    );
    assert!(desk.route(Claude, Watch::Alone).is_ok());

    let env = |name, value: &str| Desk::new().var(name, value).login(Claude);
    assert_eq!(env("ANTHROPIC_API_KEY", "sk"), Login::ApiKey);
    assert_eq!(env("ANTHROPIC_API_KEY", " "), Login::Unknown);
    assert_eq!(env("CLAUDE_CODE_OAUTH_TOKEN", "x"), Login::ClaudePlan);
    assert_eq!(env("CLAUDE_CODE_USE_BEDROCK", "1"), Login::Cloud);
    assert_eq!(
        env("ANTHROPIC_BASE_URL", "http://10.0.0.5"),
        Login::OwnServer
    );
    assert_eq!(
        Desk::new()
            .home(".claude/settings.json", r#"{"apiKeyHelper":"x.sh"}"#)
            .login(Claude),
        Login::ApiKey
    );
    assert_eq!(
        Desk::new()
            .home(".claude.json", r#"{"primaryApiKey":"sk"}"#)
            .login(Claude),
        Login::ApiKey
    );
}

#[test]
fn codex_mit_konto_schluessel_und_eigenem_anbieter() {
    let auth = |text: &str| Desk::new().home(".codex/auth.json", text);
    assert_eq!(
        auth(r#"{"auth_mode":"chatgpt","OPENAI_API_KEY":null,"tokens":{"access_token":"a"}}"#)
            .login(Codex),
        Login::ChatGpt
    );
    assert_eq!(
        auth(r#"{"OPENAI_API_KEY":"sk"}"#).login(Codex),
        Login::ApiKey
    );
    let provider = |url: &str| {
        Desk::new().home(
            ".codex/config.toml",
            &format!("profile = \"p\"\n[profiles.p]\nmodel_provider = \"x\"\n[model_providers.x]\nbase_url = \"{url}\"\n"),
        )
    };
    let plan = provider("https://coding-intl.dashscope.aliyuncs.com/v1");
    assert_eq!(plan.login(Codex), Login::AlibabaPlan);
    assert!(plan.route(Codex, Watch::Alone).is_err());
    assert_eq!(
        provider("http://localhost:8080/v1").login(Codex),
        Login::OwnServer
    );
    assert_eq!(
        Desk::new()
            .home(".codex/config.toml", "model_provider = \"ollama\"")
            .login(Codex),
        Login::Unknown
    );
    assert_eq!(
        Desk::new().var("CODEX_API_KEY", "sk").login(Codex),
        Login::ApiKey
    );
}

#[test]
fn opencode_nach_modell_sonst_nach_dem_strengsten_konto() {
    let both = r#"{"openai":{"type":"oauth"},"kimi-for-coding":{"type":"api","key":"x"}}"#;
    let auth = ".local/share/opencode/auth.json";
    let config = ".config/opencode/opencode.jsonc";
    assert_eq!(
        Desk::new().home(auth, both).login(OpenCode),
        Login::KimiPlan
    );
    assert_eq!(
        Desk::new()
            .home(auth, both)
            .home(config, "{ // meins\n\"model\": \"openai/gpt\", }")
            .login(OpenCode),
        Login::ChatGpt
    );
    let own = r#"{"model":"x/m","provider":{"x":{"options":{"baseURL":"https://api.kimi.com/coding/v1"}}}}"#;
    assert_eq!(
        Desk::new().project("opencode.json", own).login(OpenCode),
        Login::KimiPlan
    );
    assert_eq!(
        Desk::new()
            .home(auth, r#"{"alibaba":{"type":"api","key":"sk-sp-1"}}"#)
            .login(OpenCode),
        Login::AlibabaPlan
    );
    assert_eq!(
        Desk::new().var("KIMI_API_KEY", "x").login(OpenCode),
        Login::KimiPlan
    );
}

#[test]
fn gemini_mit_konto_schluessel_und_cloud() {
    let kind = |kind: &str| {
        Desk::new()
            .home(
                ".gemini/settings.json",
                &format!(r#"{{"security":{{"auth":{{"selectedType":"{kind}"}}}}}}"#),
            )
            .login(Gemini)
    };
    assert_eq!(kind("oauth-personal"), Login::GoogleAccount);
    assert_eq!(kind("gemini-api-key"), Login::ApiKey);
    assert_eq!(kind("vertex-ai"), Login::Cloud);
    assert_eq!(kind("neu"), Login::Unknown);
    assert_eq!(
        Desk::new()
            .project(".env", "GEMINI_API_KEY=x")
            .login(Gemini),
        Login::ApiKey
    );
    let look = Desk::new().var("GOOGLE_GENAI_USE_GCA", "true");
    let (login, rule) = look.look(|l| standing(Gemini, None, l));
    assert_eq!(
        (login, rule.stance),
        (Login::GoogleAccount, Stance::Unclear)
    );
}

#[test]
fn qwen_mit_abo_konto_und_schluessel() {
    let settings = |text: &str| Desk::new().home(".qwen/settings.json", text);
    assert_eq!(
        settings(r#"{"security":{"auth":{"selectedType":"qwen-oauth"}}}"#).login(Qwen),
        Login::QwenAccount
    );
    let listed = |chosen: &str| {
        settings(&format!(
            r#"{{"env":{{"PLAN":"sk-sp-1","KEY":"sk-1"}},"model":{{"name":"{chosen}"}},
            "security":{{"auth":{{"selectedType":"openai"}}}},
            "modelProviders":{{"openai":[
              {{"id":"a","envKey":"PLAN","baseUrl":"https://coding-intl.dashscope.aliyuncs.com/v1"}},
              {{"id":"b","envKey":"KEY","baseUrl":"https://api.example.org/v1"}},
              {{"id":"c","envKey":"PLAN"}}]}}}}"#
        ))
        .login(Qwen)
    };
    assert_eq!(listed("a"), Login::AlibabaPlan);
    assert_eq!(listed("b"), Login::ApiKey);
    assert_eq!(listed("c"), Login::AlibabaPlan);
    // Unklar, welches gilt: dann das strengste.
    assert_eq!(listed("fremd"), Login::AlibabaPlan);

    let key = Desk::new().var("OPENAI_API_KEY", "sk-1");
    assert_eq!(key.login(Qwen), Login::ApiKey);
    assert!(key.route(Qwen, Watch::Alone).is_ok());
    assert_eq!(
        Desk::new().var("OPENAI_API_KEY", "sk-sp-1").login(Qwen),
        Login::AlibabaPlan
    );
    let env = "OPENAI_API_KEY=x\nOPENAI_BASE_URL=http://localhost:1/v1\n";
    assert_eq!(
        Desk::new().project(".qwen/.env", env).login(Qwen),
        Login::OwnServer
    );
}

#[test]
fn jedes_strenge_urteil_nennt_quelle_und_datum() {
    for login in [
        Login::ClaudePlan,
        Login::ChatGpt,
        Login::KimiPlan,
        Login::AlibabaPlan,
        Login::QwenAccount,
        Login::GoogleAccount,
        Login::ApiKey,
        Login::Cloud,
        Login::OwnServer,
    ] {
        for harness in HarnessKind::ALL.iter().copied() {
            let rule = rule_for(harness, login);
            assert!(!login.label().is_empty());
            if !rule.alone() {
                assert!(rule.source.unwrap().starts_with("https://"));
                assert!(rule.checked.unwrap().starts_with("20"));
            }
        }
    }
}

#[test]
fn die_wahl_fuer_laeufe_ohne_aufsicht_bleibt_gespeichert() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("models.json");
    let secrets = NoSecrets;
    let store = ModelStore::new(&file, &secrets);
    let form = NewProfile {
        id: None,
        name: "Lokal".into(),
        api: ApiKind::OpenAi,
        base_url: "http://localhost:1/v1".into(),
        model: "m".into(),
        subscription: false,
    };
    let saved = store.save_profile(&form, None).unwrap();
    store.use_alone(Kimi, Some(&saved.id)).unwrap();
    assert!(store.use_alone(Claude, Some(&saved.id)).is_err());
    assert!(store.use_alone(Kimi, Some("fehlt")).is_err());
    assert_eq!(store.load().unwrap().alone[&Kimi], saved.id);
    // Passt das Profil nicht mehr, fällt die Wahl weg.
    store.use_alone(Codex, Some(&saved.id)).unwrap();
    let changed = NewProfile {
        id: Some(saved.id.clone()),
        api: ApiKind::Anthropic,
        ..form
    };
    store.save_profile(&changed, None).unwrap();
    let left = store.load().unwrap().alone;
    assert_eq!(left.keys().copied().collect::<Vec<_>>(), [Kimi]);
    store.use_alone(Kimi, None).unwrap();
    assert!(store.load().unwrap().alone.is_empty());
    store.use_alone(Kimi, Some(&saved.id)).unwrap();
    store.remove(&saved.id).unwrap();
    assert!(store.load().unwrap().alone.is_empty());
}

#[test]
fn ein_vergleich_ist_ein_stapel_und_mit_strengem_abo_verboten() {
    let mut desk = Desk::new().home(".kimi-code/config.toml", KIMI_PLAN);
    let own = desk.profile(ApiKind::OpenAi, "http://localhost:1/v1");
    let check =
        |harness, id: Option<&String>| desk.look(|look| batch(&desk.settings, harness, id, look));
    assert!(check(Kimi, None).unwrap_err().contains("Kimi-Abo"));
    assert!(check(Kimi, Some(&own)).is_ok());
    // Unklar ist kein Verbot, und hier hat ein Mensch geklickt.
    assert!(check(Gemini, None).is_ok());
}

#[test]
fn aus_der_auskunft_von_claude_code_zaehlt_nur_die_art() {
    for (answer, login) in [
        (
            r#"{"loggedIn":true,"authMethod":"claude.ai","email":"a@b.example"}"#,
            Login::ClaudePlan,
        ),
        (r#"{"authMethod":"oauth_token"}"#, Login::ClaudePlan),
        (r#"{"authMethod":"api_key"}"#, Login::ApiKey),
        (r#"{"loggedIn":false,"authMethod":"none"}"#, Login::Unknown),
        ("Unknown command", Login::Unknown),
    ] {
        assert_eq!(claude_status(answer), login, "{answer}");
    }
}

#[test]
fn kein_schluessel_steht_in_einer_auskunft() {
    let desk = Desk::new().home(
        ".kimi-code/config.toml",
        &kimi_key("https://api.kimi.com/coding/v1"),
    );
    let barred = desk.route(Kimi, Watch::Alone).unwrap_err();
    let shown = format!(
        "{barred} {barred:?} {}",
        serde_json::to_string(&barred.login).unwrap()
    );
    assert!(!shown.contains("geheim"), "{shown}");
}

/// Wer einen neuen Startweg baut, soll hier entscheiden, ob ein Mensch dabei ist.
#[test]
fn jeder_startweg_ohne_aufsicht_ist_bekannt() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/src/commands");
    let mut alone = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let text = fs::read_to_string(entry.path()).unwrap();
        // Die Umgebung mit dem Schlüssel gibt es nur über die Regel.
        assert!(
            !text.contains(".profile_env(") || ["models.rs", "evals.rs"].contains(&name.as_str()),
            "{name}"
        );
        if text.contains("Watch::Alone") {
            alone.push(name);
        }
    }
    alone.sort();
    assert_eq!(
        alone,
        [
            "automation.rs",
            "ciwatch.rs",
            "health.rs",
            "ideas.rs",
            "journey.rs",
            "lead.rs",
            "logins.rs",
            "resume.rs",
            "review.rs"
        ]
    );
}

#[test]
fn ein_selbst_gewaehltes_modell_wird_erkannt() {
    let own = |desk: Desk, harness| desk.look(|look| own_model(harness, look));
    use HarnessKind::{Claude, Codex, Gemini};
    assert!(!own(Desk::new(), Claude));
    assert!(!own(
        Desk::new().home(
            ".claude/settings.json",
            r#"{"model":"default","effortLevel":"high"}"#
        ),
        Claude
    ));
    for desk in [
        Desk::new().home(".claude/settings.json", r#"{"model":"opus"}"#),
        Desk::new().project(".claude/settings.json", r#"{"model":"claude-opus-5-6"}"#),
        Desk::new().home(
            ".claude/settings.json",
            r#"{"env":{"ANTHROPIC_BASE_URL":"https://example.org"}}"#,
        ),
        Desk::new().var("ANTHROPIC_MODEL", "opus"),
        Desk::new().var("CLAUDE_CODE_USE_BEDROCK", "1"),
    ] {
        assert!(own(desk, Claude));
    }
    assert!(!own(Desk::new(), Codex));
    assert!(!own(
        Desk::new().home(".codex/config.toml", "approval_policy = \"never\"\n"),
        Codex
    ));
    for text in [
        "model = \"gpt-6.3-astra\"",
        "model_provider = \"x\"",
        "profile = \"p\"",
    ] {
        assert!(own(Desk::new().home(".codex/config.toml", text), Codex));
        assert!(own(Desk::new().project(".codex/config.toml", text), Codex));
    }
    assert!(own(Desk::new(), Gemini), "dort gibt es kein kleineres");
}
