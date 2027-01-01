//! Lokales Modell in einem Schritt (ADR-0068): Rechner ansehen, passendes
//! Modell vorschlagen, nach Zustimmung laden, starten, als Profil eintragen,
//! prüfen und dem Agenten zuordnen.

mod catalog;
mod engine;
mod error;
mod fit;
mod hardware;
mod net;
mod servers;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

pub use catalog::{LocalModel, catalog};
pub(crate) use engine::unpack;
pub use engine::{Package, VERSION};
pub use error::LocalError;
pub use fit::{Fit, Rating, rate};
pub use hardware::{Gpu, Hardware, free_space};
pub use net::Net;
pub use servers::{Found, Places};

use engine::Engine;
use hardware::used_space;

use super::check::{CheckEvent, Grade, check};
use super::env::accepted_apis;
use super::error::ModelError;
use super::profile::{ApiKind, ModelProfile, NewProfile};
use super::store::ModelStore;
use crate::ecc::SystemRunner;
use crate::forge::{HttpClient, SecretStore};
use crate::harness::HarnessKind;

/// Anschluss der eigenen Laufzeit, abseits der üblichen von Ollama.
pub const PORT: u16 = 21_434;

/// Alles, was sich in Tests austauschen lässt.
pub struct Config {
    /// Ordner für Laufzeit und Modelle.
    pub root: PathBuf,
    pub port: u16,
    pub places: Places,
    pub catalog: Vec<LocalModel>,
    pub package: Option<Package>,
    /// Rechner und freier Platz, sonst wird nachgesehen.
    pub machine: Option<(Hardware, u64)>,
}

impl Config {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            port: PORT,
            places: Places::default(),
            catalog: catalog(),
            package: Package::here(),
            machine: None,
        }
    }
}

/// Ein angebotenes Modell mit der Einschätzung für diesen Rechner.
#[derive(Debug, Clone, Serialize)]
pub struct Offer {
    #[serde(flatten)]
    pub model: LocalModel,
    #[serde(flatten)]
    pub rating: Rating,
    /// Was dafür noch zu laden ist, mit Laufzeit, in Byte.
    pub download: u64,
    /// Fehlender Platz auf der Festplatte in Byte, 0: reicht.
    pub missing_space: u64,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    pub hardware: Hardware,
    pub free_space: u64,
    pub offers: Vec<Offer>,
    /// Vorschlag, `None`: Für diesen Rechner rät DEVwerft ab.
    pub recommended: Option<String>,
    /// Server, die schon laufen.
    pub servers: Vec<Found>,
    /// Adresse des Ollama, das benutzt wird, `None`: das eigene.
    pub uses: Option<String>,
    /// Was DEVwerft selbst auf der Festplatte belegt, in Byte.
    pub used_space: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SetupRequest {
    pub model: String,
    /// Agent, der das Modell danach nutzt.
    pub harness: HarnessKind,
    /// Der Nutzer weiß, dass es auf diesem Rechner sehr langsam wird.
    #[serde(default)]
    pub accept_slow: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// Laufzeit laden.
    Engine,
    Unpack,
    Start,
    /// Modell laden.
    Model,
    Check,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "type")]
pub enum SetupEvent {
    Phase { phase: Phase },
    Bytes { done: u64, total: u64 },
    Check { event: CheckEvent },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub profile: ModelProfile,
    pub grade: Grade,
    /// Ob der Agent das Modell jetzt nutzt. Nach einer schlechten Probe nicht.
    pub assigned: bool,
}

/// Was DEVwerft eingerichtet hat, damit Entfernen nichts Fremdes trifft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Installed {
    id: String,
    /// Adresse des Ollama.
    address: String,
    tag: String,
    variant: String,
    /// Das Modell war vorher noch nicht da.
    loaded: bool,
}

pub struct LocalModels {
    config: Config,
    engine: Engine,
}

/// Welches Ollama ein Modell bekommt.
struct Target {
    address: String,
    own: bool,
    has_model: bool,
}

impl LocalModels {
    pub fn new(config: Config) -> Self {
        let engine = Engine::new(config.root.clone(), config.port);
        Self { config, engine }
    }

    pub fn name(&self, id: &str) -> String {
        let known = self.config.catalog.iter().find(|m| m.id == id);
        known.map_or_else(|| id.to_string(), |m| m.name.clone())
    }

    /// Lizenz oder Nutzungsregeln (`policy`) eines Modells aus der Liste.
    pub fn page(&self, id: &str, policy: bool) -> Option<String> {
        let model = self.config.catalog.iter().find(|m| m.id == id)?;
        if policy {
            model.policy_url.clone()
        } else {
            Some(model.license_url.clone())
        }
    }

    fn net(stop: &Arc<AtomicBool>) -> Net {
        Net {
            stop: Arc::clone(stop),
        }
    }

    fn hardware(&self) -> Hardware {
        match &self.config.machine {
            Some((hardware, _)) => hardware.clone(),
            None => Hardware::read(&SystemRunner),
        }
    }

    fn free(&self, own: bool) -> u64 {
        if let Some((_, free)) = &self.config.machine {
            return *free;
        }
        let place = if own {
            self.config.root.clone()
        } else {
            ollama_models()
        };
        free_space(&place).unwrap_or(0)
    }

    /// Liegt das Modell schon in der eigenen Laufzeit, bleibt es dort. Sonst
    /// wird ein laufendes Ollama genutzt, wenn es das Modell hat oder neu
    /// genug dafür ist.
    fn target(&self, found: &[Found], model: &LocalModel, own_tags: &[String]) -> Target {
        let system = found
            .iter()
            .find(|f| f.server == super::ServerKind::Ollama)
            .map(|f| {
                let has_model = f.models.contains(&model.tag);
                let recent = f
                    .version
                    .as_deref()
                    .is_some_and(|v| servers::at_least(v, VERSION));
                (f, has_model, has_model || recent)
            });
        match system {
            Some((f, has_model, true)) if !own_tags.contains(&model.tag) => Target {
                address: f.address.clone(),
                own: false,
                has_model,
            },
            _ => Target {
                address: self.engine.address(),
                own: true,
                has_model: own_tags.contains(&model.tag),
            },
        }
    }

    /// Modelle der eigenen Laufzeit, auch wenn sie gerade nicht läuft.
    fn own_tags(&self) -> Vec<String> {
        self.installed()
            .into_iter()
            .filter(|i| i.address == self.engine.address())
            .map(|i| i.tag)
            .collect()
    }

    fn offer(&self, model: &LocalModel, hardware: &Hardware, target: &Target) -> Offer {
        let mut download = 0;
        let mut space = 0;
        if !target.has_model {
            download += model.size;
            space += model.size;
        }
        if target.own
            && !self.engine.is_current()
            && let Some(package) = &self.config.package
        {
            download += package.size;
            space += package.size + package.unpacked;
        }
        // Angefangenes liegt schon auf der Platte und zählt nicht doppelt.
        let begun = if target.own && self.installed().is_empty() {
            used_space(&self.config.root)
        } else {
            0
        };
        // Eine volle Systemplatte macht jeden Rechner unbrauchbar.
        let spare = if space > 0 { 5_000_000_000 } else { 0 };
        Offer {
            model: model.clone(),
            rating: rate(model, hardware),
            download,
            missing_space: (space + spare).saturating_sub(self.free(target.own) + begun),
            installed: self.installed().iter().any(|i| i.id == model.id),
        }
    }

    /// Sieht sich den Rechner an. Lädt und startet nichts.
    pub fn overview(&self) -> Overview {
        let net = Self::net(&Arc::default());
        let hardware = self.hardware();
        let servers = servers::find(&net, &self.config.places);
        let own_tags = self.own_tags();
        let mut uses = None;
        let offers: Vec<Offer> = self
            .config
            .catalog
            .iter()
            .map(|model| {
                let target = self.target(&servers, model, &own_tags);
                if !target.own {
                    uses = Some(target.address.clone());
                }
                self.offer(model, &hardware, &target)
            })
            .collect();
        let supported = uses.is_some() || self.config.package.is_some();
        Overview {
            recommended: offers
                .iter()
                .find(|o| supported && o.rating.fit == Fit::Good && o.missing_space == 0)
                .map(|o| o.model.id.clone()),
            free_space: self.free(uses.is_none()),
            hardware,
            offers,
            servers,
            uses,
            used_space: used_space(&self.config.root),
        }
    }

    /// Der ganze Weg. Rechnet noch einmal nach, statt der Oberfläche zu
    /// glauben, und lässt sich jederzeit anhalten und später fortsetzen.
    pub fn setup<S: SecretStore, H: HttpClient>(
        &self,
        request: &SetupRequest,
        store: &ModelStore<'_, S>,
        http: &H,
        stop: &Arc<AtomicBool>,
        on: &mut dyn FnMut(SetupEvent),
    ) -> Result<Outcome, LocalError> {
        let net = Self::net(stop);
        let model = self
            .config
            .catalog
            .iter()
            .find(|m| m.id == request.model)
            .ok_or(LocalError::UnknownModel)?;
        let apis = accepted_apis(request.harness);
        let api = *apis.first().ok_or_else(|| {
            LocalError::Model(ModelError::OwnLoginOnly(request.harness.label().into()))
        })?;

        let found = servers::find(&net, &self.config.places);
        let mut target = self.target(&found, model, &self.own_tags());
        let offer = self.offer(model, &self.hardware(), &target);
        match offer.rating.fit {
            Fit::TooBig => return Err(LocalError::TooBig),
            Fit::Slow if !request.accept_slow => return Err(LocalError::Slow),
            _ => {}
        }
        if offer.missing_space > 0 {
            return Err(LocalError::NoSpace(offer.missing_space));
        }
        if !target.has_model {
            // Nie viel mehr laden, als der Nutzer zugestimmt hat.
            let size = servers::size_now(&net, &self.config.places, model)?;
            if size > model.size / 10 * 11 {
                return Err(LocalError::Changed(size));
            }
        }

        if target.own {
            if !self.engine.is_current() {
                let package = self
                    .config
                    .package
                    .as_ref()
                    .ok_or(LocalError::Unsupported)?;
                on(SetupEvent::Phase {
                    phase: Phase::Engine,
                });
                // Zwei Meldungen teilen sich denselben Empfänger.
                let on = std::cell::RefCell::new(&mut *on);
                self.engine.install(
                    &net,
                    package,
                    &mut |done| {
                        on.borrow_mut()(SetupEvent::Bytes {
                            done,
                            total: package.size,
                        })
                    },
                    &mut || {
                        on.borrow_mut()(SetupEvent::Phase {
                            phase: Phase::Unpack,
                        })
                    },
                )?;
            }
            on(SetupEvent::Phase {
                phase: Phase::Start,
            });
            self.engine.wake(&net)?;
            // Die Liste kann lügen, wenn jemand den Ordner geleert hat.
            target.has_model = servers::tags(&net, &target.address)?.contains(&model.tag);
        }

        if !target.has_model {
            on(SetupEvent::Phase {
                phase: Phase::Model,
            });
            servers::pull(&net, &target.address, &model.tag, &mut |done| {
                on(SetupEvent::Bytes {
                    done: done.min(model.size),
                    total: model.size,
                })
            })?;
        }
        let variant = model.variant(offer.rating.context);
        self.remember(Installed {
            id: model.id.clone(),
            address: target.address.clone(),
            tag: model.tag.clone(),
            variant: variant.clone(),
            loaded: !target.has_model,
        })?;
        servers::create(
            &net,
            &target.address,
            &model.tag,
            &variant,
            offer.rating.context,
        )?;

        let profile = self.profile(store, model, api, &target.address, &variant)?;
        let checked = match profile.check.clone() {
            Some(done) if done.grade() == Grade::Good => done,
            _ => {
                on(SetupEvent::Phase {
                    phase: Phase::Check,
                });
                let done = check(
                    http,
                    profile.api,
                    &profile.base_url,
                    &store.key(&profile)?,
                    &profile.model,
                    Arc::clone(stop),
                    &mut |event| on(SetupEvent::Check { event }),
                )
                .map_err(|err| match err {
                    ModelError::Stopped => LocalError::Stopped,
                    other => other.into(),
                })?;
                store.save_check(&profile, done.clone())?;
                done
            }
        };
        let grade = checked.grade();
        let assigned = grade != Grade::Bad;
        if assigned {
            store.use_for(request.harness, Some(&profile.id))?;
        }
        Ok(Outcome {
            profile: ModelProfile {
                check: Some(checked),
                ..profile
            },
            grade,
            assigned,
        })
    }

    /// Das vorhandene Profil für dieses Modell oder ein neues.
    fn profile<S: SecretStore>(
        &self,
        store: &ModelStore<'_, S>,
        model: &LocalModel,
        api: ApiKind,
        address: &str,
        variant: &str,
    ) -> Result<ModelProfile, LocalError> {
        let form = NewProfile {
            id: None,
            name: format!("{} (lokal)", model.name),
            api,
            base_url: match api {
                ApiKind::OpenAi => format!("{address}/v1"),
                ApiKind::Anthropic => address.to_string(),
            },
            model: variant.to_string(),
            subscription: false,
        };
        let wanted = form.validate()?;
        let known = store
            .load()?
            .profiles
            .into_iter()
            .find(|p| p.same_model(&wanted));
        Ok(match known {
            Some(profile) => profile,
            None => store.save_profile(&form, None)?,
        })
    }

    /// Vor jeder Nutzung eines Profils: Gehört es zur eigenen Laufzeit, muss
    /// sie laufen. Für alle anderen Adressen geschieht nichts.
    pub fn wake(&self, base_url: &str, stop: &Arc<AtomicBool>) -> Result<(), LocalError> {
        if !self.is_own(base_url) {
            return Ok(());
        }
        self.engine.wake(&Self::net(stop))
    }

    fn is_own(&self, base_url: &str) -> bool {
        base_url.trim_end_matches("/v1") == self.engine.address()
    }

    /// Entfernt ein eingerichtetes Modell samt seinen Profilen. Was schon
    /// vorher in einem fremden Ollama lag, bleibt.
    pub fn remove<S: SecretStore>(
        &self,
        id: &str,
        store: &ModelStore<'_, S>,
    ) -> Result<(), LocalError> {
        let net = Self::net(&Arc::default());
        let mut left = self.installed();
        let entry = left
            .iter()
            .position(|i| i.id == id)
            .map(|index| left.remove(index))
            .ok_or(LocalError::UnknownModel)?;
        let own = entry.address == self.engine.address();
        let last = own && !left.iter().any(|i| i.address == entry.address);
        if !last {
            if own {
                self.engine.wake(&net)?;
            }
            servers::delete(&net, &entry.address, &entry.variant)?;
            if entry.loaded {
                servers::delete(&net, &entry.address, &entry.tag)?;
            }
        }
        for profile in store.load()?.profiles {
            if profile.model == entry.variant
                && profile.base_url.trim_end_matches("/v1") == entry.address
            {
                store.remove(&profile.id)?;
            }
        }
        self.write(&left)?;
        if last {
            self.clear_own()?;
        }
        Ok(())
    }

    /// Räumt angefangene Downloads weg, solange kein Modell eingerichtet ist.
    /// Bei einer beschädigten oder unlesbaren Zustandsdatei wird nichts gelöscht.
    pub fn discard(&self) -> Result<(), LocalError> {
        let list = self.read_installed_strict()?;
        if !list.iter().any(|i| i.address == self.engine.address()) {
            self.clear_own()?;
        }
        Ok(())
    }

    /// Hält die eigene Laufzeit an und löscht ihre Dateien.
    fn clear_own(&self) -> Result<(), LocalError> {
        self.engine.stop();
        let Ok(entries) = std::fs::read_dir(&self.config.root) else {
            return Ok(());
        };
        for path in entries.flatten().map(|e| e.path()) {
            if path == self.list()
                || path
                    .file_name()
                    .is_some_and(|name| name == crate::damaged::FOLDER)
            {
                continue;
            }
            if path.is_dir() {
                std::fs::remove_dir_all(&path)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    fn list(&self) -> PathBuf {
        self.config.root.join("eingerichtet.json")
    }

    fn installed(&self) -> Vec<Installed> {
        crate::damaged::read(&self.list()).unwrap_or_default()
    }

    fn read_installed_strict(&self) -> Result<Vec<Installed>, LocalError> {
        let path = self.list();
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        match serde_json::from_slice::<Vec<Installed>>(&bytes) {
            Ok(list) => Ok(list),
            Err(_) => {
                // Beschädigte Datei erst sichern, aber niemals als leere Liste werten.
                crate::damaged::read::<Vec<Installed>>(&path)?;
                Err(LocalError::Io(
                    "Die Liste der eingerichteten Modelle ist beschädigt.".into(),
                ))
            }
        }
    }

    fn remember(&self, mut entry: Installed) -> Result<(), LocalError> {
        let mut list = self.installed();
        if let Some(index) = list.iter().position(|i| i.id == entry.id) {
            let old = list.remove(index);
            entry.loaded |= old.loaded && old.address == entry.address;
        }
        list.push(entry);
        self.write(&list)
    }

    fn write(&self, list: &[Installed]) -> Result<(), LocalError> {
        let text = serde_json::to_string_pretty(list).map_err(|e| LocalError::Io(e.to_string()))?;
        crate::storage::write_atomic(&self.list(), text.as_bytes())?;
        Ok(())
    }
}

/// Wo ein vorhandenes Ollama seine Modelle ablegt.
fn ollama_models() -> PathBuf {
    if let Some(dir) = std::env::var_os("OLLAMA_MODELS") {
        return dir.into();
    }
    let service = Path::new("/usr/share/ollama/.ollama/models");
    if service.exists() {
        return service.into();
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    PathBuf::from(home.unwrap_or_default()).join(".ollama/models")
}
