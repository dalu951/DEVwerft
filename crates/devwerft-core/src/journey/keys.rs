//! Zugangsschlüssel für Dienste, die ein Produkt benutzt, etwa Karten oder
//! Übersetzung (ADR-0129). Der Agent nennt in [`KEYS_FILE`], was gebraucht wird,
//! nie den Wert. Den trägt der Mensch in der App ein. Er liegt im Schlüsselbund
//! und erreicht als Umgebungsvariable nur das laufende Produkt.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::forge::{ForgeError, SecretStore};
use crate::publish::only_a_page;
use crate::url::{url_host_strict, validate_link};

/// Hier steht, welche Schlüssel ein Produkt braucht. Gehört zum Projekt.
pub const KEYS_FILE: &str = ".devwerft/keys.json";
/// Anleitung im Paket für den eigenen Server.
const SERVER_NOTE: &str = "ZUGANGSSCHLUESSEL.md";

const MAX_FILE: u64 = 64 * 1024;
const MAX_KEYS: usize = 12;
const MAX_TEXT: usize = 400;
/// Windows nimmt im Schlüsselbund höchstens 2560 Byte an, je Zeichen zwei.
const MAX_VALUE: usize = 1200;
/// Kürzeres fände sich überall und wäre kein Beweis für einen verratenen Schlüssel.
const TELLING: usize = 8;

/// Die Endung hält Variablen fern, die Programme steuern (`PATH`, `NODE_OPTIONS`).
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[A-Z][A-Z0-9_]{0,59}_(?:KEY|TOKEN|SECRET|PASSWORD|ID|SID)$")
        .expect("gültiges Muster")
});
/// Der Zugang zum Postfach gehört nur auf den Server. So kann keine Vorschau
/// eine echte E-Mail verschicken (ADR-0140).
const MAILBOX: [&str; 2] = ["SMTP_", "MAIL_"];
/// Mit diesen Anfängen bauen gängige Werkzeuge den Wert in die Seite ein.
const PUBLIC: [&str; 7] = [
    "VITE_",
    "PUBLIC_",
    "NEXT_PUBLIC_",
    "NUXT_PUBLIC_",
    "REACT_APP_",
    "EXPO_PUBLIC_",
    "GATSBY_",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cost {
    Free,
    /// Kostenlos bis zu einer Grenze.
    Limited,
    Paid,
    #[default]
    #[serde(other)]
    Unknown,
}

/// Ein Schlüssel, wie ihn der Agent nennt.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Declared {
    name: String,
    service: String,
    purpose: String,
    url: String,
    steps: String,
    cost: Cost,
    price: String,
}

#[derive(Deserialize)]
struct KeysFile {
    keys: Vec<Declared>,
}

/// Ein Schlüssel, wie ihn die Oberfläche zeigt. Den Wert kennt sie nie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProductKey {
    pub name: String,
    pub service: String,
    pub purpose: String,
    /// Wo man ihn bekommt. Fehlt, wenn die Adresse nicht zu gebrauchen ist.
    pub url: Option<String>,
    pub host: Option<String>,
    pub steps: String,
    pub cost: Cost,
    pub price: String,
    pub set: bool,
    /// Der Mensch will ihn erst später eintragen.
    pub later: bool,
    /// Das Produkt läuft ganz im Browser, jeder Besucher könnte ihn lesen.
    pub exposed: bool,
}

impl ProductKey {
    /// Wartet noch auf eine Entscheidung.
    pub fn open(&self) -> bool {
        !self.set && !self.later
    }
}

#[derive(Debug, Error)]
pub enum KeyError {
    #[error("Diesen Zugangsschlüssel braucht dein Produkt nicht mehr.")]
    Unknown,
    #[error(
        "Das sieht nicht nach einem Zugangsschlüssel aus. Kopiere ihn noch einmal, ohne Leerzeichen und in einer Zeile."
    )]
    Value,
    #[error(
        "In deinem Text steht ein Zugangsschlüssel, den du eingetragen hast. Nimm ihn heraus, sonst bekommt ihn der Agent zu sehen."
    )]
    Told,
    #[error(transparent)]
    Keychain(#[from] ForgeError),
    #[error("Die Liste der Zugangsschlüssel ließ sich nicht speichern: {0}")]
    Io(#[from] std::io::Error),
}

/// Liest, was der Agent genannt hat. Der Fehler ist ein Auftrag an ihn.
fn declared(project: &Path) -> Result<Vec<Declared>, String> {
    let file = project.join(KEYS_FILE);
    let Ok(meta) = fs::symlink_metadata(&file) else {
        return Ok(Vec::new());
    };
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err("it is not a small regular file".into());
    }
    let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let mut keys = serde_json::from_str::<KeysFile>(&text)
        .map_err(|e| e.to_string())?
        .keys;
    if keys.len() > MAX_KEYS {
        return Err(format!("at most {MAX_KEYS} keys are allowed"));
    }
    let mut seen = BTreeSet::new();
    for key in &mut keys {
        if !NAME.is_match(&key.name) {
            return Err(format!(
                "\"{}\" is no valid name. Use capital letters, digits and _, ending in _KEY, \
                 _TOKEN, _SECRET, _PASSWORD, _ID or _SID",
                plain(&key.name)
            ));
        }
        if MAILBOX.iter().any(|start| key.name.starts_with(start)) {
            return Err(format!(
                "{} must not be listed. Access to a mailbox is entered only on the server, in \
                 `.env` next to `compose.yaml`, so that a preview never sends a real e-mail. \
                 Remove it here, tell the user in `E-MAILS.md`, and let the product show its \
                 messages itself as long as there is no access",
                key.name
            ));
        }
        if !seen.insert(key.name.clone()) {
            return Err(format!("{} appears twice", key.name));
        }
        for text in [
            &mut key.service,
            &mut key.purpose,
            &mut key.steps,
            &mut key.price,
        ] {
            *text = plain(text);
        }
        if key.service.is_empty() || key.purpose.is_empty() {
            return Err(format!("{} needs \"service\" and \"purpose\"", key.name));
        }
    }
    Ok(keys)
}

/// Eine Zeile ohne Steuerzeichen und in vernünftiger Länge.
fn plain(text: &str) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ").chars().take(MAX_TEXT).collect()
}

/// Was an [`KEYS_FILE`] nicht stimmt, als Auftrag an den Agenten.
pub(super) fn flaw(project: &Path) -> Option<String> {
    declared(project)
        .err()
        .map(|why| format!("`{KEYS_FILE}` cannot be used: {why}.\n{FORMAT}"))
}

/// Ob ein Name etwas Geheimes meint. Kennungen dürfen oft öffentlich sein.
fn secret(name: &str) -> bool {
    !name.ends_with("_ID") && !name.ends_with("_SID")
}

/// Käme der Schlüssel zu jedem Besucher? Ein kleiner eigener Server, der ihn
/// selbst liest, behält ihn dagegen für sich.
fn exposed(name: &str, page: bool, server: Option<&str>) -> bool {
    PUBLIC.iter().any(|p| name.starts_with(p))
        || (page && !server.is_some_and(|text| text.contains(name)))
}

/// Der Quelltext hinter `node <datei>` im Startbefehl.
fn own_server(project: &Path) -> Option<String> {
    let text = fs::read_to_string(project.join("package.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut words = json["scripts"]["start"].as_str()?.split_whitespace();
    words.find(|w| *w == "node")?;
    let file = words.find(|w| !w.starts_with('-'))?;
    let inside = Path::new(file)
        .components()
        .all(|c| !matches!(c, std::path::Component::ParentDir));
    inside
        .then(|| fs::read_to_string(project.join(file)).ok())
        .flatten()
}

/// Was in der eigenen Liste steht: nur Namen, nie Werte.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    set: BTreeSet<String>,
    later: BTreeSet<String>,
}

type Entries = BTreeMap<String, Known>;

/// Die Schlüssel aller Produkte. Werte liegen ausschließlich im Schlüsselbund.
/// Die Datei merkt sich nur, welche es gibt. Sonst fragte jede Ansicht den
/// Schlüsselbund, und der will dafür manchmal entsperrt werden.
pub struct KeyStore<'a, S: SecretStore> {
    file: PathBuf,
    secrets: &'a S,
}

/// Umgebungsvariablen für das laufende Produkt.
pub type ProductEnv = Vec<(String, String)>;

fn entry(project: &Path) -> String {
    project.to_string_lossy().into_owned()
}

fn secret_key(project: &Path, name: &str) -> String {
    format!("product-key:{}:{name}", project.display())
}

impl<'a, S: SecretStore> KeyStore<'a, S> {
    pub fn new(file: &Path, secrets: &'a S) -> Self {
        Self {
            file: file.to_path_buf(),
            secrets,
        }
    }

    fn known(&self, project: &Path) -> Known {
        crate::damaged::read::<Entries>(&self.file)
            .unwrap_or_default()
            .remove(&entry(project))
            .unwrap_or_default()
    }

    fn change<T>(
        &self,
        project: &Path,
        work: impl FnOnce(&mut Known) -> Result<T, KeyError>,
    ) -> Result<T, KeyError> {
        crate::storage::with_path_lock(&self.file, || {
            let mut all: Entries = crate::damaged::read(&self.file)?;
            let known = all.entry(entry(project)).or_default();
            let out = work(known)?;
            if *known == Known::default() {
                all.remove(&entry(project));
            }
            let text = serde_json::to_string_pretty(&all).map_err(std::io::Error::other)?;
            crate::storage::write_atomic(&self.file, text.as_bytes())?;
            Ok(out)
        })
    }

    /// Alles, was das Produkt braucht. Eine unlesbare Liste ist leer, darum
    /// kümmert sich die Endkontrolle.
    pub fn list(&self, project: &Path) -> Vec<ProductKey> {
        let keys = declared(project).unwrap_or_default();
        if keys.is_empty() {
            return Vec::new();
        }
        let known = self.known(project);
        let page = only_a_page(project);
        let server = page.then(|| own_server(project)).flatten();
        keys.into_iter()
            .map(|key| {
                let url = validate_link(&key.url)
                    .ok()
                    .filter(|url| url.starts_with("https://"))
                    .map(str::to_string);
                ProductKey {
                    host: url.as_deref().and_then(url_host_strict),
                    url,
                    set: known.set.contains(&key.name),
                    later: known.later.contains(&key.name),
                    exposed: exposed(&key.name, page, server.as_deref()),
                    name: key.name,
                    service: key.service,
                    purpose: key.purpose,
                    steps: key.steps,
                    cost: key.cost,
                    price: key.price,
                }
            })
            .collect()
    }

    /// Legt einen Schlüssel in den Schlüsselbund oder ersetzt ihn.
    pub fn put(&self, project: &Path, name: &str, value: &str) -> Result<(), KeyError> {
        let value = value.trim();
        if value.is_empty()
            || value.len() > MAX_VALUE
            || value.contains(|c: char| c.is_whitespace() || c.is_control())
        {
            return Err(KeyError::Value);
        }
        let wanted = declared(project).unwrap_or_default();
        if !wanted.iter().any(|k| k.name == name) {
            return Err(KeyError::Unknown);
        }
        self.change(project, |known| {
            self.secrets.set(&secret_key(project, name), value)?;
            known.later.remove(name);
            known.set.insert(name.to_string());
            Ok(())
        })
    }

    /// Löscht einen Schlüssel. Danach gilt er als aufgeschoben, sonst hielte
    /// die nächste Pflege deshalb an.
    pub fn forget(&self, project: &Path, name: &str) -> Result<(), KeyError> {
        self.change(project, |known| {
            self.secrets.delete(&secret_key(project, name))?;
            if known.set.remove(name) {
                known.later.insert(name.to_string());
            }
            Ok(())
        })
    }

    /// Löscht alles zu diesem Produkt, auch Schlüssel, die es nicht mehr nennt.
    pub fn forget_all(&self, project: &Path) -> Result<(), KeyError> {
        if self.known(project) == Known::default() {
            return Ok(());
        }
        self.change(project, |known| {
            for name in &known.set {
                self.secrets.delete(&secret_key(project, name))?;
            }
            *known = Known::default();
            Ok(())
        })
    }

    /// Ohne die fehlenden Schlüssel weitermachen.
    pub fn postpone(&self, project: &Path) -> Result<(), KeyError> {
        let open: Vec<ProductKey> = self.list(project);
        self.change(project, |known| {
            let names = open.into_iter().filter(ProductKey::open).map(|k| k.name);
            known.later.extend(names);
            Ok(())
        })
    }

    /// Was das laufende Produkt bekommt. Nur, was es gerade noch nennt.
    pub fn env(&self, project: &Path) -> Result<ProductEnv, KeyError> {
        let known = self.known(project);
        if known.set.is_empty() {
            return Ok(Vec::new());
        }
        let mut env = Vec::new();
        for key in declared(project).unwrap_or_default() {
            if known.set.contains(&key.name)
                && let Some(value) = self.secrets.get(&secret_key(project, &key.name))?
            {
                env.push((key.name, value));
            }
        }
        Ok(env)
    }

    /// Werte, die nirgends auftauchen dürfen, auch von Schlüsseln, die das
    /// Produkt nicht mehr nennt.
    fn values(&self, project: &Path) -> Result<Vec<String>, KeyError> {
        let mut env = Vec::new();
        for name in self.known(project).set {
            if let Some(value) = self.secrets.get(&secret_key(project, &name))? {
                env.push((name, value));
            }
        }
        Ok(telling(&env))
    }

    /// Hält einen Text für den Agenten auf, in dem ein Schlüssel steht.
    pub fn refuse(&self, project: &Path, text: &str) -> Result<(), KeyError> {
        if self.values(project)?.iter().any(|v| text.contains(v)) {
            Err(KeyError::Told)
        } else {
            Ok(())
        }
    }
}

/// Die Werte, deren Auftauchen etwas verrät.
pub(crate) fn telling(env: &[(String, String)]) -> Vec<String> {
    env.iter()
        .filter(|(name, value)| secret(name) && value.len() >= TELLING)
        .map(|(_, value)| value.clone())
        .collect()
}

/// Was der Weg über die Schlüssel eines Produkts wissen muss.
pub trait Keys {
    fn list(&self, project: &Path) -> Vec<ProductKey>;
    /// Dateien aus `files`, in denen ein eingetragener Schlüssel steht.
    fn told_in(&self, project: &Path, files: &[String]) -> Result<Vec<String>, String>;
}

impl<S: SecretStore> Keys for KeyStore<'_, S> {
    fn list(&self, project: &Path) -> Vec<ProductKey> {
        KeyStore::list(self, project)
    }

    fn told_in(&self, project: &Path, files: &[String]) -> Result<Vec<String>, String> {
        let values = self.values(project).map_err(|e| e.to_string())?;
        if values.is_empty() {
            return Ok(Vec::new());
        }
        Ok(files
            .iter()
            .filter(|file| {
                let file = project.join(file);
                fs::symlink_metadata(&file).is_ok_and(|m| m.is_file())
                    && fs::read(&file).is_ok_and(|bytes| {
                        let text = String::from_utf8_lossy(&bytes);
                        values.iter().any(|v| text.contains(v.as_str()))
                    })
            })
            .cloned()
            .collect())
    }
}

const FORMAT: &str = r#"Format of `.devwerft/keys.json`: {"keys": [{"name": "OPENWEATHER_API_KEY", "service": "name of the service", "purpose": "what the product needs it for", "url": "https page where the user gets the key", "steps": "how to get it there, in one or two plain sentences", "cost": "free, limited (free up to a limit) or paid", "price": "what it costs, in a few words"}]}. Write purpose, steps and price for someone who cannot program, in the language of the product."#;

/// Regeln für Dienste mit Schlüssel, passend dazu, ob das Produkt einen Server hat.
pub(super) fn rules(server: bool) -> String {
    let place = if server {
        "Only code in `server/` reads it, from `process.env` at the moment of use. The page asks \
         the own server, and that calls the service. The key never appears on the page, in an \
         answer to the browser, in an address the browser opens, in a log or in an error message."
    } else {
        "This product runs in the browser, where every visitor could read a key, so build with \
         services that need none. If a wished feature is impossible without one, leave it out and \
         list the key anyway, so that DEVwerft can explain it."
    };
    format!(
        "- Access keys: prefer services that need no key (weather: Open-Meteo). If there is no \
         such service, list the key in `.devwerft/keys.json`; DEVwerft asks the user for it, keeps \
         it in the keychain and passes it only to the running product. You never get to see it. \
         Never write a key, not even an invented one, into a file. {place} Without the key the \
         product still starts and says in plain words what is missing. Tests use a stand-in \
         instead of the service. {FORMAT}"
    )
}

/// Welche Schlüssel da sind und welche nicht, damit ein Agent Fehlendes nicht
/// für einen Fehler im Code hält.
pub(super) fn standing(keys: &[ProductKey]) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let lines: String = keys
        .iter()
        .map(|key| {
            let state = if key.set {
                "entered by the user, only the running product gets it. If the service refuses it, \
                 that is not a fault in the code"
            } else {
                "not entered yet. A plain message instead of the feature is correct, not a fault"
            };
            format!("\n- {}: {state}", key.name)
        })
        .collect();
    format!("\n\nAccess keys of this product:{lines}")
}

/// Bereitet ein Paket für den eigenen Server darauf vor, dass der Mensch dort
/// seine Schlüssel einträgt. Gibt die neuen Dateien zurück.
pub(crate) fn pack(copy: &Path) -> std::io::Result<Vec<String>> {
    let keys = declared(copy).unwrap_or_default();
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let compose = copy.join("compose.yaml");
    if let Ok(text) = fs::read_to_string(&compose) {
        let lines: String = keys
            .iter()
            .filter(|k| !text.contains(&k.name))
            .map(|k| format!("      {0}: ${{{0}:-}}\n", k.name))
            .collect();
        const PLACE: &str = "    environment:\n";
        fs::write(
            &compose,
            text.replacen(PLACE, &format!("{PLACE}{lines}"), 1),
        )?;
    }
    let lines: String = keys.iter().map(|k| format!("{}=''\n", k.name)).collect();
    let list: String = keys
        .iter()
        .map(|k| format!("- `{}`: {}. {}\n", k.name, k.service, k.purpose))
        .collect();
    let note = format!(
        "# Zugangsschlüssel\n\nDeine Schlüssel sind in diesem Paket nicht enthalten. Lege auf dem Server neben \
         `compose.yaml` eine Datei mit dem Namen `.env` an und trage sie zwischen den Strichen ein:\n\n\
         ```sh\n{lines}```\n\nDanach startest du wie gewohnt. Gib die Datei `.env` nie weiter.\n\n\
         *Your keys are not part of this package. On the server, create a file named `.env` next to \
         `compose.yaml` with the lines above and put each key between the quotes. Never share that file.*\n\n{list}"
    );
    fs::write(copy.join(SERVER_NOTE), note)?;
    Ok(vec![SERVER_NOTE.into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_namen_die_kein_programm_steuern() {
        for good in ["DEEPL_API_KEY", "TWILIO_ACCOUNT_SID", "WIKI_PASSWORD"] {
            assert!(NAME.is_match(good), "{good}");
        }
        for bad in [
            "PATH",
            "NODE_OPTIONS",
            "LD_PRELOAD",
            "PORT",
            "deepl_key",
            "_KEY",
            "A B_KEY",
            "X_KEY\n",
        ] {
            assert!(!NAME.is_match(bad), "{bad:?}");
        }
    }

    #[test]
    fn im_browser_ist_ein_schluessel_fuer_alle_lesbar() {
        assert!(exposed("VITE_MAP_KEY", false, None));
        assert!(exposed("MAP_KEY", true, None));
        assert!(!exposed("MAP_KEY", false, None));
        let server = "const key = process.env.MAP_KEY";
        assert!(!exposed("MAP_KEY", true, Some(server)));
        assert!(exposed("OTHER_KEY", true, Some(server)));
    }

    #[test]
    fn kennungen_und_kurzes_verraten_nichts() {
        let env = [
            ("A_KEY", "geheim-123"),
            ("A_ID", "oeffentlich-1"),
            ("B_KEY", "kurz"),
        ]
        .map(|(n, v)| (n.to_string(), v.to_string()));
        assert_eq!(telling(&env), ["geheim-123"]);
    }
}
