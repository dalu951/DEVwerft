//! Ablage der Modell-Profile. Metadaten liegen als JSON im App-Ordner, die
//! Zugangsschlüssel ausschließlich im Schlüsselbund.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::check::ModelCheck;
use super::env::{HarnessEnv, harness_env};
use super::error::ModelError;
use super::profile::{ModelProfile, NewProfile, keyless};
use crate::forge::SecretStore;
use crate::harness::HarnessKind;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSettings {
    #[serde(default)]
    pub profiles: Vec<ModelProfile>,
    /// Welches Profil ein Harness nutzt. Fehlt der Eintrag, nutzt das Harness
    /// seine eigene Anmeldung.
    #[serde(default)]
    pub use_for: BTreeMap<HarnessKind, String>,
    /// Profil für Läufe ohne Aufsicht, falls die übliche Anmeldung sie nicht
    /// erlaubt (ADR-0081).
    #[serde(default)]
    pub alone: BTreeMap<HarnessKind, String>,
}

pub struct ModelStore<'a, S: SecretStore> {
    file: PathBuf,
    secrets: &'a S,
}

impl<'a, S: SecretStore> ModelStore<'a, S> {
    pub fn new(file: &Path, secrets: &'a S) -> Self {
        Self {
            file: file.to_path_buf(),
            secrets,
        }
    }

    pub fn load(&self) -> Result<ModelSettings, ModelError> {
        match fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| ModelError::Storage(format!("Datei beschädigt: {e}"))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(ModelSettings::default()),
            Err(err) => Err(ModelError::Storage(err.to_string())),
        }
    }

    /// Speichert ein neues oder geändertes Profil. Ein leerer Schlüssel lässt
    /// den gespeicherten Schlüssel unverändert.
    pub fn save_profile(
        &self,
        form: &NewProfile,
        key: Option<&str>,
    ) -> Result<ModelProfile, ModelError> {
        let mut profile = form.validate()?;
        let mut settings = self.load()?;
        let existing = settings.profiles.iter().position(|p| p.id == profile.id);
        let key = key
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .or_else(|| existing.map_or_else(|| keyless(&profile.base_url), |_| None));
        match (key, existing) {
            (Some(key), _) => {
                if key.chars().any(|c| c.is_control() || c.is_whitespace()) {
                    return Err(ModelError::Invalid(
                        "Der Zugangsschlüssel enthält ungültige Zeichen.".into(),
                    ));
                }
                self.secrets
                    .set(&secret_key(&profile.id), key)
                    .map_err(keychain)?;
            }
            (None, None) => {
                return Err(ModelError::Invalid(
                    "Bitte den Zugangsschlüssel angeben.".into(),
                ));
            }
            (None, Some(_)) => {}
        }
        match existing {
            Some(index) => {
                let old = &settings.profiles[index];
                if old.same_model(&profile) {
                    profile.check = old.check.clone();
                    profile.images = old.images;
                }
                settings.profiles[index] = profile.clone();
            }
            None => settings.profiles.push(profile.clone()),
        }
        // Passt das Profil nach einer Änderung nicht mehr zum Harness, wird
        // die Zuordnung gelöst statt beim Sitzungsstart zu scheitern.
        for uses in [&mut settings.use_for, &mut settings.alone] {
            uses.retain(|harness, id| {
                id != &profile.id || harness_env(*harness, &profile, "x").is_ok()
            });
        }
        self.write(&settings)?;
        Ok(profile)
    }

    /// Hält das Ergebnis einer Probe fest. `false`: Das Profil wurde
    /// inzwischen geändert oder entfernt, das Ergebnis gilt also nicht mehr.
    pub fn save_check(
        &self,
        checked: &ModelProfile,
        check: ModelCheck,
    ) -> Result<bool, ModelError> {
        self.note(checked, |profile| profile.check = Some(check))
    }

    /// Wie [`Self::save_check`], für die Frage, ob das Modell Bilder versteht.
    pub fn save_images(&self, checked: &ModelProfile, images: bool) -> Result<bool, ModelError> {
        self.note(checked, |profile| profile.images = Some(images))
    }

    fn note(
        &self,
        checked: &ModelProfile,
        change: impl FnOnce(&mut ModelProfile),
    ) -> Result<bool, ModelError> {
        let mut settings = self.load()?;
        let Some(profile) = settings
            .profiles
            .iter_mut()
            .find(|p| p.id == checked.id && p.same_model(checked))
        else {
            return Ok(false);
        };
        change(profile);
        self.write(&settings)?;
        Ok(true)
    }

    pub fn remove(&self, id: &str) -> Result<(), ModelError> {
        let mut settings = self.load()?;
        settings.profiles.retain(|p| p.id != id);
        settings.use_for.retain(|_, used| used != id);
        settings.alone.retain(|_, used| used != id);
        self.write(&settings)?;
        self.secrets.delete(&secret_key(id)).map_err(keychain)
    }

    /// Legt fest, welches Profil ein Harness nutzt (`None`: eigene Anmeldung).
    pub fn use_for(&self, harness: HarnessKind, id: Option<&str>) -> Result<(), ModelError> {
        self.assign(harness, id, |settings| &mut settings.use_for)
    }

    /// Legt fest, welches Profil einspringt, wenn die übliche Anmeldung keine
    /// Läufe ohne Aufsicht erlaubt (ADR-0081).
    pub fn use_alone(&self, harness: HarnessKind, id: Option<&str>) -> Result<(), ModelError> {
        self.assign(harness, id, |settings| &mut settings.alone)
    }

    fn assign(
        &self,
        harness: HarnessKind,
        id: Option<&str>,
        uses: impl Fn(&mut ModelSettings) -> &mut BTreeMap<HarnessKind, String>,
    ) -> Result<(), ModelError> {
        let mut settings = self.load()?;
        match id {
            None => {
                uses(&mut settings).remove(&harness);
            }
            Some(id) => {
                harness_env(harness, find(&settings, id)?, "x")?;
                uses(&mut settings).insert(harness, id.to_string());
            }
        }
        self.write(&settings)
    }

    pub fn profile(&self, id: &str) -> Result<ModelProfile, ModelError> {
        find(&self.load()?, id).cloned()
    }

    pub fn key(&self, profile: &ModelProfile) -> Result<String, ModelError> {
        self.secrets
            .get(&secret_key(&profile.id))
            .map_err(keychain)?
            .ok_or_else(|| ModelError::MissingKey(profile.name.clone()))
    }

    /// Umgebung, die `harness` gerade nutzt, ohne den Schlüssel zu öffnen. Nur
    /// für Fragen zum Modell. Womit ein Lauf startet, entscheidet
    /// [`crate::logins::route`].
    pub fn outline(&self, harness: HarnessKind) -> Result<HarnessEnv, ModelError> {
        let settings = self.load()?;
        match settings.use_for.get(&harness) {
            Some(id) => harness_env(harness, find(&settings, id)?, "x"),
            None => Ok(HarnessEnv::default()),
        }
    }

    /// Ob Bilder beim Modell ankommen, das `harness` gerade nutzt. `None`:
    /// unbekannt, weil das eigene Modell noch nicht geprüft ist oder der Agent
    /// mit seiner eigenen Anmeldung selbst eines wählt.
    pub fn sees_images(&self, harness: HarnessKind) -> Result<Option<bool>, ModelError> {
        let settings = self.load()?;
        match settings.use_for.get(&harness) {
            Some(id) => Ok(find(&settings, id)?.images),
            None => Ok(match harness {
                // Die Standardmodelle hinter diesen Anmeldungen verstehen Bilder.
                HarnessKind::Claude
                | HarnessKind::Codex
                | HarnessKind::Gemini
                | HarnessKind::Antigravity => Some(true),
                HarnessKind::Qwen | HarnessKind::Kimi | HarnessKind::OpenCode => None,
            }),
        }
    }

    /// Umgebung für `harness` mit dem Profil `id`, unabhängig davon, welches
    /// Profil dem Harness sonst zugeordnet ist (z. B. für Modell-Vergleiche).
    pub fn profile_env(&self, harness: HarnessKind, id: &str) -> Result<HarnessEnv, ModelError> {
        let profile = self.profile(id)?;
        harness_env(harness, &profile, "x")?;
        let key = self.key(&profile)?;
        harness_env(harness, &profile, &key)
    }

    fn write(&self, settings: &ModelSettings) -> Result<(), ModelError> {
        let text = serde_json::to_string_pretty(settings)
            .map_err(|e| ModelError::Storage(e.to_string()))?;
        crate::storage::write_atomic(&self.file, text.as_bytes())
            .map_err(|e| ModelError::Storage(e.to_string()))
    }
}

fn find<'s>(settings: &'s ModelSettings, id: &str) -> Result<&'s ModelProfile, ModelError> {
    settings
        .profiles
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| ModelError::NotFound(id.to_string()))
}

fn secret_key(id: &str) -> String {
    format!("model-key:{id}")
}

fn keychain(err: crate::forge::ForgeError) -> ModelError {
    ModelError::Keychain(err.to_string())
}
