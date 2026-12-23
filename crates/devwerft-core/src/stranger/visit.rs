//! Nachsehen wie ein Fremder. Gelesen wird nur mit GET. Auf dem eigenen Rechner
//! kommt ein Testkonto dazu, im Netz nie.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use serde_json::{Value, json};

use super::survey::{Backend, Server};
use super::{Audience, Doubt, Exposure, Place, Report, Survey};
use crate::url::{is_loopback_host, url_host_strict};

const LIMIT: usize = 20;
const MAX_FIELDS: usize = 12;

pub struct Ask {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// Mit Inhalt wird daraus ein POST.
    pub post: Option<Value>,
}

#[derive(Debug, Clone, Default)]
pub struct Answer {
    pub status: u16,
    pub body: String,
    /// Je Eintrag `name=wert`.
    pub cookies: Vec<String>,
    /// Wohin eine Weiterleitung zeigt.
    pub location: Option<String>,
}

/// Fragt Adressen ab. Folgt keinen Weiterleitungen, sonst ginge ein Zugang an
/// einen fremden Server.
pub trait Visitor {
    fn ask(&self, ask: &Ask) -> Option<Answer>;
}

pub struct WebVisitor {
    near: ureq::Agent,
    far: ureq::Agent,
}

impl Default for WebVisitor {
    fn default() -> Self {
        let config = || {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                        .build(),
                )
        };
        Self {
            // Der eigene Rechner ist nie hinter einem Proxy. Eine Anmeldung rechnet
            // absichtlich lange, und nebenher arbeiten oft Agenten.
            near: config()
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(20)))
                .build()
                .into(),
            far: config()
                .timeout_global(Some(Duration::from_secs(15)))
                .build()
                .into(),
        }
    }
}

impl Visitor for WebVisitor {
    fn ask(&self, ask: &Ask) -> Option<Answer> {
        let agent = if local(&ask.url) {
            &self.near
        } else {
            &self.far
        };
        let result = match &ask.post {
            Some(body) => {
                let mut call = agent.post(&ask.url);
                for (key, value) in &ask.headers {
                    call = call.header(*key, value);
                }
                call.send_json(body)
            }
            None => {
                let mut call = agent.get(&ask.url);
                for (key, value) in &ask.headers {
                    call = call.header(*key, value);
                }
                call.call()
            }
        };
        let mut response = result.ok()?;
        let cookies = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok()?.split(';').next().map(str::to_string))
            .collect();
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        Some(Answer {
            location,
            status: response.status().as_u16(),
            body: response.body_mut().read_to_string().ok()?,
            cookies,
        })
    }
}

fn local(url: &str) -> bool {
    url_host_strict(url).is_some_and(|host| is_loopback_host(&host))
}

/// Das Testkonto. Je Start der App eines, mit zufälligem Passwort, damit in
/// einer Testdatenbank kein Konto mit bekanntem Zugang liegen bleibt.
pub struct Guest {
    pub(super) email: String,
    password: String,
}

impl Default for Guest {
    fn default() -> Self {
        let random = || RandomState::new().build_hasher().finish();
        Self {
            email: format!("fremdenblick-{:08x}@example.com", random() as u32),
            password: format!("Aa1!{:016x}{:016x}", random(), random()),
        }
    }
}

impl Guest {
    /// Der Teil vor dem `@`. Steht nirgends sonst und dient als Markierung.
    pub(super) fn name(&self) -> &str {
        self.email.split('@').next().unwrap_or_default()
    }

    fn form(&self) -> Value {
        let name = self.name();
        json!({
            "email": self.email, "username": name, "name": name,
            "password": self.password, "passwordConfirm": self.password,
        })
    }
}

/// Als wer gefragt wird, wenn das Testkonto angemeldet ist.
pub(super) struct Pass {
    pub(super) headers: Vec<(&'static str, String)>,
    /// Woran eigene Einträge zu erkennen sind.
    own: Vec<Value>,
}

enum Sight {
    /// Einträge kamen zurück.
    Rows(Vec<Value>),
    /// Es gab eine Antwort, aber ohne Einträge.
    Nothing,
    Refused,
    /// Daten, aber keine Einträge, etwa `{"ok": true}`.
    Harmless,
    /// Etwas anderes als Daten, etwa eine Seite. Sagt nichts über die Daten aus.
    Other,
    Silent,
}

impl Survey {
    /// Sieht nach und ergänzt den Bericht. `product` ist die Adresse des
    /// laufenden Produkts. Eine Datenbank im Netz wird nur gefragt, wenn
    /// `remote` das ausdrücklich erlaubt.
    pub fn visit(
        &self,
        visitor: &dyn Visitor,
        guest: &Guest,
        product: Option<&str>,
        remote: bool,
    ) -> Report {
        let mut report = self.report.clone();
        if let Some(backend) = &self.backend
            && (remote || local(&backend.url))
        {
            database(visitor, guest, backend, &self.tables, &mut report);
        }
        if let (Some(server), Some(base)) = (&self.server, product.filter(|url| local(url))) {
            own_server(
                visitor,
                guest,
                server,
                base.trim_end_matches('/'),
                &mut report,
            );
        }
        report
            .exposures
            .sort_by(|a, b| (a.audience, a.place, &a.name).cmp(&(b.audience, b.place, &b.name)));
        report
    }
}

fn database(
    visitor: &dyn Visitor,
    guest: &Guest,
    backend: &Backend,
    tables: &[String],
    report: &mut Report,
) {
    let mut answered = false;
    let mut stranger = vec![("apikey", backend.key.clone())];
    // Neue Schlüssel sind kein Ausweis, nur die alten gehören in diesen Kopf.
    if backend.key.starts_with("eyJ") {
        stranger.push(("Authorization", format!("Bearer {}", backend.key)));
    }
    let look = |table: &str, headers: &[(&'static str, String)]| {
        sight(visitor.ask(&Ask {
            url: format!("{}/rest/v1/{table}?select=*&limit={LIMIT}", backend.url),
            headers: headers.to_vec(),
            post: None,
        }))
    };
    let mut second: Option<Option<Pass>> = None;
    // Ungewöhnliche Namen würden die Adresse verändern.
    let plain = |name: &&String| name.chars().all(|c| c.is_alphanumeric() || c == '_');
    for table in tables.iter().filter(plain) {
        let first = look(table, &stranger);
        if matches!(first, Sight::Silent | Sight::Other | Sight::Harmless) {
            continue;
        }
        answered = true;
        if let Sight::Rows(rows) = &first {
            found(report, Place::Table, table, Audience::Everyone, rows);
            continue;
        }
        let refused = matches!(first, Sight::Refused);
        if refused {
            // Ohne Freigabe hilft auch eine fehlende Regel dem Fremden nicht.
            report.doubts.retain(|d| {
                *d != Doubt::Table {
                    name: table.clone(),
                }
            });
            if let Some(known) = exposure(report, Place::Table, table) {
                known.audience = Audience::Members;
            }
        }
        // Konten werden nur auf dem eigenen Rechner angelegt.
        if !local(&backend.url) {
            report.no_second_user = true;
            continue;
        }
        let pass = second.get_or_insert_with(|| member(visitor, guest, backend, &stranger));
        let Some(pass) = pass else {
            report.no_second_user = true;
            continue;
        };
        match look(table, &pass.headers) {
            Sight::Rows(rows) => {
                let foreign: Vec<Value> = rows
                    .into_iter()
                    .filter(|r| !belongs(r, &pass.own))
                    .collect();
                if !foreign.is_empty() {
                    found(report, Place::Table, table, Audience::Members, &foreign);
                }
            }
            Sight::Refused if refused => report
                .exposures
                .retain(|e| !(e.place == Place::Table && e.name == *table)),
            _ => {}
        }
    }
    if answered {
        report.visited = true;
        report.remote = None;
    }
}

fn member(
    visitor: &dyn Visitor,
    guest: &Guest,
    backend: &Backend,
    stranger: &[(&'static str, String)],
) -> Option<Pass> {
    let paths = ["token?grant_type=password", "signup"];
    let entry = paths.iter().find_map(|path| {
        let answer = visitor.ask(&Ask {
            url: format!("{}/auth/v1/{path}", backend.url),
            headers: stranger.to_vec(),
            post: Some(json!({"email": guest.email, "password": guest.password})),
        })?;
        let json: Value = serde_json::from_str(&answer.body).ok()?;
        json["access_token"].is_string().then_some(json)
    })?;
    let token = entry["access_token"].as_str()?;
    Some(Pass {
        headers: vec![
            ("apikey", backend.key.clone()),
            ("Authorization", format!("Bearer {token}")),
        ],
        own: vec![json!(guest.email), entry["user"]["id"].clone()],
    })
}

fn own_server(
    visitor: &dyn Visitor,
    guest: &Guest,
    server: &Server,
    base: &str,
    report: &mut Report,
) {
    let look = |path: &str, headers: &[(&'static str, String)]| {
        let mut headers = headers.to_vec();
        headers.push(("Accept", "application/json".into()));
        let ask = |path: &str| {
            visitor.ask(&Ask {
                url: format!("{base}{path}"),
                headers: headers.clone(),
                post: None,
            })
        };
        let answer = ask(path);
        // Manche Server leiten nur auf dieselbe Adresse mit Schrägstrich um.
        let slash = format!("{path}/");
        let same = answer.as_ref().is_some_and(|a| {
            (300..400).contains(&a.status)
                && a.location
                    .as_deref()
                    .is_some_and(|l| l == slash || l == format!("{base}{slash}"))
        });
        sight(if same { ask(&slash) } else { answer })
    };
    let mut guarded = Vec::new();
    let mut answered = 0;
    for path in &server.routes {
        match look(path, &[]) {
            Sight::Silent | Sight::Other => continue,
            Sight::Rows(rows) => found(report, Place::Address, path, Audience::Everyone, &rows),
            // Eine leere Liste für einen Fremden heißt: Es fragt niemand nach.
            Sight::Nothing => found(report, Place::Address, path, Audience::Everyone, &[]),
            Sight::Refused => guarded.push(path),
            Sight::Harmless => {}
        }
        answered += 1;
    }
    if answered == 0 {
        return;
    }
    report.visited = true;
    report.checked += answered;
    report.doubts.retain(|d| *d != Doubt::Server);
    if guarded.is_empty() {
        return;
    }
    let Some(pass) = server_member(visitor, guest, server, base) else {
        report.no_second_user = true;
        return;
    };
    for path in guarded {
        if let Sight::Rows(rows) = look(path, &pass.headers) {
            let foreign: Vec<Value> = rows
                .into_iter()
                .filter(|r| !belongs(r, &pass.own))
                .collect();
            if !foreign.is_empty() {
                found(report, Place::Address, path, Audience::Members, &foreign);
            }
        }
    }
}

pub(super) fn server_member(
    visitor: &dyn Visitor,
    guest: &Guest,
    server: &Server,
    base: &str,
) -> Option<Pass> {
    // Erst anmelden: Vielleicht gibt es das Konto schon vom letzten Mal.
    [&server.login, &server.register, &server.login]
        .into_iter()
        .flatten()
        .find_map(|path| {
            let answer = visitor.ask(&Ask {
                url: format!("{base}{path}"),
                headers: Vec::new(),
                post: Some(guest.form()),
            })?;
            if !(200..400).contains(&answer.status) {
                return None;
            }
            let json: Value = serde_json::from_str(&answer.body).unwrap_or_default();
            let mut headers = Vec::new();
            if !answer.cookies.is_empty() {
                headers.push(("Cookie", answer.cookies.join("; ")));
            }
            let token = ["access_token", "accessToken", "token", "jwt"]
                .iter()
                .find_map(|key| json[key].as_str().or(json["data"][key].as_str()));
            if let Some(token) = token {
                headers.push(("Authorization", format!("Bearer {token}")));
            }
            let own = vec![
                json!(guest.email),
                guest.form()["username"].clone(),
                json["id"].clone(),
                json["user"]["id"].clone(),
            ];
            (!headers.is_empty()).then_some(Pass { headers, own })
        })
}

fn sight(answer: Option<Answer>) -> Sight {
    let Some(answer) = answer else {
        return Sight::Silent;
    };
    match answer.status {
        200..300 => match serde_json::from_str::<Value>(&answer.body) {
            Ok(json) => match entries(&json) {
                Some(rows) if rows.is_empty() => Sight::Nothing,
                Some(rows) => Sight::Rows(rows),
                None => Sight::Harmless,
            },
            Err(_) => Sight::Other,
        },
        401 | 403 => Sight::Refused,
        // Viele Server schicken Fremde mit einer Weiterleitung zur Anmeldung.
        300..=399 if answer.location.as_deref().is_some_and(to_login) => Sight::Refused,
        500.. => Sight::Silent,
        _ => Sight::Other,
    }
}

fn to_login(location: &str) -> bool {
    let lower = location.to_ascii_lowercase();
    ["login", "signin", "sign-in", "anmelden", "auth"]
        .iter()
        .any(|word| lower.contains(word))
}

/// Listen von Einträgen, auch eine Ebene tiefer. Ein einzelner Eintrag zählt
/// nur, wenn er nach einer Person aussieht: `{"ok": true}` ist keiner.
fn entries(json: &Value) -> Option<Vec<Value>> {
    let person = |v: &Value| {
        v.as_object().is_some_and(|o| {
            o.values()
                .any(|v| v.as_str().is_some_and(|s| s.contains('@')))
        })
    };
    match json {
        Value::Array(rows) => Some(rows.clone()),
        Value::Object(map) => {
            let lists: Vec<&Vec<Value>> = map.values().filter_map(Value::as_array).collect();
            if !lists.is_empty() {
                Some(lists.into_iter().flatten().cloned().collect())
            } else if person(json) {
                Some(vec![json.clone()])
            } else {
                let inner: Vec<Value> = map.values().filter(|v| person(v)).cloned().collect();
                (!inner.is_empty()).then_some(inner)
            }
        }
        _ => None,
    }
}

/// Gehört der Eintrag dem Testkonto selbst?
fn belongs(row: &Value, own: &[Value]) -> bool {
    let Some(row) = row.as_object() else {
        return false;
    };
    row.iter().any(|(key, value)| match value {
        // Kurze Nummern kommen überall vor, sie zählen nur als Besitzer.
        Value::Number(_) => {
            let key = key.to_ascii_lowercase();
            ["user", "owner", "author"].iter().any(|k| key.contains(k)) && own.contains(value)
        }
        Value::String(text) => !text.is_empty() && own.contains(value),
        _ => false,
    })
}

fn exposure<'a>(report: &'a mut Report, place: Place, name: &str) -> Option<&'a mut Exposure> {
    report
        .exposures
        .iter_mut()
        .find(|e| e.place == place && e.name == name)
}

fn found(report: &mut Report, place: Place, name: &str, audience: Audience, rows: &[Value]) {
    report
        .doubts
        .retain(|d| *d != Doubt::Table { name: name.into() });
    let fields: Vec<String> = rows
        .first()
        .and_then(Value::as_object)
        .map(|row| row.keys().take(MAX_FIELDS).cloned().collect())
        .unwrap_or_default();
    let known = match exposure(report, place, name) {
        Some(known) => known,
        None => {
            report.exposures.push(Exposure {
                place,
                name: name.to_string(),
                audience,
                change: false,
                seen: false,
                fields: Vec::new(),
            });
            report.exposures.last_mut().expect("gerade angelegt")
        }
    };
    known.audience = audience;
    known.seen = !rows.is_empty();
    known.fields = fields;
}
