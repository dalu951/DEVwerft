//! Geheime Umgebungsvariablen, die ein Agent nicht erbt. Was ein Agent für
//! seine eigene Anmeldung braucht, bleibt.

use crate::harness::HarnessKind;

/// Zugänge zu Schlüsselbund, SSH-Agent, Anzeige und Docker.
const DOORS: [&str; 15] = [
    "SSH_AUTH_SOCK",
    "SSH_AGENT_PID",
    "SSH_ASKPASS",
    "GIT_ASKPASS",
    "SUDO_ASKPASS",
    "DBUS_SESSION_BUS_ADDRESS",
    "GNOME_KEYRING_CONTROL",
    "GPG_AGENT_INFO",
    "DOCKER_HOST",
    "KUBECONFIG",
    "NETRC",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DATABASE_URL",
];

const SECRET_PARTS: [&str; 10] = [
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "PASSPHRASE",
    "CREDENTIAL",
    "PRIVATE_KEY",
    "API_KEY",
    "APIKEY",
    "ACCESS_KEY",
];

/// Anfänge der Variablen, mit denen sich ein Agent selbst anmeldet.
fn own_prefixes(harness: HarnessKind) -> &'static [&'static str] {
    match harness {
        HarnessKind::Claude => &["ANTHROPIC_", "CLAUDE_"],
        HarnessKind::Codex => &["OPENAI_", "CODEX_"],
        HarnessKind::Kimi => &["KIMI_", "MOONSHOT_"],
        HarnessKind::Gemini => &["GEMINI_", "GOOGLE_GEMINI_", "GOOGLE_API_KEY"],
        HarnessKind::Antigravity => &["GEMINI_", "GOOGLE_GEMINI_", "AGY_", "ANTIGRAVITY_"],
        HarnessKind::Qwen => &["QWEN_", "DASHSCOPE_", "BAILIAN_", "OPENAI_"],
        HarnessKind::OpenCode => &[
            "OPENCODE_",
            "ANTHROPIC_",
            "OPENAI_",
            "OPENROUTER_",
            "GEMINI_",
            "GOOGLE_GENERATIVE_AI_",
            "DEEPSEEK_",
            "MISTRAL_",
            "GROQ_",
            "XAI_",
        ],
    }
}

/// Ob der Agent mit dieser Variable seinen eigenen Dienst findet.
pub(super) fn is_own(name: &str, harness: HarnessKind) -> bool {
    let name = name.to_ascii_uppercase();
    own_prefixes(harness).iter().any(|p| name.starts_with(p))
}

/// Ob `name` vor dem Start entfernt wird. `cloud`: der Agent meldet sich über
/// AWS oder Google an und braucht deren Zugang.
pub(super) fn is_withheld(name: &str, harness: Option<HarnessKind>, cloud: Option<Cloud>) -> bool {
    let name = name.to_ascii_uppercase();
    if harness.is_some_and(|h| own_prefixes(h).iter().any(|p| name.starts_with(p))) {
        return false;
    }
    match cloud {
        Some(Cloud::Aws) if name.starts_with("AWS_") => return false,
        Some(Cloud::Google) if name.starts_with("GOOGLE_") => return false,
        _ => {}
    }
    DOORS.contains(&name.as_str())
        || name.ends_with("_PAT")
        || name.ends_with("_AUTH")
        || SECRET_PARTS.iter().any(|part| name.contains(part))
}

/// Dasselbe für Helfer, die kein Agent sind und gar keinen Zugang brauchen.
pub(crate) fn is_secret(name: &str) -> bool {
    is_withheld(name, None, None)
}

/// Cloud, über die Claude Code sein Modell bezieht (Bedrock, Vertex).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cloud {
    Aws,
    Google,
}

pub(super) fn cloud(
    harness: Option<HarnessKind>,
    get: impl Fn(&str) -> Option<String>,
) -> Option<Cloud> {
    let on = |name: &str| get(name).is_some_and(|v| !v.is_empty() && v != "0" && v != "false");
    if harness != Some(HarnessKind::Claude) {
        None
    } else if on("CLAUDE_CODE_USE_BEDROCK") {
        Some(Cloud::Aws)
    } else if on("CLAUDE_CODE_USE_VERTEX") {
        Some(Cloud::Google)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eigene_adresse_von_gemini_gehoert_zu_gemini() {
        assert!(is_own("GOOGLE_GEMINI_BASE_URL", HarnessKind::Gemini));
        assert!(!is_own("GOOGLE_GEMINI_BASE_URL", HarnessKind::Claude));
    }

    #[test]
    fn haelt_fremde_geheimnisse_zurueck_und_laesst_die_eigene_anmeldung() {
        let claude = Some(HarnessKind::Claude);
        for name in [
            "GITHUB_TOKEN",
            "AWS_SECRET_ACCESS_KEY",
            "OPENAI_API_KEY",
            "SSH_AUTH_SOCK",
            "DBUS_SESSION_BUS_ADDRESS",
            "npm_config__auth",
            "GITLAB_PAT",
            "PGPASSWORD",
        ] {
            assert!(is_withheld(name, claude, None), "{name}");
        }
        for name in ["ANTHROPIC_API_KEY", "PATH", "HOME", "LANG", "HTTPS_PROXY"] {
            assert!(!is_withheld(name, claude, None), "{name}");
        }
        assert!(is_withheld("ANTHROPIC_API_KEY", None, None));
        assert!(!is_withheld(
            "OPENAI_API_KEY",
            Some(HarnessKind::Codex),
            None
        ));
    }

    #[test]
    fn cloud_anmeldung_nur_wenn_claude_sie_nutzt() {
        let bedrock = |n: &str| (n == "CLAUDE_CODE_USE_BEDROCK").then(|| "1".to_string());
        assert_eq!(cloud(Some(HarnessKind::Claude), bedrock), Some(Cloud::Aws));
        assert_eq!(cloud(Some(HarnessKind::Codex), bedrock), None);
        assert_eq!(cloud(None, bedrock), None);
        assert_eq!(cloud(Some(HarnessKind::Claude), |_| None), None);
        assert!(!is_withheld(
            "AWS_SESSION_TOKEN",
            Some(HarnessKind::Claude),
            Some(Cloud::Aws)
        ));
    }
}
