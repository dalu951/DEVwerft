//! Wie alt eine neue Version sein muss, bevor DEVwerft sie übernimmt. Gilt für
//! alle Projekte.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::storage::write_atomic;

const DEFAULT_DAYS: u32 = 3;
const MAX_DAYS: u32 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cooldown {
    /// 0 schaltet die Wartefrist ab. Erfundene und als Schadsoftware gemeldete
    /// Pakete hält DEVwerft trotzdem an.
    pub days: u32,
}

impl Default for Cooldown {
    fn default() -> Self {
        Self { days: DEFAULT_DAYS }
    }
}

pub struct CooldownStore {
    file: PathBuf,
}

impl CooldownStore {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    /// Ohne Datei, oder wenn sie unlesbar ist, gilt die Vorgabe.
    pub fn load(&self) -> Cooldown {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str::<Cooldown>(&text).ok())
            .filter(|c| c.days <= MAX_DAYS)
            .unwrap_or_default()
    }

    pub fn save(&self, cooldown: Cooldown) -> io::Result<()> {
        if cooldown.days > MAX_DAYS {
            return Err(io::Error::other(format!(
                "Die Wartefrist darf höchstens {MAX_DAYS} Tage dauern."
            )));
        }
        let json = serde_json::to_vec_pretty(&cooldown).map_err(io::Error::other)?;
        write_atomic(&self.file, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merkt_sich_nur_sinnvolle_werte() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wartefrist.json");
        let store = CooldownStore::new(&file);
        assert_eq!(store.load().days, 3);
        store.save(Cooldown { days: 0 }).unwrap();
        assert_eq!(store.load().days, 0);
        assert!(store.save(Cooldown { days: 91 }).is_err());
        for broken in ["kaputt", r#"{"days":-1}"#, r#"{"days":9999}"#] {
            std::fs::write(&file, broken).unwrap();
            assert_eq!(store.load(), Cooldown::default());
        }
    }
}
