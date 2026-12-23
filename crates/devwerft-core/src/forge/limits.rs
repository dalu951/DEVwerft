//! Ratenlimits der Dienste erkennen und die genannte Wartezeit lesen.
//!
//! | Dienst | Status | Wartezeit |
//! |---|---|---|
//! | GitHub | 403 oder 429 | `Retry-After`, sonst `X-RateLimit-Reset` bei `Remaining: 0`, sonst eine Minute |
//! | GitLab | 429 | `Retry-After`, `RateLimit-Reset` |
//! | Azure DevOps | 429, Bremse schon bei 200 | `Retry-After`, `X-RateLimit-Reset` |
//! | Gitea, Bitbucket | 429 | falls genannt |

use chrono::{DateTime, Local, TimeZone};

use super::http::HttpResponse;

/// GitHub verlangt mindestens eine Minute Pause, wenn es keine Zeit nennt.
const SECONDARY_WAIT: i64 = 60;
/// Größere Zahlen in `…-Reset` sind Zeitpunkte, kleinere eine Dauer in Sekunden.
const EPOCH_FROM: i64 = 1_000_000_000;

/// Der Dienst nimmt gerade keine Anfragen an.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limited {
    /// Ab wann es weitergeht (Unix-Sekunden, Uhr dieses Rechners), falls bekannt.
    pub until: Option<i64>,
}

/// Ist diese Antwort ein Ratenlimit? Ein 403 ohne Hinweis darauf bleibt eine
/// fehlende Berechtigung.
pub(crate) fn limited(response: &HttpResponse, now: i64) -> Option<Limited> {
    let retry = retry_after(response, now);
    let used_up = number(response, &["x-ratelimit-remaining", "ratelimit-remaining"]) == Some(0);
    let reset = reset_at(response, now);
    match response.status {
        429 => Some(Limited {
            until: retry.or(reset),
        }),
        403 if retry.is_some() => Some(Limited { until: retry }),
        403 if used_up => Some(Limited { until: reset }),
        403 if response.body.to_ascii_lowercase().contains("rate limit") => Some(Limited {
            until: Some(now + SECONDARY_WAIT),
        }),
        _ => None,
    }
}

/// `Retry-After` als Zeitpunkt: Sekunden oder ein HTTP-Datum.
pub(crate) fn retry_after(response: &HttpResponse, now: i64) -> Option<i64> {
    let value = response.header("retry-after")?.trim();
    match value.parse::<f64>() {
        Ok(seconds) if seconds.is_finite() && seconds >= 0.0 => {
            Some(now.saturating_add(seconds.ceil() as i64))
        }
        Ok(_) => None,
        Err(_) => Some(local_time(http_date(value)?, response, now)),
    }
}

fn reset_at(response: &HttpResponse, now: i64) -> Option<i64> {
    let value = number(response, &["x-ratelimit-reset", "ratelimit-reset"])?;
    if value >= EPOCH_FROM {
        Some(local_time(value, response, now))
    } else {
        Some(now.saturating_add(value.max(0)))
    }
}

/// Zeitpunkte gelten nach der Uhr des Dienstes. Geht die Uhr hier falsch, gleicht
/// der `Date`-Header das aus.
fn local_time(at: i64, response: &HttpResponse, now: i64) -> i64 {
    let server_now = response.header("date").and_then(http_date).unwrap_or(now);
    now.saturating_add(at.saturating_sub(server_now).max(0))
}

fn http_date(value: &str) -> Option<i64> {
    DateTime::parse_from_rfc2822(value.trim())
        .ok()
        .map(|d| d.timestamp())
}

fn number(response: &HttpResponse, names: &[&str]) -> Option<i64> {
    names
        .iter()
        .find_map(|name| response.header(name)?.trim().parse().ok())
}

/// Meldung für Nutzer, mit Uhrzeit, wenn der Dienst eine nennt.
pub(crate) fn message(until: Option<i64>) -> String {
    // Auf die volle Minute aufrunden, sonst wäre die genannte Zeit zu früh.
    let at = until.and_then(|t| {
        Local
            .timestamp_opt(t.saturating_add(59) / 60 * 60, 0)
            .single()
    });
    match at {
        Some(at) => {
            let time = if at.date_naive() == Local::now().date_naive() {
                at.format("%H:%M")
            } else {
                at.format("%d.%m., %H:%M")
            };
            format!("Der Dienst begrenzt gerade die Anfragen. Ab {time} Uhr geht es weiter.")
        }
        None => "Der Dienst begrenzt gerade die Anfragen und nennt keine Uhrzeit. \
                 Bitte in ein paar Minuten erneut versuchen."
            .to_string(),
    }
}
