//! Modell-Server, die auf diesem Rechner schon laufen, und die Aufträge an
//! Ollama.

use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::catalog::LocalModel;
use super::error::LocalError;
use super::net::Net;
use crate::models::check::ServerKind;

/// Was auf diesem Rechner läuft, antwortet sofort.
const QUICK: Duration = Duration::from_secs(2);
const REGISTRY_LIMIT: Duration = Duration::from_secs(30);

/// Übliche Adressen. In Tests zeigen sie auf nachgebaute Server.
#[derive(Debug, Clone)]
pub struct Places {
    pub ollama: String,
    pub lm_studio: String,
    pub llama_cpp: String,
    /// Verzeichnis, aus dem Ollama seine Modelle lädt.
    pub registry: String,
}

impl Default for Places {
    fn default() -> Self {
        Self {
            ollama: "http://127.0.0.1:11434".into(),
            lm_studio: "http://127.0.0.1:1234".into(),
            llama_cpp: "http://127.0.0.1:8080".into(),
            registry: "https://registry.ollama.ai".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub server: ServerKind,
    /// Adresse ohne `/v1`.
    pub address: String,
    pub version: Option<String>,
    pub models: Vec<String>,
}

/// Sieht an den üblichen Adressen nach. Ein fremder Dienst auf demselben
/// Anschluss fällt durch, weil er die Fragen nicht versteht.
pub fn find(net: &Net, places: &Places) -> Vec<Found> {
    let mut found = Vec::new();
    if let Some(version) = version(net, &places.ollama) {
        found.push(Found {
            server: ServerKind::Ollama,
            address: places.ollama.clone(),
            version: Some(version),
            models: tags(net, &places.ollama).unwrap_or_default(),
        });
    }
    if let Ok(list) = net.get(&format!("{}/api/v0/models", places.lm_studio), QUICK)
        && let Some(models) = names(&list["data"], "id")
    {
        found.push(Found {
            server: ServerKind::LmStudio,
            address: places.lm_studio.clone(),
            version: None,
            models,
        });
    }
    if let Ok(props) = net.get(&format!("{}/props", places.llama_cpp), QUICK)
        && props["default_generation_settings"].is_object()
    {
        found.push(Found {
            server: ServerKind::LlamaCpp,
            address: places.llama_cpp.clone(),
            version: None,
            models: net
                .get(&format!("{}/v1/models", places.llama_cpp), QUICK)
                .ok()
                .and_then(|list| names(&list["data"], "id"))
                .unwrap_or_default(),
        });
    }
    found
}

fn names(list: &Value, key: &str) -> Option<Vec<String>> {
    Some(
        list.as_array()?
            .iter()
            .filter_map(|m| m[key].as_str().map(String::from))
            .collect(),
    )
}

fn version(net: &Net, ollama: &str) -> Option<String> {
    let answer = net.get(&format!("{ollama}/api/version"), QUICK).ok()?;
    answer["version"].as_str().map(String::from)
}

/// Modelle, die dieses Ollama schon hat.
pub fn tags(net: &Net, ollama: &str) -> Result<Vec<String>, LocalError> {
    let list = net.get(&format!("{ollama}/api/tags"), Duration::from_secs(10))?;
    Ok(names(&list["models"], "name").unwrap_or_default())
}

/// `0.40.25` gegen `0.9.1`; Zusätze wie `-rc1` zählen als ältere Fassung.
pub fn at_least(version: &str, wanted: &str) -> bool {
    let parts = |text: &str| -> Vec<u32> {
        text.split(['-', '+'])
            .next()
            .unwrap_or_default()
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    let (have, want) = (parts(version), parts(wanted));
    have > want || (have == want && !version.contains('-'))
}

/// Größe, die der Anbieter jetzt für das Modell nennt.
pub fn size_now(net: &Net, places: &Places, model: &LocalModel) -> Result<u64, LocalError> {
    let (name, tag) = model.tag.split_once(':').unwrap_or((&model.tag, "latest"));
    let manifest = net.get(
        &format!("{}/v2/library/{name}/manifests/{tag}", places.registry),
        REGISTRY_LIMIT,
    )?;
    let size = manifest["layers"]
        .as_array()
        .map(|layers| layers.iter().filter_map(|l| l["size"].as_u64()).sum())
        .unwrap_or(0);
    if size == 0 {
        return Err(LocalError::Network(
            "Das Verzeichnis nennt keine Größe".into(),
        ));
    }
    Ok(size)
}

/// Lädt das Modell. Ollama setzt Angefangenes fort und prüft jeden Teil gegen
/// die Prüfsumme (SHA-256) aus dem Verzeichnis.
pub fn pull(net: &Net, ollama: &str, tag: &str, on: &mut dyn FnMut(u64)) -> Result<(), LocalError> {
    let mut parts: std::collections::BTreeMap<String, u64> = Default::default();
    let mut done = false;
    net.order(
        "POST",
        &format!("{ollama}/api/pull"),
        &json!({ "model": tag }),
        &mut |message| {
            if message["status"] == "success" {
                done = true;
            }
            if let (Some(digest), Some(bytes)) =
                (message["digest"].as_str(), message["completed"].as_u64())
            {
                parts.insert(digest.to_string(), bytes);
                on(parts.values().sum());
            }
        },
    )?;
    if !done {
        return Err(LocalError::Network("Ollama hat aufgehört zu laden".into()));
    }
    Ok(())
}

/// Legt eine Fassung mit fest eingestelltem Kontext an. Sie teilt sich die
/// Daten mit dem Modell und ändert keine Einstellung von Ollama. Ohne sie
/// nimmt Ollama unter 24 GiB Grafikspeicher nur 4.000 Tokens.
pub fn create(
    net: &Net,
    ollama: &str,
    tag: &str,
    variant: &str,
    context: u32,
) -> Result<(), LocalError> {
    net.order(
        "POST",
        &format!("{ollama}/api/create"),
        &json!({ "model": variant, "from": tag, "parameters": { "num_ctx": context } }),
        &mut |_| {},
    )
}

/// Entfernt ein Modell. Fehlt es schon, ist das kein Fehler.
pub fn delete(net: &Net, ollama: &str, name: &str) -> Result<(), LocalError> {
    if !tags(net, ollama)?.iter().any(|t| t == name) {
        return Ok(());
    }
    net.order(
        "DELETE",
        &format!("{ollama}/api/delete"),
        &json!({ "model": name }),
        &mut |_| {},
    )
}

#[cfg(test)]
mod tests {
    use super::at_least;

    #[test]
    fn vergleicht_fassungen() {
        for (have, want, expected) in [
            ("0.40.25", "0.40.25", true),
            ("0.41.0", "0.40.25", true),
            ("1.0", "0.40.25", true),
            ("0.9.6", "0.40.25", false),
            ("0.40.25-rc1", "0.40.25", false),
            ("0.40.26-rc1", "0.40.25", true),
            ("", "0.40.25", false),
        ] {
            assert_eq!(at_least(have, want), expected, "{have} gegen {want}");
        }
    }
}
