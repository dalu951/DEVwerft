//! Lernen ein- und ausschalten über die Benutzer-Einstellung von ECC im
//! Datenordner (`config.json`, `disabled`). Die installierten ECC-Dateien
//! bleiben unverändert, damit die Einrichtung nicht als beschädigt gilt.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Datenordner des Lernens wie bei ECC: `CLV2_HOMUNCULUS_DIR`, sonst
/// `$XDG_DATA_HOME/ecc-homunculus`, sonst `~/.local/share/ecc-homunculus`.
pub fn data_dir(env: impl Fn(&str) -> Option<String>, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = env("CLV2_HOMUNCULUS_DIR").filter(|d| Path::new(d).is_absolute()) {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = env("XDG_DATA_HOME").filter(|d| Path::new(d).is_absolute()) {
        return Some(PathBuf::from(dir).join("ecc-homunculus"));
    }
    home.map(|home| home.join(".local/share/ecc-homunculus"))
}

/// Schalter für das Lernen.
pub struct LearningSwitch {
    dir: PathBuf,
}

impl LearningSwitch {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Lernen ist an, wenn der Beobachter eingeschaltet und nichts pausiert ist.
    pub fn enabled(&self) -> bool {
        if self.dir.join("disabled").exists() {
            return false;
        }
        self.config()
            .ok()
            .and_then(|config| config.pointer("/observer/enabled")?.as_bool())
            .unwrap_or(false)
    }

    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut config = self.config()?;
        if !config.is_object() {
            config = json!({});
        }
        let object = config.as_object_mut().expect("Objekt");
        object.entry("version").or_insert_with(|| json!("2.1"));
        let observer = object.entry("observer").or_insert_with(|| json!({}));
        if !observer.is_object() {
            *observer = json!({});
        }
        observer["enabled"] = json!(enabled);
        let json = serde_json::to_string_pretty(&config).map_err(io::Error::other)?;
        crate::storage::write_atomic(&self.dir.join("config.json"), (json + "\n").as_bytes())?;

        let paused = self.dir.join("disabled");
        if enabled {
            match fs::remove_file(paused) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
                _ => {}
            }
        } else {
            fs::write(paused, "Von DEVwerft pausiert.\n")?;
        }
        Ok(())
    }

    fn config(&self) -> io::Result<Value> {
        match fs::read_to_string(self.dir.join("config.json")) {
            Ok(content) => serde_json::from_str(&content)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(json!({})),
            Err(err) => Err(err),
        }
    }
}
