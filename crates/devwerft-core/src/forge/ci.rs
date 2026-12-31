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

/// Eine einzelne Prüfung eines Commits, z. B. ein Job von GitHub Actions oder
/// GitLab CI. Grundlage für den CI-Wächter (ADR-0025).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CiCheck {
    pub name: String,
    pub state: CiState,
    pub url: Option<String>,
    /// Kennung des Protokolls beim Dienst (Format kennt nur der Adapter), wenn
    /// sich das Protokoll über die API laden lässt.
    pub log: Option<String>,
    /// Übersprungen: Die Prüfung ist nicht rot, hat aber auch nichts geprüft.
    pub skipped: bool,
}

impl CiCheck {
    /// Baut eine Prüfung aus dem Statuswort des Dienstes. Wörter ohne Aussage
    /// (`notSet`, `stale`) ergeben keine Prüfung.
    pub(crate) fn new(
        name: &str,
        word: &str,
        url: Option<&str>,
        log: Option<String>,
    ) -> Option<Self> {
        let state = CiState::from_word(word)?;
        Some(CiCheck {
            name: if name.trim().is_empty() {
                "Prüfung".to_string()
            } else {
                name.trim().to_string()
            },
            state,
            url: url.filter(|u| !u.is_empty()).map(str::to_string),
            log,
            skipped: matches!(
                word.trim().to_ascii_lowercase().as_str(),
                "skipped" | "neutral"
            ),
        })
    }
}

impl CiStatus {
    /// Fasst einzelne Prüfungen zusammen.
    pub fn from_checks(checks: &[CiCheck]) -> Self {
        let words = checks.iter().map(|c| {
            let word = match c.state {
                CiState::Success => "success",
                CiState::Failure => "failure",
                CiState::Pending | CiState::None => "pending",
            };
            (word, c.url.as_deref())
        });
        Self::summarize(words)
    }
}

/// Die Zahl direkt nach `marker` in einer Adresse, z. B. die Build-ID aus
/// `…/_build/results?buildId=42&view=logs`.
pub(crate) fn number_after(url: &str, marker: &str) -> Option<u64> {
    let start = url.find(marker)? + marker.len();
    let digits: String = url[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Kennung eines Protokolls im Format `art:zahl`, z. B. `job:42`.
pub(crate) fn log_id(log: &str, kind: &str) -> Result<u64, super::ForgeError> {
    log.strip_prefix(kind)
        .and_then(|rest| rest.strip_prefix(':'))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| super::ForgeError::InvalidConfig(format!("Unbekanntes CI-Protokoll: {log}")))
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
    fn zahlen_aus_adressen() {
        let url = "https://dev.azure.com/o/p/_build/results?buildId=42&view=logs";
        assert_eq!(number_after(url, "buildId="), Some(42));
        assert_eq!(number_after(url, "jobs/"), None);
        assert_eq!(log_id("job:7", "job").unwrap(), 7);
        assert!(log_id("build:7", "job").is_err());
        assert!(log_id("job:x", "job").is_err());
    }

    #[test]
    fn pruefungen_zusammenfassen() {
        let checks: Vec<CiCheck> = [
            CiCheck::new("a", "success", Some("https://a"), None),
            CiCheck::new("b", "failed", Some("https://b"), Some("job:1".into())),
            CiCheck::new("c", "stale", None, None),
            CiCheck::new(" ", "queued", None, None),
        ]
        .into_iter()
        .flatten()
        .collect();
        assert_eq!(checks.len(), 3);
        assert_eq!(checks[2].name, "Prüfung");
        let s = CiStatus::from_checks(&checks);
        assert_eq!(s.state, CiState::Failure);
        assert_eq!((s.total, s.failed, s.pending), (3, 1, 1));
        assert_eq!(s.url.as_deref(), Some("https://b"));
    }

    #[test]
    fn sha_wird_geprueft() {
        assert!(checked_sha("abc1234").is_ok());
        assert!(checked_sha("abc/../x").is_err());
        assert!(checked_sha("ab").is_err());
    }
}
