//! Wann läuft die Domain ab? Das weiß die Vergabestelle, gefragt wird über RDAP.
//! Welche Stelle zuständig ist, steht im Verzeichnis der IANA.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::forge::{HttpClient, HttpRequest, HttpResponse, Method};

const DIRECTORY: &str = "https://data.iana.org/rdap/dns.json";
/// So viele Namen werden höchstens probiert (`a.b.example.co.uk` hat fünf Teile).
const MAX_TRIES: usize = 4;

/// Eine eingetragene Domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    pub name: String,
    /// `None`, wenn die Vergabestelle kein Datum nennt, wie bei `.de`.
    pub until: Option<i64>,
}

fn get<H: HttpClient>(http: &H, url: String) -> Option<HttpResponse> {
    http.send(HttpRequest {
        method: Method::Get,
        url,
        headers: vec![(
            "Accept".into(),
            "application/rdap+json, application/json".into(),
        )],
        body: None,
    })
    .ok()
}

/// Der zuständige Server aus dem Verzeichnis, nur über https.
fn server(directory: &Value, ending: &str) -> Option<String> {
    let service = directory["services"].as_array()?.iter().find(|service| {
        service[0]
            .as_array()
            .is_some_and(|names| names.iter().any(|n| n.as_str() == Some(ending)))
    })?;
    service[1]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find(|url| url.starts_with("https://"))
        .map(|url| url.trim_end_matches('/').to_string())
}

fn expiration(answer: &Value) -> Option<i64> {
    let event = answer["events"]
        .as_array()?
        .iter()
        .find(|e| e["eventAction"] == "expiration")?;
    chrono::DateTime::parse_from_rfc3339(event["eventDate"].as_str()?)
        .ok()
        .map(|at| at.timestamp())
}

/// Fragt nach. `None`, wenn keine brauchbare Antwort kam.
pub fn registration<H: HttpClient>(http: &H, host: &str) -> Option<Registration> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let (rest, ending) = host.rsplit_once('.')?;
    let directory = get(http, DIRECTORY.into()).filter(|r| r.status == 200)?;
    let directory: Value = serde_json::from_str(&directory.body).ok()?;
    directory["services"].as_array()?;
    let Some(server) = server(&directory, ending) else {
        let name = rest.rsplit('.').next().unwrap_or(rest);
        return Some(Registration {
            name: format!("{name}.{ending}"),
            until: None,
        });
    };
    // Vom vollen Namen zur eingetragenen Domain: Unterseiten kennt die Stelle nicht.
    let mut names = vec![host.as_str()];
    while let Some((_, shorter)) = names[names.len() - 1].split_once('.')
        && shorter.contains('.')
    {
        names.push(shorter);
    }
    let skip = names.len().saturating_sub(MAX_TRIES);
    for name in &names[skip..] {
        let answer = get(http, format!("{server}/domain/{name}"))?;
        match answer.status {
            200 => {
                let answer: Value = serde_json::from_str(&answer.body).ok()?;
                return Some(Registration {
                    name: name.to_string(),
                    until: expiration(&answer),
                });
            }
            // Manche Stellen nennen einen Namen mit Unterseite ungültig.
            400 | 404 | 422 => {}
            _ => return None,
        }
    }
    None
}
