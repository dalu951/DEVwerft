//! Wie lange eine einzelne Prüfung (Tests, Lint, Build) laufen darf, bevor
//! DEVwerft sie beendet (ADR-0050). Gilt für alle Projekte.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::storage::write_atomic;

/// Große Projekte brauchen beim ersten Bauen lange.
const DEFAULT_MINUTES: u32 = 30;
const MINUTES: std::ops::RangeInclusive<u32> = 1..=240;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLimit {
    pub minutes: u32,
}

impl Default for CheckLimit {
    fn default() -> Self {
        Self {
            minutes: DEFAULT_MINUTES,
        }
    }
}

impl CheckLimit {
    pub fn duration(self) -> Duration {
        Duration::from_secs(u64::from(self.minutes) * 60)
    }
}

pub struct CheckLimitStore {
    file: PathBuf,
}

impl CheckLimitStore {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    /// Ohne Datei, oder wenn sie unlesbar ist, gilt der übliche Wert. Ganz ohne
    /// Zeitlimit läuft nie eine Prüfung.
    pub fn load(&self) -> CheckLimit {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str::<CheckLimit>(&text).ok())
            .filter(|limit| MINUTES.contains(&limit.minutes))
            .unwrap_or_default()
    }

    pub fn save(&self, limit: CheckLimit) -> io::Result<()> {
        if !MINUTES.contains(&limit.minutes) {
            return Err(io::Error::other(format!(
                "Das Zeitlimit muss zwischen {} und {} Minuten liegen.",
                MINUTES.start(),
                MINUTES.end()
            )));
        }
        let json = serde_json::to_vec_pretty(&limit).map_err(io::Error::other)?;
        write_atomic(&self.file, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merkt_sich_nur_sinnvolle_werte() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pruefungen.json");
        let store = CheckLimitStore::new(&file);
        assert_eq!(store.load().minutes, 30);
        store.save(CheckLimit { minutes: 90 }).unwrap();
        assert_eq!(store.load().duration(), Duration::from_secs(5400));
        for minutes in [0, 241] {
            let err = store.save(CheckLimit { minutes }).unwrap_err();
            assert!(err.to_string().contains("zwischen 1 und 240"));
        }
        for broken in ["kaputt", r#"{"minutes":0}"#, r#"{"minutes":99999}"#] {
            std::fs::write(&file, broken).unwrap();
            assert_eq!(store.load(), CheckLimit::default());
        }
    }
}
