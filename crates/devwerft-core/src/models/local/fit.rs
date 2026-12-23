//! Passt ein Modell auf diesen Rechner? Lieber einmal zu oft abraten: Ein
//! Modell, das nicht ganz in den Grafikspeicher passt, braucht für jeden
//! Schritt eines Agenten viele Minuten.

use serde::Serialize;

use super::catalog::LocalModel;
use super::hardware::Hardware;

/// Weniger Kontext reicht Agenten nicht (ADR-0057). Etwas mehr als 64.000,
/// weil die Probe genau so viel verlangt.
pub const CONTEXT: u32 = 65_536;
/// Wenn der Speicher reicht: Agenten müssen dann seltener zusammenfassen.
const LARGE_CONTEXT: u32 = 131_072;
/// Rechenpuffer und das, was Bildschirm und andere Programme belegen.
const RESERVE: u64 = 1_500_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fit {
    /// Passt ganz in den Grafikspeicher.
    Good,
    /// Läuft teilweise oder ganz auf dem Prozessor.
    Slow,
    TooBig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rating {
    pub fit: Fit,
    /// Kontext, mit dem das Modell eingerichtet wird.
    pub context: u32,
    /// Speicherbedarf in Byte bei [`CONTEXT`].
    pub needs: u64,
}

pub fn rate(model: &LocalModel, hardware: &Hardware) -> Rating {
    let needs = |context: u32| {
        model.size + model.context_memory * u64::from(context) / u64::from(CONTEXT) + RESERVE
    };
    let (fit, context) = if needs(LARGE_CONTEXT) <= hardware.fast_memory() {
        (Fit::Good, LARGE_CONTEXT)
    } else if needs(CONTEXT) <= hardware.fast_memory() {
        (Fit::Good, CONTEXT)
    } else if needs(CONTEXT) <= hardware.any_memory() {
        (Fit::Slow, CONTEXT)
    } else {
        (Fit::TooBig, CONTEXT)
    };
    Rating {
        fit,
        context,
        needs: needs(CONTEXT),
    }
}

#[cfg(test)]
mod tests {
    use super::super::catalog::catalog;
    use super::super::hardware::Gpu;
    use super::*;

    fn card(mib: u64) -> Hardware {
        Hardware {
            ram: 32 << 30,
            gpus: vec![Gpu {
                name: "Karte".into(),
                memory: mib << 20,
            }],
            shared_memory: false,
        }
    }

    fn mac(gib: u64) -> Hardware {
        Hardware {
            ram: gib << 30,
            gpus: vec![],
            shared_memory: true,
        }
    }

    /// Das erste Modell, das gut läuft.
    fn first(hardware: &Hardware) -> Option<String> {
        catalog()
            .into_iter()
            .find(|m| rate(m, hardware).fit == Fit::Good)
            .map(|m| m.id)
    }

    #[test]
    fn vorschlag_je_rechner() {
        for (hardware, expected) in [
            (card(8_188), None),
            (card(12_282), Some("gemma4-12b")),
            (card(16_376), Some("gpt-oss-20b")),
            (card(24_564), Some("qwen3.8-27b")),
            (card(49_140), Some("qwen4-35b")),
            (mac(16), None),
            (mac(24), Some("gpt-oss-20b")),
            (mac(32), Some("gpt-oss-20b")),
            (mac(64), Some("qwen4-35b")),
        ] {
            assert_eq!(first(&hardware).as_deref(), expected, "{hardware:?}");
        }
    }

    #[test]
    fn ohne_grafikkarte_langsam_oder_gar_nicht() {
        let plain = |gib: u64| Hardware {
            ram: gib << 30,
            ..Hardware::default()
        };
        let gemma = &catalog()[3];
        assert_eq!(rate(gemma, &plain(32)).fit, Fit::Slow);
        assert_eq!(rate(gemma, &plain(8)).fit, Fit::TooBig);
        // Ein unbekannter Speicher zählt nicht als ausreichend.
        assert_eq!(rate(gemma, &plain(0)).fit, Fit::TooBig);
    }

    #[test]
    fn mehr_kontext_wenn_platz_ist() {
        let muse = catalog().pop().unwrap();
        assert_eq!(rate(&muse, &card(24_564)).context, 131_072);
        assert_eq!(rate(&catalog()[1], &card(24_564)).context, 65_536);
        assert_eq!(rate(&catalog()[1], &card(32_607)).context, 131_072);
    }
}
