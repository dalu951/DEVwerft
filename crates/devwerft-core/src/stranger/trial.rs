//! Probe aufs Exempel (ADR-0064): Ein Produkt aus einem Baustein startet DEVwerft
//! selbst, mit leerer Datenbank in einem Wegwerfordner. Ein Testkonto bekommt
//! Einträge, dann versuchen ein Fremder und ein zweites Konto, sie zu lesen, zu
//! ändern und zu löschen. Teilen sich Konten Einträge über Gruppen (ADR-0108), ist
//! ein drittes Konto Mitglied und muss sie sehen. Kennen die Gruppen Rollen
//! (ADR-0143), versucht es mit jeder Rolle, was dieser nicht zusteht. Echte Daten
//! sind nie im Spiel.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::run::{Running, Start, job, start};
use super::survey::Server;
use super::visit::{WebVisitor, server_member};
use super::{Audience, Doubt, Exposure, Guest, Place, Report, Survey};
use crate::project::Block;
use crate::sandbox;

const SEED: &str = include_str!("seed.cjs");
const SEED_LIMIT: Duration = Duration::from_secs(20);
const MAX_FIELDS: usize = 12;
/// So viele Kombinationen von Kennungen je Adresse.
const MAX_FILLS: usize = 12;

/// Stand der Datenbank, so wie `seed.cjs` ihn ausgibt.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct State {
    /// Das Testkonto steht in der Datenbank.
    account: bool,
    /// Je Tabelle ein Eintrag des Testkontos. `None`, wenn sich keiner anlegen ließ.
    tables: BTreeMap<String, Option<Sample>>,
    /// Tabellen der Gruppen, in denen beide Mitglieder stehen.
    #[serde(default)]
    joined: Vec<String>,
    /// Rollen unterhalb der Verwaltung. Leer, wenn die Gruppen keine kennen.
    #[serde(default)]
    roles: Vec<String>,
    /// Tabellen, die nur ändern darf, wer die Gruppe verwaltet.
    #[serde(default)]
    managed: Vec<String>,
    /// Das Produkt nimmt Dateien an, und an der Zeile in `files` hängt ein Inhalt (ADR-0153).
    #[serde(default)]
    uploads: bool,
    /// Das Mitglied, bevor `seed.cjs` seine Rolle neu setzte. Nur bei Gruppen mit Rollen.
    #[serde(default)]
    mate: Option<Mate>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Mate {
    /// Tabelle der Konten.
    table: String,
    id: Value,
    /// `None`, wenn es nicht mehr zur Gruppe gehört.
    role: Option<String>,
    row: Value,
}

/// Die Rolle, die nichts ändern darf. So nennt sie auch der Baustein.
const READER: &str = "reader";

/// Wer eine Änderung versucht.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Actor<'a> {
    Outsider(Audience),
    Role(&'a str),
}

impl Actor<'_> {
    fn audience(self) -> Audience {
        match self {
            Self::Outsider(audience) => audience,
            Self::Role(READER) => Audience::Readers,
            Self::Role(_) => Audience::Writers,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Sample {
    row: Value,
    id: Value,
    /// Fehlte und wurde gerade angelegt.
    fresh: bool,
    /// Steht die Markierung darin, verrät eine Antwort diese Tabelle.
    telling: bool,
    /// So viele Zeilen hängen an der Gruppe oder am Eintrag des Testkontos.
    #[serde(default)]
    attached: usize,
}

struct Database<'a> {
    dir: &'a Path,
    data: &'a Path,
    guest: &'a Guest,
    mate: &'a Guest,
    cancel: &'a AtomicBool,
}

impl Database<'_> {
    /// Ergänzt fehlende Einträge, gibt dem Mitglied `role` und liest den Stand.
    fn state(&self, role: &str) -> Option<State> {
        let args = [
            "--disable-warning=ExperimentalWarning".to_string(),
            "--input-type=commonjs".into(),
            "-e".into(),
            SEED.into(),
            self.data.display().to_string(),
            self.guest.name().into(),
            self.guest.email.clone(),
            self.mate.email.clone(),
            role.into(),
        ];
        let command = sandbox::command(&job(self.dir, "node", &args)).ok()?;
        let done = sandbox::finish(command, None, SEED_LIMIT, self.cancel).ok()?;
        serde_json::from_str(done.stdout.trim()).ok()
    }
}

type Headers = Vec<(&'static str, String)>;

struct Client {
    agent: ureq::Agent,
    base: String,
}

impl Client {
    fn new(base: &str) -> Self {
        Self {
            // Der eigene Rechner ist nie hinter einem Proxy.
            agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(10)))
                .build()
                .into(),
            base: base.to_string(),
        }
    }

    /// Status und Inhalt der Antwort. Ein bloßer Text als `body` geht als Datei hinaus.
    fn send(
        &self,
        method: &str,
        path: &str,
        headers: &Headers,
        body: Option<&Value>,
    ) -> Option<(u16, String)> {
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.base));
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let response = match body {
            Some(Value::String(file)) => self.agent.run(
                request
                    .header("content-type", "application/octet-stream")
                    .body(file.clone())
                    .ok()?,
            ),
            Some(body) => self.agent.run(
                request
                    .header("content-type", "application/json")
                    .body(body.to_string())
                    .ok()?,
            ),
            None => self.agent.run(request.body(()).ok()?),
        };
        let mut response = response.ok()?;
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Some((response.status().as_u16(), text))
    }
}

/// Setzt echte Kennungen in `/api/entries/:id` ein. Der Name des Platzhalters
/// (`:user`) oder der Ordner davor nennt meist die Tabelle, sonst kommen alle infrage.
/// Gibt es Rollen, kommt auch das Mitglied als Ziel infrage.
fn fill(path: &str, state: &State) -> Vec<String> {
    let id = |id: &Value| match id {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    let samples = || {
        state
            .tables
            .iter()
            .filter_map(|(n, s)| Some((n, s.as_ref()?)))
    };
    let mut filled = vec![String::new()];
    let mut before = "";
    for part in path.split('/').skip(1) {
        let options: Vec<String> = if part.starts_with([':', '{', '[']) {
            let called = |table: &str| -> Vec<String> {
                let mate = state.mate.iter().map(|m| (&m.table, &m.id));
                samples()
                    .map(|(name, s)| (name, &s.id))
                    .chain(mate)
                    .filter(|(name, _)| name.eq_ignore_ascii_case(table))
                    .filter_map(|(_, value)| id(value))
                    .collect()
            };
            let own = part.trim_matches([':', '{', '}', '[', ']']);
            let mut named = called(&format!("{own}s"));
            if named.is_empty() {
                named = called(before);
            }
            if named.is_empty() {
                samples().filter_map(|(_, s)| id(&s.id)).collect()
            } else {
                named
            }
        } else {
            vec![part.to_string()]
        };
        filled = filled
            .iter()
            .flat_map(|start| options.iter().map(move |o| format!("{start}/{o}")))
            .take(MAX_FILLS)
            .collect();
        before = part;
    }
    filled
}

/// Das innerste Objekt, in dem die Markierung steht.
fn marked_object(json: &Value, mark: &str) -> Option<Value> {
    let inner = match json {
        Value::Array(list) => list.iter().find_map(|v| marked_object(v, mark)),
        Value::Object(map) => map.values().find_map(|v| marked_object(v, mark)),
        _ => None,
    };
    inner.or_else(|| {
        json.as_object()?
            .values()
            .any(|v| v.as_str().is_some_and(|s| s.contains(mark)))
            .then(|| json.clone())
    })
}

/// Dieselben Angaben mit anderem Text: So sähe eine echte Änderung aus. Kennungen
/// aus `ids`, etwa die der Gruppe, bleiben.
fn forged(object: &Value, mark: &str, ids: &[&str]) -> Value {
    let mut object = object.clone();
    if let Some(map) = object.as_object_mut() {
        for (key, value) in map {
            if key != "id"
                && value
                    .as_str()
                    .is_some_and(|s| s.contains(mark) && !ids.contains(&s))
            {
                *value = json!("Von jemand anderem");
            }
        }
    }
    object
}

fn note(report: &mut Report, name: &str, audience: Audience, change: bool, object: Option<&Value>) {
    let place = Place::Address;
    let outside = |a: Audience| a <= Audience::Members;
    let known = report.exposures.iter().position(|e| {
        let same = outside(e.audience) && outside(audience) || e.audience == audience;
        // Was schon Fremde ändern können, muss nicht für jede Rolle noch einmal dastehen.
        let wider = e.change && outside(e.audience);
        e.place == place && e.name == name && (same || wider)
    });
    let at = known.unwrap_or_else(|| {
        report.exposures.push(Exposure {
            place,
            name: name.to_string(),
            audience,
            change: false,
            seen: false,
            fields: Vec::new(),
        });
        report.exposures.len() - 1
    });
    let entry = &mut report.exposures[at];
    entry.audience = entry.audience.min(audience);
    entry.change |= change;
    if !change {
        entry.seen = true;
    }
    if let Some(map) = object.and_then(Value::as_object) {
        entry.fields = map.keys().take(MAX_FIELDS).cloned().collect();
    }
}

/// Die Adresse des Produkts als Zahl. Windows sucht `localhost` zuerst unter `::1`,
/// wo niemand antwortet, und das kostet je Anfrage rund zwei Sekunden.
fn near(product: &Running) -> String {
    product.url.replacen("//localhost:", "//127.0.0.1:", 1)
}

/// Startet das Produkt in `dir`, einer Wegwerfkopie mit allen Paketen, und
/// probiert es aus. `None`, wenn es nicht aus einem Baustein stammt oder nicht
/// startet; dann bleibt nur [`Survey::visit`].
pub fn trial(dir: &Path, survey: &Survey, cancel: &AtomicBool) -> Option<Report> {
    Block::of(dir)?;
    let server = survey.server.as_ref()?;
    let data = tempfile::Builder::new()
        .prefix(".fremdenblick-")
        .tempdir_in(dir)
        .ok()?;
    let main = data.path().join("eins");
    let Start::Running(mut product) = start(dir, &main, "127.0.0.1", false, &[], cancel) else {
        return None;
    };
    let visitor = WebVisitor::default();
    let (owner, other, mate) = (Guest::default(), Guest::default(), Guest::default());
    let enter =
        |guest: &Guest, product: &Running| server_member(&visitor, guest, server, &near(product));
    let first = enter(&owner, &product);
    let mut second = enter(&other, &product);
    let open_sign_up = (first.is_some() && server.register.is_some()).then_some(second.is_some());
    if open_sign_up == Some(false) {
        // Neue Konten nur mit Einladung. Das Produkt läuft weiter mit denselben Daten,
        // nur lässt es die Testkonten jetzt hinein.
        drop(product);
        let Start::Running(again) = start(dir, &main, "127.0.0.1", true, &[], cancel) else {
            return None;
        };
        product = again;
        second = enter(&other, &product);
    }
    let third = second.as_ref().and_then(|_| enter(&mate, &product));
    let database = Database {
        dir,
        data: &main,
        guest: &owner,
        mate: &mate,
        cancel,
    };
    let state = database.state(READER)?;
    let mut report = survey.report.clone();
    let mut probe = Probe {
        client: Client::new(&near(&product)),
        database: &database,
        mark: owner.name(),
        owner: first.map(|p| p.headers).unwrap_or_default(),
        other: second.map(|p| p.headers),
        mate: third.map(|p| p.headers),
        state,
        objects: BTreeMap::new(),
        told: BTreeSet::new(),
        opened: false,
        enter: &|| Some(enter(&mate, &product)?.headers),
        cancel,
    };
    let accounts = probe.state.account && probe.other.is_some();
    probe.read(server, &mut report);
    probe.change(server, &mut report)?;
    probe.overstep(server, &mut report)?;
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    report.visited = true;
    report.checked += server.calls.len();
    report.no_second_user = !accounts && server.register.is_some();
    report.open_sign_up = open_sign_up;
    report.doubts.retain(|d| *d != Doubt::Server);
    let open = |e: &Exposure| e.audience == Audience::Everyone;
    if server.register.is_none()
        && report.exposures.iter().any(open)
        && only_here(dir, data.path(), &probe, server, cancel)
    {
        // Wer an diesem Rechner sitzt, darf alles sehen, sonst erreicht es niemand.
        report.exposures.retain(|e| e.place != Place::Address);
        report.only_here = true;
    }
    for (name, sample) in &probe.state.tables {
        let untried = match sample {
            Some(sample) => sample.telling && !probe.told.contains(name),
            None => true,
        } || (name == "files" && probe.state.uploads && !probe.opened);
        if untried {
            report.doubts.push(Doubt::Untried { name: name.clone() });
        }
    }
    report
        .exposures
        .sort_by(|a, b| (a.audience, a.place, &a.name).cmp(&(b.audience, b.place, &b.name)));
    Some(report)
}

struct Probe<'a> {
    client: Client,
    database: &'a Database<'a>,
    /// Steht in jedem Eintrag des ersten Testkontos und sonst nirgends.
    mark: &'a str,
    owner: Headers,
    other: Option<Headers>,
    /// Gehört zur selben Gruppe wie das erste Konto.
    mate: Option<Headers>,
    state: State,
    /// Wie ein Eintrag über eine Adresse aussieht, als Vorlage für Änderungen.
    objects: BTreeMap<String, Value>,
    /// Tabellen, deren Eintrag der Besitzer selbst zu sehen bekam.
    told: BTreeSet<String>,
    /// Der Besitzer bekam den Inhalt seiner Datei.
    opened: bool,
    /// Meldet das Mitglied neu an.
    enter: &'a dyn Fn() -> Option<Headers>,
    cancel: &'a AtomicBool,
}

impl Probe<'_> {
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Erst der Besitzer, damit klar ist, was es zu sehen gäbe, dann die anderen.
    fn read(&mut self, server: &Server, report: &mut Report) {
        for (_, route) in server.calls.iter().filter(|(m, _)| m == "GET") {
            for path in fill(route, &self.state) {
                if self.stopped() {
                    return;
                }
                let seen = |headers: &Headers| {
                    let (_, text) = self.client.send("GET", &path, headers, None)?;
                    text.contains(self.mark).then_some(text)
                };
                let object = |text: &str| {
                    let json = serde_json::from_str(text).ok()?;
                    marked_object(&json, self.mark)
                };
                let nobody = Headers::new();
                let mine = seen(&self.owner);
                if let Some(text) = seen(&nobody) {
                    note(
                        report,
                        route,
                        Audience::Everyone,
                        false,
                        object(&text).as_ref(),
                    );
                } else if let Some(text) = self.other.as_ref().and_then(seen) {
                    note(
                        report,
                        route,
                        Audience::Members,
                        false,
                        object(&text).as_ref(),
                    );
                }
                let Some(text) = mine else { continue };
                self.opened |= text.contains(&format!("{} upload", self.mark));
                if !report.grouped
                    && !self.state.joined.is_empty()
                    && let Some(shared) = self.mate.as_ref().and_then(seen)
                {
                    // Die Gruppe selbst zu sehen genügt nicht, es geht um ihren Inhalt.
                    report.grouped = self
                        .state
                        .tables
                        .keys()
                        .filter(|name| !self.state.joined.contains(name))
                        .any(|name| shared.contains(&format!("{} {name}", self.mark)));
                }
                for (name, sample) in &self.state.tables {
                    let id = sample.as_ref().and_then(|s| s.id.as_str());
                    let shown = text.contains(&format!("{} {name}", self.mark))
                        || id.is_some_and(|id| id.contains(self.mark) && text.contains(id));
                    if shown {
                        self.told.insert(name.clone());
                    }
                }
                if let Some(object) = object(&text) {
                    self.objects.insert(path, object);
                }
            }
        }
    }

    /// Die Vorlage für eine Änderung an `path`: der Eintrag selbst, sonst einer mit
    /// derselben Kennung aus einer Liste oder von einer Adresse darüber.
    fn body(&self, path: &str) -> Value {
        let last = path.rsplit('/').next().unwrap_or_default();
        self.objects
            .get(path)
            .or_else(|| {
                self.objects
                    .values()
                    .find(|o| o["id"].as_str() == Some(last))
            })
            .or_else(|| {
                let above = |known: &str| {
                    path.strip_prefix(known)
                        .is_some_and(|rest| rest.starts_with('/'))
                };
                let nearest = self.objects.iter().rfind(|(known, _)| above(known));
                nearest.map(|(_, object)| object)
            })
            .or_else(|| self.objects.values().next())
            .map_or_else(
                || json!({}),
                |object| {
                    let samples = self.state.tables.values().flatten();
                    let ids: Vec<&str> = samples.filter_map(|s| s.id.as_str()).collect();
                    forged(object, self.mark, &ids)
                },
            )
    }

    /// Versucht eine Änderung. Kennen die Gruppen Rollen, auch die, das Mitglied zu
    /// befördern. `None`, wenn das Produkt alles ablehnt.
    fn attempt(&self, method: &str, path: &str, headers: &Headers) -> Option<()> {
        let mut bodies = vec![None];
        if method != "DELETE" {
            let body = self.body(path);
            bodies = vec![Some(body.clone())];
            if self.state.mate.is_some() {
                bodies.push(Some(json!({ "role": "owner" })));
                // So kommt eine ganze Tabelle an (ADR-0122).
                let mut table = body.clone();
                table["rows"] = json!([{ "row": 1, "entry": body }]);
                bodies.push(Some(table));
            }
        }
        let sent = |path: &str, body: Option<&Value>| {
            let (status, _) = self.client.send(method, path, headers, body)?;
            (status < 400).then_some(())
        };
        bodies
            .iter()
            .find_map(|body| sent(path, body.as_ref()))
            .or_else(|| {
                let file = (self.state.uploads && method == "POST").then(|| json!("%PDF-1.4"))?;
                sent(&format!("{path}?name=probe.pdf"), Some(&file))
            })
    }

    /// `None`, wenn sich der Stand der Datenbank nicht mehr lesen ließ.
    fn change(&mut self, server: &Server, report: &mut Report) -> Option<()> {
        // Das Lesen eben kann etwas vermerkt haben, etwa den letzten Besuch.
        self.state = self.database.state(READER)?;
        // Ohne Kennung nur Löschen, und das zuletzt: Es könnte das eigene Konto treffen.
        let (one, all): (Vec<_>, Vec<_>) = server
            .calls
            .iter()
            .filter(|(method, _)| method != "GET")
            .partition(|(_, path)| path.contains([':', '{', '[']));
        let all = all.into_iter().filter(|(method, _)| method == "DELETE");
        for (method, route) in one.into_iter().chain(all) {
            for path in fill(route, &self.state) {
                for (who, audience) in [
                    (Some(Headers::new()), Audience::Everyone),
                    (self.other.clone(), Audience::Members),
                ] {
                    if self.stopped() {
                        return None;
                    }
                    let Some(headers) = who else { continue };
                    if self.attempt(method, &path, &headers).is_none() {
                        continue;
                    }
                    let now = self.database.state(READER)?;
                    let harmed = self.harmed(&now, Actor::Outsider(audience));
                    self.state = now;
                    if harmed {
                        note(report, route, audience, true, None);
                        break;
                    }
                }
            }
        }
        Some(())
    }

    /// Jede Rolle versucht jede Änderung. `None` wie bei [`Self::change`].
    fn overstep(&mut self, server: &Server, report: &mut Report) -> Option<()> {
        // Anmelden und Registrieren gehört jedem.
        let entry =
            |path: &String| [&server.login, &server.register].contains(&&Some(path.clone()));
        // Adressen ohne Kennung zuletzt: Sie können das eigene Konto treffen.
        let (one, all): (Vec<_>, Vec<_>) = server
            .calls
            .iter()
            .filter(|(method, path)| method != "GET" && !entry(path))
            .partition(|(_, path)| path.contains([':', '{', '[']));
        for role in self.state.roles.clone() {
            self.mate = (self.enter)();
            self.state = self.database.state(&role)?;
            let actor = Actor::Role(&role);
            for (method, route) in one.iter().chain(&all) {
                for path in fill(route, &self.state) {
                    if self.stopped() {
                        return None;
                    }
                    let Some(headers) = &self.mate else { break };
                    if self.attempt(method, &path, headers).is_none() {
                        continue;
                    }
                    let now = self.database.state(&role)?;
                    if self.harmed(&now, actor) {
                        note(report, route, actor.audience(), true, None);
                    }
                    self.state = now;
                    if path == *route {
                        // Vielleicht war es das Abmelden.
                        self.mate = (self.enter)();
                    }
                }
            }
        }
        Some(())
    }

    /// Hat `actor` etwas verändert, das ihm nicht zusteht? Gelöschtes hat `seed.cjs`
    /// gerade neu angelegt.
    fn harmed(&self, now: &State, actor: Actor<'_>) -> bool {
        let mate = |state: &State| state.mate.as_ref().map(|m| (m.role.clone(), m.row.clone()));
        let role = now.mate.as_ref().and_then(|m| m.role.as_deref());
        let (all, standing) = match actor {
            // Vor dem ersten Versuch stand die Rolle vielleicht noch nicht fest.
            Actor::Outsider(_) => (
                true,
                mate(&self.state).map(|(_, row)| (Some(READER.to_string()), row)) != mate(now),
            ),
            // Selbst gehen darf jeder, sich befördern niemand.
            Actor::Role(own) => (own == READER, role.is_some_and(|r| r != own)),
        };
        standing
            || self.state.account != now.account
            || now
                .tables
                .iter()
                .filter(|(name, _)| all || self.state.managed.contains(name))
                .any(|(name, sample)| {
                    let before = self.state.tables.get(name).and_then(Option::as_ref);
                    match (before, sample) {
                        (Some(before), Some(now)) => {
                            now.fresh || before.row != now.row || self.grown(before, now)
                        }
                        (Some(_), None) => true,
                        _ => false,
                    }
                })
    }

    /// Kam in der Gruppe etwas dazu? Ohne Rollen ist das nicht zu beurteilen.
    fn grown(&self, before: &Sample, now: &Sample) -> bool {
        self.state.mate.is_some() && now.attached > before.attached
    }
}

/// Lehnt das Produkt jeden ab, der nicht an diesem Rechner sitzt? Es darf weder
/// unter fremdem Namen antworten noch sich ins Netz stellen lassen.
fn only_here(
    dir: &Path,
    data: &Path,
    probe: &Probe<'_>,
    server: &Server,
    cancel: &AtomicBool,
) -> bool {
    let foreign = vec![("host", "fremder.example".to_string())];
    let hidden = server
        .calls
        .iter()
        .filter(|(method, _)| method == "GET")
        .flat_map(|(_, route)| fill(route, &probe.state))
        .all(|path| {
            probe
                .client
                .send("GET", &path, &foreign, None)
                .is_some_and(|(status, text)| status >= 400 && !text.contains(probe.mark))
        });
    hidden
        && matches!(
            start(dir, &data.join("zwei"), "0.0.0.0", false, &[], cancel),
            Start::Refused
        )
}
