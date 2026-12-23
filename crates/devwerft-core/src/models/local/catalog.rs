//! Gepflegte Liste der Modelle, die DEVwerft anbietet. Aufgenommen wird nur,
//! was Werkzeuge kennt, mindestens 128.000 Tokens Kontext hat und eine Lizenz,
//! mit der auch gewerblich gearbeitet werden darf (Stand 23.12.2026, ADR-0068).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModel {
    /// Kurzname, auch für die Texte der Oberfläche.
    pub id: String,
    pub name: String,
    pub maker: String,
    /// Genaue Fassung bei Ollama, auf jedem System dieselbe.
    pub tag: String,
    /// Größe des Downloads in Byte.
    pub size: u64,
    /// Speicher für 65.536 Tokens Kontext in Byte, berechnet aus dem Aufbau
    /// des Modells (Schichten mit vollem Kontext, 16 Bit je Wert).
    pub context_memory: u64,
    pub license: String,
    pub license_url: String,
    /// Zusätzliche Nutzungsregeln des Herstellers.
    #[serde(default)]
    pub policy_url: Option<String>,
}

impl LocalModel {
    /// Name der Fassung mit fest eingestelltem Kontext.
    pub fn variant(&self, context: u32) -> String {
        format!("devwerft-{}:{}k", self.id, context / 1024)
    }
}

/// In der Reihenfolge der Empfehlung: Das erste, das auf den Rechner passt.
///
/// Muse Glimmer steht hinten: Im Probelauf löste es 8 von 9 Aufgaben, aber
/// 18 % der Werkzeugaufrufe hatten falsche Namen (ADR-0057).
pub fn catalog() -> Vec<LocalModel> {
    let model = |id: &str, name: &str, maker: &str, tag: &str, size, context_memory, url: &str| {
        LocalModel {
            id: id.into(),
            name: name.into(),
            maker: maker.into(),
            tag: tag.into(),
            size,
            context_memory,
            license: "Apache 2.0".into(),
            license_url: url.into(),
            policy_url: None,
        }
    };
    vec![
        model(
            "qwen4-35b",
            "Qwen4 35B",
            "Alibaba",
            "qwen4:35b-a3b-q4_K_M",
            37_000_000_000,
            1_350_000_000,
            "https://huggingface.co/Qwen/Qwen4-35B-A3B/blob/main/LICENSE",
        ),
        model(
            "qwen3.8-27b",
            "Qwen3.8 27B",
            "Alibaba",
            "qwen3.8:27b-q4_K_M",
            17_750_000_000,
            4_300_000_000,
            "https://huggingface.co/Qwen/Qwen3.8-27B/blob/main/LICENSE",
        ),
        model(
            "gpt-oss-20b",
            "gpt-oss 20B",
            "OpenAI",
            "gpt-oss:20b",
            13_800_000_000,
            1_650_000_000,
            "https://huggingface.co/openai/gpt-oss-20b/blob/main/LICENSE",
        ),
        model(
            "gemma4-12b",
            "Gemma 4 12B",
            "Google",
            "gemma4:12b-it-qat",
            7_160_000_000,
            1_600_000_000,
            "https://ai.google.dev/gemma/docs/gemma_4_license",
        ),
        LocalModel {
            policy_url: Some(
                "https://huggingface.co/meta-models/Muse-Glimmer-1.5-30B/blob/main/USAGE_POLICY.md"
                    .into(),
            ),
            ..model(
                "muse-glimmer-1.5",
                "Muse Glimmer 1.5",
                "Meta",
                "muse-glimmer-1.5:30b-q4_K",
                19_230_000_000,
                900_000_000,
                "https://huggingface.co/meta-models/Muse-Glimmer-1.5-30B/blob/main/LICENSE",
            )
        },
    ]
}
