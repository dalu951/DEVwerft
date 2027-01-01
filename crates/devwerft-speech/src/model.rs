//! Die Sprachmodelle: Liste, Download, Auswahl.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use devwerft_core::models::local::{Net, free_space};
use devwerft_core::storage;
use serde::{Deserialize, Serialize};

use crate::error::SpeechError;
use crate::recognizer::ModelFiles;

/// Fester Stand des Verzeichnisses, damit Name und Inhalt zusammenpassen.
const SOURCE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1";
const VOICE_SOURCE: &str =
    "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b";
/// So viel bleibt auf der Festplatte mindestens frei.
const RESERVE: u64 = 1_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpeechModel {
    pub id: String,
    #[serde(skip)]
    pub url: String,
    #[serde(skip)]
    pub sha256: String,
    /// Größe in Byte.
    pub size: u64,
}

/// Beide Modelle sind Whisper von OpenAI (MIT), umgerechnet vom Projekt
/// whisper.cpp (MIT). Das kleine steht vorn und wird empfohlen: Es ist auf jedem
/// Rechner schnell genug.
pub fn catalog() -> Vec<SpeechModel> {
    [
        (
            "small",
            "ggml-small-q8_0.bin",
            "49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f",
            264_464_607,
        ),
        (
            "large",
            "ggml-large-v3-turbo-q5_0.bin",
            "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
            574_041_195,
        ),
    ]
    .map(|(id, file, sha256, size)| SpeechModel {
        id: id.into(),
        url: format!("{SOURCE}/{file}"),
        sha256: sha256.into(),
        size,
    })
    .into()
}

/// Silero VAD (MIT) findet, wo gesprochen wird. Es ist winzig, gehört zu jedem
/// Modell und kommt beim ersten Laden mit.
pub fn voice() -> SpeechModel {
    SpeechModel {
        id: "voice".into(),
        url: format!("{VOICE_SOURCE}/ggml-silero-v6.2.0.bin"),
        sha256: "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987".into(),
        size: 885_098,
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Choice {
    model: Option<String>,
}

/// Die Modelle im Ordner der App.
pub struct Models {
    root: PathBuf,
    catalog: Vec<SpeechModel>,
    voice: SpeechModel,
}

impl Models {
    pub fn new(root: PathBuf, catalog: Vec<SpeechModel>, voice: SpeechModel) -> Self {
        Self {
            root,
            catalog,
            voice,
        }
    }

    pub fn catalog(&self) -> &[SpeechModel] {
        &self.catalog
    }

    fn find(&self, id: &str) -> Result<&SpeechModel, SpeechError> {
        self.catalog
            .iter()
            .find(|m| m.id == id)
            .ok_or(SpeechError::UnknownModel)
    }

    fn file(&self, model: &SpeechModel) -> PathBuf {
        self.root.join(format!("{}.bin", model.id))
    }

    fn part(&self, model: &SpeechModel) -> PathBuf {
        self.root.join(format!("{}.part", model.id))
    }

    /// Ob das Modell ganz da ist. Unter seinem Namen liegt es erst nach der
    /// Prüfung; passt die Größe nicht mehr, gilt es als fehlend.
    pub fn installed(&self, id: &str) -> bool {
        self.find(id).is_ok_and(|model| self.has(model)) && self.has(&self.voice)
    }

    fn has(&self, model: &SpeechModel) -> bool {
        self.file(model)
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() == model.size)
    }

    /// Das Modell, mit dem erkannt wird: das gewählte, sonst irgendein geladenes.
    pub fn chosen(&self) -> Option<String> {
        fs::read_to_string(self.settings())
            .ok()
            .and_then(|text| serde_json::from_str::<Choice>(&text).ok())
            .and_then(|choice| choice.model)
            .filter(|id| self.installed(id))
            .or_else(|| {
                let first = self.catalog.iter().find(|m| self.installed(&m.id));
                first.map(|m| m.id.clone())
            })
    }

    pub fn choose(&self, id: &str) -> Result<(), SpeechError> {
        if !self.installed(id) {
            return Err(SpeechError::NoModel);
        }
        let choice = Choice {
            model: Some(id.into()),
        };
        let text = serde_json::to_string(&choice).map_err(|e| SpeechError::Io(e.to_string()))?;
        fs::create_dir_all(&self.root)?;
        storage::write_atomic(&self.settings(), text.as_bytes())?;
        Ok(())
    }

    fn settings(&self) -> PathBuf {
        self.root.join("speech.json")
    }

    pub(crate) fn files(&self) -> Result<ModelFiles, SpeechError> {
        let id = self.chosen().ok_or(SpeechError::NoModel)?;
        Ok(ModelFiles {
            speech: self.file(self.find(&id)?),
            voice: self.file(&self.voice),
        })
    }

    /// Lädt ein Modell, prüft es und wählt es aus. Ein angehaltener Download geht
    /// beim nächsten Mal weiter.
    pub fn install(
        &self,
        id: &str,
        stop: &Arc<AtomicBool>,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<(), SpeechError> {
        let model = self.find(id)?;
        fs::create_dir_all(&self.root)?;
        let missing: u64 = [&self.voice, model]
            .into_iter()
            .filter(|m| !self.has(m))
            .map(|m| m.size.saturating_sub(length(&self.part(m))))
            .fold(0u64, u64::saturating_add);
        if missing > 0
            && free_space(&self.root).is_some_and(|free| free < missing.saturating_add(RESERVE))
        {
            return Err(SpeechError::NoSpace);
        }
        // Der Fortschritt zeigt nur das große Modell.
        self.load(&self.voice, stop, &mut |_| {})?;
        self.load(model, stop, on_bytes)?;
        self.choose(id)
    }

    fn load(
        &self,
        model: &SpeechModel,
        stop: &Arc<AtomicBool>,
        on_bytes: &mut dyn FnMut(u64),
    ) -> Result<(), SpeechError> {
        if self.has(model) {
            return Ok(());
        }
        let part = self.part(model);
        let net = Net {
            stop: Arc::clone(stop),
        };
        net.download(&model.url, &part, model.size, &model.sha256, on_bytes)?;
        fs::rename(&part, self.file(model))?;
        Ok(())
    }

    /// Löscht ein Modell oder seinen angefangenen Download.
    pub fn remove(&self, id: &str) -> Result<(), SpeechError> {
        let model = self.find(id)?;
        for path in [self.file(model), self.part(model)] {
            if let Err(err) = fs::remove_file(path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                return Err(err.into());
            }
        }
        Ok(())
    }
}

fn length(path: &Path) -> u64 {
    path.metadata()
        .ok()
        .filter(|meta| meta.is_file())
        .map_or(0, |meta| meta.len())
}
