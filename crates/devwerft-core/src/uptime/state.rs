//! Was der Wächter weiß, je Projekt ein Eintrag in `uptime.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::domain::Registration;
use super::faults::{Fault, genuine};
use super::guard::Guarding;
use super::probe::{Eyes, Naming, has_own_domain};
use super::reports::Report;
use super::{Answer, Cause, Certificate};
use crate::storage::{with_path_lock, write_atomic};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

const EVERY: i64 = 15 * MINUTE;
/// Nach einer Störung schneller, um sie zu bestätigen.
const RETRY: i64 = 2 * MINUTE;
/// Bei bestätigter Störung, damit das Ende bald auffällt.
const WHILE_DOWN: i64 = 5 * MINUTE;
const CERTIFICATE_EVERY: i64 = 6 * HOUR;
const DOMAIN_EVERY: i64 = DAY;
const FAULTS_EVERY: i64 = HOUR;

/// Nach dem Veröffentlichen dauert es manchmal, bis die Seite überall da ist.
const SETTLE: i64 = 10 * MINUTE;

/// So oft muss es hintereinander scheitern, bis es eine Störung ist.
const MISSES: u32 = 2;
/// Ohne jede Antwort kann es auch am eigenen Anschluss liegen.
const MISSES_SILENT: u32 = 3;
/// So lange vor dem Ende wird höchstens gewarnt.
const WARN: i64 = 14 * DAY;
/// Was so lange nicht mehr auftrat, zählt nicht mehr.
const FAULT_FRESH: i64 = 7 * DAY;

/// So viele Wechsel bleiben bekannt.
const TURNS: usize = 20;

/// Wer beobachtet wird.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subject {
    pub project: PathBuf,
    pub url: String,
    /// Woran die eigene Seite zu erkennen ist.
    pub title: Option<String>,
    /// Schlüssel zum Abholen von Fehlern.
    pub key: Option<String>,
    /// Läuft auf einem eigenen Server statt bei einem Anbieter für Seiten.
    pub server: bool,
}

/// Eine Störung, die der Mensch kennen sollte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "trouble", rename_all = "kebab-case")]
pub enum Trouble {
    /// `code` fehlt, wenn gar nichts antwortet.
    Down {
        code: Option<u16>,
        /// Fehlt, wenn die Ursache unklar ist.
        cause: Option<Cause>,
        since: i64,
    },
    Elsewhere {
        cause: Option<Cause>,
        since: i64,
    },
    /// `until`, falls das Zertifikat abgelaufen ist.
    Untrusted {
        until: Option<i64>,
        since: i64,
    },
    CertificateSoon {
        until: i64,
    },
    DomainSoon {
        name: String,
        until: i64,
    },
    Faults {
        faults: Vec<Fault>,
    },
}

/// Alles auf einen Blick, wie das Handy es in der Übersicht zeigt (ADR-0144).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Noch nie nachgesehen.
    Soon,
    Good,
    /// Zuletzt klappte es nicht, der nächste Blick entscheidet.
    Unsure,
    /// Es gibt mindestens eine Störung.
    Bad,
}

impl Verdict {
    /// Name auf der Leitung zum Handy.
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Soon => "soon",
            Verdict::Good => "good",
            Verdict::Unsure => "unsure",
            Verdict::Bad => "bad",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Problem {
    answer: Answer,
    #[serde(default)]
    cause: Option<Cause>,
    since: i64,
}

/// Ein Wechsel zwischen „läuft“ und „gestört“. Wer darauf wartet, erkennt an der
/// Nummer, was schon dran war, auch nach einem Neustart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub number: u64,
    /// Unix-Sekunden, zu denen es bestätigt war.
    pub at: i64,
    pub url: String,
    /// [`Answer::Fine`], wenn das Produkt wieder da ist.
    pub answer: Answer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    /// Regelmäßig nachsehen.
    pub enabled: bool,
    /// Auch die Vergabestelle der Domain fragen. Ab Werk aus, sie ist ein Dritter.
    pub domain: bool,
    /// Vom Menschen eingetragen, wenn DEVwerft die Adresse nicht selbst kennt.
    pub address: Option<String>,
    /// Der kleine Wächter auf dem eigenen Server, wenn der Mensch ihn will (ADR-0164).
    pub guard: Option<Guarding>,

    /// Zu dieser Adresse gehört alles Folgende.
    url: String,
    pub checked_at: Option<i64>,
    next_at: i64,
    /// So lange nach dem Veröffentlichen sieht der Wächter noch nicht hin.
    quiet_until: i64,
    misses: u32,
    missed_since: i64,
    problem: Option<Problem>,
    pub certificate: Option<Certificate>,
    certificate_at: i64,
    pub registration: Option<Registration>,
    registration_at: i64,
    faults: Vec<Fault>,
    faults_at: i64,
    /// Das Produkt gibt seine Fehler heraus.
    pub tells_faults: bool,
    /// Meldungen der Menschen, die das Produkt benutzen, wie es sie zuletzt nannte.
    reports: Vec<Report>,
    /// Davon hat der Mensch diese schon angenommen oder abgehakt.
    settled: BTreeSet<String>,
    /// Die letzten Wechsel, der jüngste zuletzt.
    pub turns: Vec<Turn>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            enabled: true,
            domain: false,
            address: None,
            guard: None,
            url: String::new(),
            checked_at: None,
            next_at: 0,
            quiet_until: 0,
            misses: 0,
            missed_since: 0,
            problem: None,
            certificate: None,
            certificate_at: 0,
            registration: None,
            registration_at: 0,
            faults: Vec::new(),
            faults_at: 0,
            tells_faults: false,
            reports: Vec::new(),
            settled: BTreeSet::new(),
            turns: Vec::new(),
        }
    }
}

/// Was beim Nachsehen herauskam. Was nicht dran war, ist `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings {
    url: String,
    /// Der Mensch hat gefragt und will die Antwort sofort.
    asked: bool,
    /// `None`, wenn dieser Rechner gerade kein Netz hat.
    page: Option<Answer>,
    cause: Option<Cause>,
    certificate: Option<Option<Certificate>>,
    registration: Option<Option<Registration>>,
    faults: Option<Option<Vec<Fault>>>,
    reports: Option<Vec<Report>>,
}

impl Findings {
    /// Dieser Rechner hat gerade selbst kein Netz.
    pub fn offline(&self) -> bool {
        self.page.is_none()
    }
}

/// Wurde es zuletzt vor mehr als `every` Sekunden getan? Eine verstellte Uhr
/// darf nicht für immer sperren.
fn due(last: i64, every: i64, now: i64) -> bool {
    now - last >= every || last > now
}

/// Woran es liegt, soweit die Antwort das verrät. Auf dem eigenen Server kann
/// jeder Fehler auch vom Programm kommen.
fn cause(page: Answer, naming: Naming, server: bool) -> Option<Cause> {
    match page {
        Answer::Silent if naming == Naming::Unknown => Some(Cause::Address),
        Answer::Status {
            code: 403 | 404 | 410,
        } if !server => Some(Cause::Files),
        Answer::Status { code: 500.. } if !server => Some(Cause::Provider),
        _ => None,
    }
}

/// Sieht nach, was dran ist. `all` fragt alles, etwa wenn der Mensch es will.
pub fn look(watch: &Watch, subject: &Subject, eyes: &impl Eyes, now: i64, all: bool) -> Findings {
    let url = subject.url.as_str();
    let mut found = Findings {
        url: subject.url.clone(),
        asked: all,
        page: None,
        cause: None,
        certificate: None,
        registration: None,
        faults: None,
        reports: None,
    };
    if !eyes.connected(url) {
        return found;
    }
    let fresh = Watch::default();
    // Wechselt die Adresse, gilt das Bisherige nicht mehr.
    let known = if watch.url == url { watch } else { &fresh };
    let page = eyes.page(url, subject.title.as_deref());
    let naming = if page == Answer::Silent {
        eyes.naming(url)
    } else {
        Naming::Known
    };
    if naming == Naming::Nothing {
        return found;
    }
    found.cause = cause(page, naming, subject.server);
    found.page = Some(page);
    let expiring = known.certificate.is_some_and(|c| c.until - now < margin(c));
    if url.starts_with("https://")
        && (all
            || expiring
            || page == Answer::Untrusted
            || known.problem.is_some()
            || due(known.certificate_at, CERTIFICATE_EVERY, now))
    {
        found.certificate = Some(eyes.certificate(url));
    }
    if watch.domain && has_own_domain(url) && (all || due(known.registration_at, DOMAIN_EVERY, now))
    {
        found.registration = Some(eyes.domain(url));
    }
    if let Some(key) = &subject.key
        // Auch wer die Startseite nicht mehr liefert, kann seine Fehler noch nennen.
        && matches!(page, Answer::Fine | Answer::Status { .. })
        && (all || !known.faults.is_empty() || due(known.faults_at, FAULTS_EVERY, now))
    {
        found.faults = Some(
            eyes.faults(url, key)
                .map(|faults| genuine(faults, &subject.project)),
        );
        found.reports = eyes.reports(url, key);
    }
    found
}

/// Ab wann vor dem Ende gewarnt wird. Kurzlebige Zertifikate werden erst kurz
/// vorher erneuert, eine feste Frist gäbe dort ständig Fehlalarm.
fn margin(certificate: Certificate) -> i64 {
    ((certificate.until - certificate.from) / 5).clamp(0, WARN)
}

impl Watch {
    pub fn is_due(&self, url: &str, now: i64) -> bool {
        self.enabled
            // Eine verstellte Uhr darf nicht für immer sperren.
            && !(1..=SETTLE).contains(&(self.quiet_until - now))
            && (self.url != url
                || self.next_at <= now
                // Die Uhr wurde zurückgestellt.
                || self.checked_at.is_some_and(|at| at > now))
    }

    /// Kann diese Adresse eine eigene Domain haben?
    pub fn can_ask_domain(url: &str) -> bool {
        has_own_domain(url)
    }

    /// Es steht etwas anderes online: beginnt nach kurzer Ruhe neu.
    pub fn restart(&mut self, now: i64) {
        // Was gemeldet wurde, ist mit einer neuen Fassung nicht erledigt.
        let (url, reports) = (
            std::mem::take(&mut self.url),
            std::mem::take(&mut self.reports),
        );
        self.forget();
        (self.url, self.reports) = (url, reports);
        self.quiet_until = now + SETTLE;
    }

    /// Vergisst alles Gesehene. Die Wahl des Menschen und die Wechsel bleiben.
    fn forget(&mut self) {
        *self = Self {
            enabled: self.enabled,
            domain: self.domain,
            address: self.address.take(),
            guard: self.guard.take(),
            // War das Produkt gestört, soll eine neue Fassung es auch wieder
            // „da“ melden können.
            turns: std::mem::take(&mut self.turns),
            settled: std::mem::take(&mut self.settled),
            ..Self::default()
        };
    }

    pub fn learn(&mut self, found: Findings, now: i64) {
        if self.url != found.url {
            self.forget();
            self.url.clone_from(&found.url);
        }
        let Some(page) = found.page else {
            self.next_at = now + RETRY;
            return;
        };
        self.checked_at = Some(now);
        if page == Answer::Fine {
            self.misses = 0;
            self.problem = None;
            if self.turns.last().is_some_and(|t| t.answer != Answer::Fine) {
                self.turn(page, now);
            }
        } else {
            if self.misses == 0 {
                self.missed_since = now;
            }
            self.misses = self.misses.saturating_add(1);
            let needed = match page {
                Answer::Silent => MISSES_SILENT,
                _ => MISSES,
            };
            if let Some(problem) = &mut self.problem {
                // Dieselbe Störung kann ihr Gesicht wechseln, bleibt aber eine.
                problem.answer = page;
                problem.cause = found.cause;
            } else if self.misses >= needed || found.asked {
                self.problem = Some(Problem {
                    answer: page,
                    cause: found.cause,
                    since: self.missed_since,
                });
                if self.turns.last().is_none_or(|t| t.answer == Answer::Fine) {
                    self.turn(page, now);
                }
            }
        }
        self.next_at = now
            + match (&self.problem, self.misses) {
                (Some(_), _) => WHILE_DOWN,
                (None, 0) => EVERY,
                (None, _) => RETRY,
            };
        if let Some(certificate) = found.certificate {
            self.certificate_at = now;
            self.certificate = certificate.or(self.certificate);
        }
        if let Some(registration) = found.registration {
            self.registration_at = now;
            if registration.is_some() {
                self.registration = registration;
            }
        }
        if let Some(faults) = found.faults {
            self.faults_at = now;
            // Ein gestörtes Produkt sagt nichts darüber, ob es sonst Fehler nennt.
            if faults.is_some() || page == Answer::Fine {
                self.tells_faults = faults.is_some();
            }
            // Ein Aussetzer löscht nicht, was schon bekannt ist.
            if let Some(faults) = faults {
                self.faults = faults;
            }
        }
        // Was das Produkt nicht mehr nennt, ist auch hier weg, etwa weil jemand
        // sein Konto gelöscht hat.
        if let Some(reports) = found.reports {
            self.settled
                .retain(|id| reports.iter().any(|r| r.id == *id));
            self.reports = reports;
        }
    }

    /// Meldungen, um die sich noch niemand gekümmert hat, die neueste zuerst.
    pub fn reports(&self, url: &str) -> Vec<Report> {
        if !self.enabled || self.url != url {
            return Vec::new();
        }
        let open = |r: &&Report| !self.settled.contains(&r.id);
        self.reports.iter().filter(open).cloned().collect()
    }

    /// Diese Meldungen sind angenommen oder abgehakt.
    pub fn settle(&mut self, ids: &[String]) {
        let known = |id: &&String| self.reports.iter().any(|r| r.id == **id);
        let done: Vec<String> = ids.iter().filter(known).cloned().collect();
        self.settled.extend(done);
    }

    fn turn(&mut self, answer: Answer, now: i64) {
        self.turns.push(Turn {
            number: self.turns.last().map_or(1, |t| t.number + 1),
            at: now,
            url: self.url.clone(),
            answer,
        });
        let surplus = self.turns.len().saturating_sub(TURNS);
        self.turns.drain(..surplus);
    }

    /// Zuletzt klappte es nicht, bestätigt ist die Störung noch nicht.
    pub fn unsure(&self) -> bool {
        self.misses > 0 && self.problem.is_none()
    }

    /// `None`, wenn niemand nachsehen soll.
    pub fn verdict(&self, url: &str, now: i64) -> Option<Verdict> {
        if !self.enabled {
            return None;
        }
        Some(if self.url != url || self.checked_at.is_none() {
            Verdict::Soon
        } else if !self.troubles(url, now).is_empty() {
            Verdict::Bad
        } else if self.unsure() {
            Verdict::Unsure
        } else {
            Verdict::Good
        })
    }

    /// Fehler, die das Produkt unter dieser Adresse in letzter Zeit gemeldet hat.
    pub fn fresh_faults(&self, url: &str, now: i64) -> Vec<Fault> {
        if !self.enabled || self.url != url {
            return Vec::new();
        }
        let fresh = |f: &&Fault| now - f.last < FAULT_FRESH;
        self.faults.iter().filter(fresh).cloned().collect()
    }

    /// Alle Störungen, die gerade gelten.
    pub fn troubles(&self, url: &str, now: i64) -> Vec<Trouble> {
        if !self.enabled || self.url != url {
            return Vec::new();
        }
        let mut list = Vec::new();
        let mut invalid = false;
        if let Some(Problem {
            answer,
            cause,
            since,
        }) = self.problem
        {
            let expired = self.domain
                && self
                    .registration
                    .as_ref()
                    .is_some_and(|r| r.until.is_some_and(|until| until <= now));
            let cause = if expired { Some(Cause::Address) } else { cause };
            list.push(match answer {
                Answer::Status { code } => Trouble::Down {
                    code: Some(code),
                    cause,
                    since,
                },
                Answer::Elsewhere => Trouble::Elsewhere { cause, since },
                Answer::Untrusted => {
                    invalid = true;
                    Trouble::Untrusted {
                        until: self.certificate.map(|c| c.until).filter(|u| *u <= now),
                        since,
                    }
                }
                Answer::Silent | Answer::Fine => Trouble::Down {
                    code: None,
                    cause,
                    since,
                },
            });
        }
        if let Some(certificate) = self.certificate
            && !invalid
            && certificate.until - now < margin(certificate)
        {
            list.push(Trouble::CertificateSoon {
                until: certificate.until,
            });
        }
        if self.domain
            && let Some(Registration {
                name,
                until: Some(until),
            }) = &self.registration
            && until - now < WARN
        {
            list.push(Trouble::DomainSoon {
                name: name.clone(),
                until: *until,
            });
        }
        let faults = self.fresh_faults(url, now);
        if !faults.is_empty() {
            list.push(Trouble::Faults { faults });
        }
        list
    }
}

pub struct UptimeStore {
    file: PathBuf,
}

type Entries = BTreeMap<String, Watch>;

impl UptimeStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn read(&self) -> Result<Entries, String> {
        crate::damaged::read(&self.file)
            .map_err(|e| format!("Der Stand des Wächters ist nicht lesbar: {e}"))
    }

    pub fn get(&self, project: &Path) -> Result<Watch, String> {
        Ok(self
            .read()?
            .remove(project.to_string_lossy().as_ref())
            .unwrap_or_default())
    }

    /// Ändert einen Eintrag und gibt den neuen Stand zurück.
    pub fn update(&self, project: &Path, work: impl FnOnce(&mut Watch)) -> Result<Watch, String> {
        with_path_lock(&self.file, || {
            let mut entries = self.read()?;
            let watch = entries
                .entry(project.to_string_lossy().into_owned())
                .or_default();
            work(watch);
            let watch = watch.clone();
            let text = serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string())?;
            write_atomic(&self.file, &text)
                .map_err(|e| format!("Der Stand des Wächters wurde nicht gespeichert: {e}"))?;
            Ok(watch)
        })
    }
}
