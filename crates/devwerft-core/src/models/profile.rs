//! Ein Modell-Profil beschreibt einen Endpunkt: welche API er spricht, wo er
//! liegt und welches Modell genutzt wird. Der Schlüssel gehört nicht dazu.

use serde::{Deserialize, Serialize};

use super::check::ModelCheck;
use super::error::ModelError;

/// Welche API der Endpunkt spricht. Claude Code braucht Anthropic, Qwen Code
/// (und die meisten selbst gehosteten Server wie vLLM, llama.cpp, Ollama,
/// LM Studio, LiteLLM) sprechen OpenAI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApiKind {
    #[serde(rename = "openai")]
    OpenAi,
    Anthropic,
}

impl ApiKind {
    pub fn label(self) -> &'static str {
        match self {
            ApiKind::OpenAi => "OpenAI-kompatiblen",
            ApiKind::Anthropic => "Anthropic-kompatiblen",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProfile {
    pub id: String,
    pub name: String,
    pub api: ApiKind,
    /// Basisadresse ohne Schrägstrich am Ende. OpenAI: inklusive `/v1`
    /// (wie `OPENAI_BASE_URL`), Anthropic: ohne `/v1` (wie `ANTHROPIC_BASE_URL`).
    pub base_url: String,
    pub model: String,
    /// Abo-Zugang (z. B. die DEVwerft-Modelle). Zeigt dann den Verbrauch an.
    #[serde(default)]
    pub subscription: bool,
    /// Letzte Probe. Verfällt, sobald sich Adresse, API oder Modell ändern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<ModelCheck>,
    /// Ob das Modell Bilder versteht (ADR-0065). `None`: noch nicht geprüft.
    /// Verfällt wie die Probe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
}

impl ModelProfile {
    /// Dasselbe Modell am selben Ort, eine Probe gilt also für beide.
    pub fn same_model(&self, other: &Self) -> bool {
        (self.api, &self.base_url, &self.model) == (other.api, &other.base_url, &other.model)
    }
}

/// Eingaben aus dem Formular, bevor daraus ein Profil wird.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewProfile {
    /// Vorhandene ID zum Bearbeiten, sonst leer.
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub api: ApiKind,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub subscription: bool,
}

impl NewProfile {
    pub fn validate(&self) -> Result<ModelProfile, ModelError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ModelError::Invalid("Bitte einen Namen angeben.".into()));
        }
        if name.chars().count() > 60 {
            return Err(ModelError::Invalid("Der Name ist zu lang.".into()));
        }
        let model = self.model.trim();
        if model.is_empty() {
            return Err(ModelError::Invalid("Bitte ein Modell wählen.".into()));
        }
        if model.len() > 200 || model.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(ModelError::Invalid("Der Modellname ist ungültig.".into()));
        }
        let base_url = normalize_base_url(&self.base_url)?;
        let id = match self.id.as_deref().map(str::trim) {
            Some(id) if is_valid_id(id) => id.to_string(),
            Some("") | None => new_id(name),
            Some(other) => return Err(ModelError::Invalid(format!("Ungültige ID: {other}"))),
        };
        Ok(ModelProfile {
            id,
            name: name.to_string(),
            api: self.api,
            base_url,
            model: model.to_string(),
            subscription: self.subscription,
            check: None,
            images: None,
        })
    }
}

/// Prüft und vereinheitlicht eine Basisadresse. HTTPS ist Pflicht, außer für
/// Adressen im eigenen Rechner oder Heimnetz.
pub fn normalize_base_url(input: &str) -> Result<String, ModelError> {
    crate::url::validate_http_url(input, true, false).map_err(|err| match err {
        crate::url::UrlError::InsecureScheme => ModelError::InsecureUrl,
        other => ModelError::Invalid(other.to_string()),
    })
}

/// Ersatz für den Zugangsschlüssel, wenn ein Server im eigenen Rechner oder
/// Heimnetz keinen verlangt: Agenten starten sonst nicht. `None`: Die Adresse
/// liegt woanders und braucht einen echten Schlüssel.
pub fn keyless(base_url: &str) -> Option<&'static str> {
    crate::url::url_host_strict(base_url.trim())
        .is_some_and(|host| crate::url::is_local_host(&host))
        .then_some("lokal")
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn new_id(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .join("-");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let suffix = format!("{:x}", nanos & 0xff_ffff);
    if slug.is_empty() {
        format!("modell-{suffix}")
    } else {
        format!("{slug}-{suffix}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(url: &str) -> NewProfile {
        NewProfile {
            id: None,
            name: "Qwen auf Xeon".into(),
            api: ApiKind::OpenAi,
            base_url: url.into(),
            model: "qwen3-coder".into(),
            subscription: false,
        }
    }

    #[test]
    fn https_wird_akzeptiert_und_vereinheitlicht() {
        let p = form(" HTTPS://models.example.org/v1/ ").validate().unwrap();
        assert_eq!(p.base_url, "https://models.example.org/v1");
        assert!(p.id.starts_with("qwen-auf-xeon-"));
    }

    #[test]
    fn http_nur_im_eigenen_netz() {
        for ok in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:8000/v1",
            "http://192.168.1.20:8000/v1",
            "http://10.0.0.5/v1",
            "http://172.20.0.2/v1",
            "http://xeon.local:8000/v1",
            "http://[::1]:8000/v1",
            "http://[fd00::5]/v1",
        ] {
            assert!(normalize_base_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://models.example.org/v1",
            "http://8.8.8.8/v1",
            "http://172.32.0.1",
        ] {
            assert_eq!(
                normalize_base_url(bad),
                Err(ModelError::InsecureUrl),
                "{bad}"
            );
        }
    }

    #[test]
    fn ungueltige_adressen_werden_abgelehnt() {
        for bad in [
            "models.example.org",
            "ftp://x.org",
            "https://",
            "https://user:pw@x.org/v1",
            "https://x.org/v1?key=1",
            "https://x.org/v 1",
        ] {
            assert!(
                matches!(normalize_base_url(bad), Err(ModelError::Invalid(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn name_und_modell_sind_pflicht() {
        let mut f = form("https://x.org/v1");
        f.name = "  ".into();
        assert!(f.validate().is_err());
        let mut f = form("https://x.org/v1");
        f.model = "qwen coder".into();
        assert!(f.validate().is_err());
    }

    #[test]
    fn vorhandene_id_bleibt_erhalten() {
        let mut f = form("https://x.org/v1");
        f.id = Some("mein-profil".into());
        assert_eq!(f.validate().unwrap().id, "mein-profil");
        f.id = Some("../boese".into());
        assert!(f.validate().is_err());
    }

    #[test]
    fn api_art_wird_als_kurzname_gespeichert() {
        assert_eq!(
            serde_json::to_string(&ApiKind::OpenAi).unwrap(),
            "\"openai\""
        );
        assert_eq!(
            serde_json::to_string(&ApiKind::Anthropic).unwrap(),
            "\"anthropic\""
        );
    }
}
