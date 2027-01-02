//! Was auf den Server geht: der Quelltext der Fassung und wie sie dort läuft.
//!
//! Die Vorgaben dafür schreibt DEVwerft selbst. Die `compose.yaml` eines Projekts
//! könnte dem Produkt den ganzen Server öffnen, und mit root gestartet täte sie es
//! auch. Übernommen werden daraus nur Umgebungsvariablen.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use flate2::{Compression, write::GzEncoder};
use regex::Regex;
use serde_json::json;
use tar::{Builder, Header};

use super::super::host::PublishError;
use super::super::prepare::Site;
use super::ServerTarget;
use super::copies::KEEPER;
use crate::project::SERVER_FILES;
use crate::uptime::KEY_FILE;

const COMPOSE: &str = "compose.yaml";

static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^      ([A-Za-z_][A-Za-z0-9_]*): *(.*)$").expect("gültiges Muster")
});
/// `${NAME:-Vorgabe}`, auch ohne Vorgabe.
static FILLED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\$\{[A-Za-z_][A-Za-z0-9_]*(?::?-([^${}]*))?\}$").expect("gültiges Muster")
});

fn local(err: impl std::fmt::Display) -> PublishError {
    PublishError::Local(err.to_string())
}

/// Umgebungsvariablen aus der `compose.yaml` des Projekts. Der Fehlerfall ist
/// eine Zeile, die weder aus der Vorlage stammt noch eine solche ist: Dann will
/// das Projekt auf dem Server etwas Eigenes.
fn settings(text: &str) -> Result<BTreeMap<String, String>, String> {
    let template = SERVER_FILES
        .iter()
        .find(|(name, _)| *name == COMPOSE)
        .map_or("", |(_, text)| text);
    let known: Vec<&str> = template.lines().map(str::trim_end).collect();
    let mut found = BTreeMap::new();
    let mut inside = false;
    for line in text.lines().map(str::trim_end) {
        let bare = line.trim_start();
        if bare.is_empty() || bare.starts_with('#') {
            continue;
        }
        if !line.starts_with("      ") {
            inside = line == "    environment:";
        }
        let value = VARIABLE.captures(line).filter(|_| inside);
        match value {
            Some(c) if &c[1] == "PUBLIC_URL" => {}
            Some(c) => {
                let raw = c[2].split(" #").next().unwrap_or_default().trim();
                let plain = match FILLED.captures(raw) {
                    Some(filled) => filled.get(1).map_or("", |m| m.as_str()),
                    None => raw.trim_matches(['"', '\'']),
                };
                if plain.contains('$') {
                    return Err(bare.to_string());
                }
                if !plain.is_empty() {
                    found.insert(c[1].to_string(), plain.to_string());
                }
            }
            None if known.contains(&line) || line.starts_with("name:") => {}
            None => return Err(bare.to_string()),
        }
    }
    Ok(found)
}

/// Zeilen für eine `.env`-Datei von Docker Compose.
fn env_file<'a>(all: impl Iterator<Item = (&'a String, &'a String)>) -> String {
    all.map(|(name, value)| {
        if value.contains('\'') {
            let value = value
                .replace('\\', r"\\")
                .replace('"', "\\\"")
                .replace('$', r"\$");
            format!("{name}=\"{value}\"\n")
        } else {
            format!("{name}='{value}'\n")
        }
    })
    .collect()
}

/// Feststehendes Hilfs-Abbild von DEVwerft für tägliche Kopien (ADR-0165).
/// Hinweis: Für produktives Digest-Pinning hier auf `node:24-alpine@sha256:...` festlegen,
/// sobald der Digest aus einer vertrauenswürdigen Registry verifiziert wurde.
pub(super) const HELPER_IMAGE: &str = "node:24-alpine";

/// Legt täglich eine Kopie der Einträge an (ADR-0165). Das Produkt selbst kommt an
/// die Kopien nicht heran, und dieser Dienst nicht ins Netz.
fn keeper() -> serde_json::Value {
    json!({
        "image": HELPER_IMAGE,
        "user": "node",
        "entrypoint": [
            "sh",
            "-c",
            r#"while :; do node --no-warnings -e "$$KEEPER" daily; sleep 3600; done"#,
        ],
        // Compose setzt sonst für jedes Dollarzeichen etwas ein.
        "environment": { "KEEPER": KEEPER.replace('$', "$$") },
        "volumes": ["data:/data", "kopien:/kopien"],
        "network_mode": "none",
        "read_only": true,
        "tmpfs": ["/tmp"],
        "cap_drop": ["ALL"],
        "security_opt": ["no-new-privileges:true"],
        "init": true,
        "stop_grace_period": "2s",
        "restart": "unless-stopped",
        "logging": { "driver": "json-file", "options": { "max-size": "1m", "max-file": "2" } },
    })
}

/// Wie die Fassung läuft. JSON ist auch gültiges YAML und braucht keine Sorge um
/// Anführungszeichen. `alone`: nur zum Ausprobieren, ohne Netz und mit einer Kopie.
fn compose(target: &ServerTarget, release: &str, alone: bool) -> String {
    let name = &target.place;
    let probe = format!("{name}_probe");
    let own = json!({ "path": "../../.env", "required": false });
    let mut app = json!({
        "image": format!("devwerft/{name}:{release}"),
        "environment": {
            "PUBLIC_URL": target.url,
            "HOST": "0.0.0.0",
            "PORT": "3000",
            "DATA_DIR": "/data",
        },
        "volumes": ["data:/data"],
        "read_only": true,
        "tmpfs": ["/tmp"],
        "cap_drop": ["ALL"],
        "security_opt": ["no-new-privileges:true"],
        // Sonst füllt ein gesprächiges Produkt nach Monaten den Server.
        "logging": { "driver": "json-file", "options": { "max-size": "10m", "max-file": "3" } },
    });
    if alone {
        // Ohne das Postfach aus `.env`, sonst ginge eine Erinnerung zweimal hinaus.
        app["env_file"] = json!(["vorgaben.env", "schluessel.env"]);
        app["container_name"] = json!(probe);
        app["restart"] = json!("no");
        app["network_mode"] = json!("none");
    } else {
        app["env_file"] = json!(["vorgaben.env", own, "schluessel.env"]);
        app["restart"] = json!("unless-stopped");
        app["networks"] = json!({ "web": { "aliases": [target.alias()] } });
    }
    let data = if alone { probe } else { format!("{name}_data") };
    let mut all = json!({
        "services": { "app": app },
        "volumes": { "data": { "name": data } },
    });
    if !alone {
        all["services"]["kopien"] = keeper();
        // Compose legt ihn nicht an und nimmt ihn deshalb auch nie weg.
        all["volumes"]["kopien"] = json!({ "name": format!("{name}_kopien"), "external": true });
        all["networks"] = json!({ "web": { "name": "devwerft-web", "external": true } });
    }
    format!("{all:#}\n")
}

/// Alles für `receive`, als gepacktes Archiv.
pub(super) fn pack(
    site: &Site,
    target: &ServerTarget,
    release: &str,
    keys: &[(String, String)],
    label: &str,
) -> Result<Vec<u8>, PublishError> {
    if !site.server {
        return Err(local(
            "Auf den eigenen Server gehen nur Produkte mit eigener Datenbank.",
        ));
    }
    let defaults =
        settings(&site.read_text(COMPOSE).unwrap_or_default()).map_err(PublishError::OwnRecipe)?;
    let keys: BTreeMap<String, String> = keys.iter().cloned().collect();
    let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    let mut add = |path: &Path, content: &[u8], mode: u32| {
        let mut header = Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(mode);
        archive
            .append_data(&mut header, path, content)
            .map_err(local)
    };
    for (path, text) in [
        ("compose.yaml", compose(target, release, false)),
        ("probe.yaml", compose(target, release, true)),
        ("vorgaben.env", env_file(defaults.iter())),
        ("schluessel.env", env_file(keys.iter())),
        ("produkt", label.to_string()),
    ] {
        add(Path::new(path), text.as_bytes(), 0o600)?;
    }
    let inside = Path::new("quelle");
    for file in &site.files {
        add(&inside.join(&file.path), &site.read(&file.path)?, 0o644)?;
    }
    // Entsteht erst beim Hinausgeben und steht deshalb nicht in der Liste (ADR-0073).
    if let Ok(label) = fs::read(site.root.join(KEY_FILE)) {
        add(&inside.join(KEY_FILE), &label, 0o644)?;
    }
    archive
        .into_inner()
        .and_then(GzEncoder::finish)
        .map_err(local)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> String {
        SERVER_FILES
            .iter()
            .find(|f| f.0 == COMPOSE)
            .unwrap()
            .1
            .replace("{{slug}}", "notizen")
    }

    #[test]
    fn die_vorlage_bringt_nichts_eigenes_mit() {
        assert_eq!(settings(&template()), Ok(BTreeMap::new()));
        assert_eq!(settings(""), Ok(BTreeMap::new()));
    }

    #[test]
    fn umgebungsvariablen_gehen_mit() {
        let text = template().replace(
            "    environment:\n",
            "    environment:\n      TZ: Europe/Berlin\n      LANGUAGE: \"de\" # Sprache\n      DEEPL_KEY: ${DEEPL_KEY:-}\n      SEATS: ${SEATS:-12}\n",
        );
        let found = settings(&text).unwrap();
        let pairs: Vec<_> = found
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [("LANGUAGE", "de"), ("SEATS", "12"), ("TZ", "Europe/Berlin")]
        );
    }

    #[test]
    fn eigene_vorgaben_fallen_auf() {
        for (old, new) in [
            ("    read_only: true\n", "    privileged: true\n"),
            ("      - data:/data\n", "      - /:/host\n"),
            ("services:\n", "services:\n  redis:\n    image: redis:8\n"),
        ] {
            let text = template().replacen(old, new, 1);
            assert!(settings(&text).is_err(), "{new}");
        }
    }

    #[test]
    fn werte_mit_sonderzeichen() {
        let all = BTreeMap::from([
            ("A".to_string(), r#"x$y"z"#.to_string()),
            ("B".to_string(), r#"it's $5 \ """#.to_string()),
        ]);
        assert_eq!(
            env_file(all.iter()),
            "A='x$y\"z'\nB=\"it's \\$5 \\\\ \\\"\\\"\"\n"
        );
    }

    #[test]
    fn zum_ausprobieren_ohne_netz_und_ohne_echte_eintraege() {
        let target = ServerTarget {
            host: "a".into(),
            port: 22,
            user: "root".into(),
            url: "https://a.de".into(),
            fingerprint: "x".into(),
            place: "dw-a_de".into(),
        };
        let read = |alone| -> serde_json::Value {
            serde_json::from_str(&compose(&target, "abc-1", alone)).unwrap()
        };
        let probe = read(true);
        assert_eq!(probe["services"]["app"]["network_mode"], "none");
        assert_eq!(probe["volumes"]["data"]["name"], "dw-a_de_probe");
        assert!(!probe.to_string().contains("../../.env"));
        assert!(!probe.to_string().contains("kopien"));
        let real = read(false);
        assert_eq!(real["volumes"]["data"]["name"], "dw-a_de_data");
        assert_eq!(real["services"]["app"]["image"], "devwerft/dw-a_de:abc-1");
        assert!(real["services"]["app"].get("ports").is_none());
        // Das Produkt kommt nicht an die Kopien, der Dienst dafür nicht ins Netz.
        let keeper = &real["services"]["kopien"];
        assert_eq!(keeper["image"], HELPER_IMAGE);
        assert_eq!(keeper["user"], "node");
        assert_eq!(keeper["read_only"], true);
        assert_eq!(keeper["cap_drop"], json!(["ALL"]));
        assert_eq!(keeper["security_opt"], json!(["no-new-privileges:true"]));
        assert_eq!(keeper["network_mode"], "none");
        assert!(keeper.get("env_file").is_none());
        assert_eq!(real["services"]["app"]["volumes"], json!(["data:/data"]));
        let program = keeper["environment"]["KEEPER"].as_str().unwrap();
        assert_eq!(program.replace("$$", "$"), KEEPER);
        assert_eq!(real["volumes"]["kopien"]["name"], "dw-a_de_kopien");
    }
}
