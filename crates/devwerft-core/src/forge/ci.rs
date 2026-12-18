//! CI-Status eines Commits, über alle Dienste gleich zusammengefasst.
//! Jeder Dienst meldet Prüfungen mit eigenen Wörtern; hier werden sie auf
//! „läuft“, „grün“ und „rot“ abgebildet.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    /// Alle Prüfungen grün.
    Success,
    /// Mindestens eine Prüfung läuft noch oder wartet.
    Pending,
    /// Mindestens eine Prüfung ist fehlgeschlagen.
    Failure,
    /// Für diesen Commit gibt es keine Prüfungen.
    None,
}

impl CiState {
    /// Bildet die Statuswörter der Dienste ab. Unbekanntes gilt als „läuft“,
    /// Wörter ohne Aussage (`notSet`, `stale`) zählen nicht.
    pub fn from_word(word: &str) -> Option<Self> {
        let word = word.trim().to_ascii_lowercase().replace(['-', ' '], "_");
        Some(match word.as_str() {
            "success" | "successful" | "succeeded" | "neutral" | "skipped" | "passed" => {
                CiState::Success
            }
            "failure" | "failed" | "error" | "cancelled" | "canceled" | "timed_out"
            | "action_required" | "stopped" | "startup_failure" => CiState::Failure,
            "notset" | "not_set" | "notapplicable" | "not_applicable" | "stale" | "" => {
                return None;
            }
            _ => CiState::Pending,
        })
    }
}

/// Zusammengefasster Status aller Prüfungen eines Commits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CiStatus {
    pub state: CiState,
    pub total: usize,
    pub failed: usize,
    pub pending: usize,
    /// Adresse der ersten fehlgeschlagenen Prüfung, sonst der ersten überhaupt.
    pub url: Option<String>,
}

impl CiStatus {
    /// Fasst einzelne Prüfungen (Statuswort, Adresse) zusammen.
    pub fn summarize<'a>(checks: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Self {
        let mut total = 0;
        let mut failed = 0;
        let mut pending = 0;
        let mut first_url = None;
        let mut failed_url = None;
        for (word, url) in checks {
            let Some(state) = CiState::from_word(word) else {
                continue;
            };
            total += 1;
            let url = url.filter(|u| !u.is_empty()).map(str::to_string);
            if first_url.is_none() {
                first_url.clone_from(&url);
            }
            match state {
                CiState::Failure => {
                    failed += 1;
                    if failed_url.is_none() {
                        failed_url = url;
                    }
                }
                CiState::Pending => pending += 1,
                CiState::Success | CiState::None => {}
            }
        }
        let state = if failed > 0 {
            CiState::Failure
        } else if pending > 0 {
            CiState::Pending
        } else if total > 0 {
            CiState::Success
        } else {
            CiState::None
        };
        CiStatus {
            state,
            total,
            failed,
            pending,
            url: failed_url.or(first_url),
        }
    }
}

/// Commit-Kennung prüfen, bevor sie in eine URL wandert.
pub(crate) fn checked_sha(sha: &str) -> Result<&str, super::ForgeError> {
    if (7..=64).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(sha)
    } else {
        Err(super::ForgeError::InvalidConfig(format!(
            "Ungültige Commit-Kennung: {sha}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rot_schlaegt_laufend_und_gruen() {
        let s = CiStatus::summarize([
            ("success", Some("https://a")),
            ("in_progress", None),
            ("failure", Some("https://b")),
        ]);
        assert_eq!(s.state, CiState::Failure);
        assert_eq!((s.total, s.failed, s.pending), (3, 1, 1));
        assert_eq!(s.url.as_deref(), Some("https://b"));
    }

    #[test]
    fn ohne_pruefungen_kein_status() {
        let s = CiStatus::summarize([("notSet", None)]);
        assert_eq!(s.state, CiState::None);
        assert_eq!(s.total, 0);
    }

    #[test]
    fn woerter_aller_dienste() {
        for w in ["SUCCESSFUL", "succeeded", "skipped", "neutral"] {
            assert_eq!(CiState::from_word(w), Some(CiState::Success), "{w}");
        }
        for w in ["FAILED", "canceled", "timed_out", "STOPPED", "error"] {
            assert_eq!(CiState::from_word(w), Some(CiState::Failure), "{w}");
        }
        for w in [
            "INPROGRESS",
            "running",
            "queued",
            "created",
            "manual",
            "pending",
        ] {
            assert_eq!(CiState::from_word(w), Some(CiState::Pending), "{w}");
        }
    }

    #[test]
    fn sha_wird_geprueft() {
        assert!(checked_sha("abc1234").is_ok());
        assert!(checked_sha("abc/../x").is_err());
        assert!(checked_sha("ab").is_err());
    }
}
