//! Fehler im Betrieb, die der Weg selbst behebt (ADR-0150). Der Wächter meldet
//! sie, hier steht je Fehler, wie oft es versucht wurde und was daraus wurde.
//! Online geht davon nichts, das entscheidet der Mensch.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::model::{Journey, Stage, Status, TaskRef};
use crate::flow::{FlowError, TaskTracker};
use crate::foreign::{NOTICE, Source, fence};
use crate::harness::shorten;
use crate::uptime::Fault;

/// So oft wird ein Fehler von selbst angegangen.
pub const MAX_TRIES: u32 = 2;
const DAY: i64 = 24 * 60 * 60;
/// Ein Produkt, in dem alles bricht, soll nicht das ganze Kontingent kosten.
const PER_DAY: usize = 5;
/// Was so lange erledigt ist und nicht mehr gemeldet wird, ist vergessen.
const KEEP: i64 = 30 * DAY;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum MendState {
    Open,
    /// Behoben, geprüft und auf dem Hauptstand.
    Mended,
    GivenUp {
        reason: String,
    },
}

/// Ein Fehler. Gleiche Art in derselben Datei gehört zusammen: Zeilen wandern
/// mit jeder Änderung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mending {
    /// Alle Stellen und Adressen, der häufigste zuerst. Schon geprüft
    /// ([`crate::uptime::genuine`]).
    pub faults: Vec<Fault>,
    #[serde(default)]
    pub tries: u32,
    /// Der Mensch hat selbst darum gebeten.
    #[serde(default)]
    pub asked: bool,
    /// Woran der vorige Versuch scheiterte.
    #[serde(default)]
    pub hint: Option<String>,
    /// Letzte Änderung (Unix-Sekunden).
    pub at: i64,
    #[serde(flatten)]
    pub state: MendState,
}

/// Der Mensch bittet um die Reparatur, vielleicht während gerade gebaut wird.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub at: i64,
    pub faults: Vec<Fault>,
}

/// Was die Oberfläche zu den gerade gemeldeten Fehlern sagt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum MendReport {
    /// `waits`: Es geht erst später oder nach einer Antwort weiter.
    Underway {
        waits: bool,
    },
    /// Die Korrektur liegt bereit. `left` Fehler sind noch offen.
    Ready {
        at: i64,
        left: usize,
    },
    GivenUp {
        reason: String,
    },
}

/// Woran ein Fehler wiederzuerkennen ist.
fn key(fault: &Fault) -> String {
    let file = fault.place.as_deref().map(|p| match p.rsplit_once(':') {
        Some((file, _)) => file,
        None => p,
    });
    let spot = file.or(fault.route.as_deref()).unwrap_or_default();
    format!(
        "{} {} {spot}",
        fault.name,
        fault.code.as_deref().unwrap_or_default()
    )
}

/// Fasst Zusammengehöriges zusammen, das Häufigste zuerst.
fn grouped(faults: &[Fault]) -> Vec<Vec<Fault>> {
    let mut groups: Vec<Vec<Fault>> = Vec::new();
    for fault in faults {
        match groups.iter_mut().find(|g| key(&g[0]) == key(fault)) {
            Some(group) => group.push(fault.clone()),
            None => groups.push(vec![fault.clone()]),
        }
    }
    for group in &mut groups {
        group.sort_by_key(|f| std::cmp::Reverse(f.count));
    }
    let total = |g: &Vec<Fault>| g.iter().map(|f| f.count).fold(0, u64::saturating_add);
    groups.sort_by_key(|g| std::cmp::Reverse(total(g)));
    groups
}

impl Mending {
    fn new(faults: Vec<Fault>, asked: bool, at: i64) -> Self {
        Self {
            faults,
            tries: 0,
            asked,
            hint: None,
            at,
            state: MendState::Open,
        }
    }

    fn key(&self) -> String {
        self.faults.first().map(key).unwrap_or_default()
    }

    /// Kurz und in jeder Sprache lesbar, etwa `TypeError in server/app.js:12`.
    pub fn title(&self) -> String {
        let Some(fault) = self.faults.first() else {
            return String::new();
        };
        match (&fault.place, &fault.route) {
            (Some(place), _) => format!("{} in {place}", fault.name),
            (None, Some(route)) => format!("{} ({route})", fault.name),
            (None, None) => fault.name.clone(),
        }
    }

    /// Als Aufgabe. Die Kennung bleibt gleich, damit ein unterbrochener Versuch
    /// weitergehen kann.
    pub fn task(&self) -> TaskRef {
        let digest = Sha256::digest(self.key().as_bytes());
        TaskRef {
            id: format!("F-{:02x}{:02x}{:02x}", digest[0], digest[1], digest[2]),
            title: self.title(),
        }
    }

    /// Eine Zeile je Stelle, für den Auftrag.
    pub(super) fn details(&self) -> String {
        let line = |f: &Fault| {
            let part = |label: &str, value: &Option<String>| {
                value
                    .as_ref()
                    .map(|v| format!(", {label} {v}"))
                    .unwrap_or_default()
            };
            format!(
                "- {}{}{}{}, seen {} times",
                f.name,
                part("code", &f.code),
                part("at", &f.place),
                part("while answering", &f.route),
                f.count
            )
        };
        self.faults.iter().map(line).collect::<Vec<_>>().join("\n")
    }
}

/// Gibt dem geführten Ablauf Titel und Branch. Im Plan steht der Fehler nicht.
pub(super) struct FaultTask {
    pub task: TaskRef,
    pub branch: &'static str,
}

impl TaskTracker for FaultTask {
    fn id(&self) -> &str {
        &self.task.id
    }
    fn title(&self) -> &str {
        &self.task.title
    }
    fn branch(&self) -> &str {
        self.branch
    }
    fn kind(&self) -> &'static str {
        "fix"
    }
    fn trailer(&self) -> String {
        String::new()
    }
    fn started(&mut self, _: &str) -> Result<(), FlowError> {
        Ok(())
    }
    fn finished(&mut self, _: &str) -> Result<(), FlowError> {
        Ok(())
    }
    fn blocked(&mut self, _: &str) {}
    fn own_files(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Der Auftrag. Was das Produkt gemeldet hat, kam aus dem Netz (ADR-0046).
pub(super) fn order(mending: &Mending) -> String {
    let mut order = format!(
        "Repair an error that occurred in the finished product while people were using it.\n\n\
         {NOTICE}\n{}\n\n\
         - Find the cause in the code. Line numbers belong to the version that is online and may \
         have moved since.\n\
         - First reproduce exactly this error with a test that fails because of it.\n\
         - Then fix the cause. Do not hide the error by catching and ignoring it, and never remove \
         or weaken the error counter.\n\
         - Change nothing else. If the cause is not in the code of this project, say so and change \
         nothing.",
        fence(Source::Fault, &mending.details())
    );
    if let Some(hint) = &mending.hint {
        let hint = format!("The previous attempt was discarded:\n{hint}\nTry another approach.");
        order.push_str(&format!("\n\n<hint>\n{hint}\n</hint>"));
    }
    order
}

impl Journey {
    /// Übernimmt, was das Produkt gerade meldet. Bittet der Mensch darum, beginnt
    /// die Zählung neu.
    pub fn alarmed(&mut self, faults: &[Fault], asked: bool, now: i64) {
        let groups = grouped(faults);
        self.mendings.retain(|m| {
            m.state == MendState::Open
                || now - m.at < KEEP
                || groups.iter().any(|g| key(&g[0]) == m.key())
        });
        for group in groups {
            let known = key(&group[0]);
            let Some(mending) = self.mendings.iter_mut().find(|m| m.key() == known) else {
                let begun = self.mendings.iter().filter(|m| now - m.at < DAY);
                if asked || begun.count() < PER_DAY {
                    self.mendings.push(Mending::new(group, asked, now));
                }
                continue;
            };
            // Eine neue Fassung zählt von vorn. Was erst nach der Korrektur
            // begann, hat sie nicht verhindert.
            let back =
                mending.state == MendState::Mended && group.iter().any(|f| f.first > mending.at);
            match &mending.state {
                MendState::Open => {
                    mending.faults = group;
                    mending.asked |= asked;
                }
                MendState::Mended if !back => {}
                MendState::GivenUp { .. } if !asked => {}
                _ if asked => *mending = Mending::new(group, true, now),
                _ => {
                    mending.faults = group;
                    mending.at = now;
                    mending.state = if mending.tries < MAX_TRIES {
                        MendState::Open
                    } else {
                        MendState::GivenUp {
                            reason: "Der Fehler trat nach der Korrektur wieder auf.".into(),
                        }
                    };
                }
            }
        }
    }

    /// Gäbe es nach dieser Meldung etwas zu reparieren?
    pub fn would_mend(&self, faults: &[Fault], now: i64) -> bool {
        let mut after = self.clone();
        after.alarmed(faults, false, now);
        after.next_mending().is_some()
    }

    /// Der Fehler, der als Nächstes dran ist. Von selbst nur, wenn der Mensch
    /// das für dieses Produkt eingeschaltet hat.
    pub fn next_mending(&self) -> Option<usize> {
        self.mendings
            .iter()
            .position(|m| m.state == MendState::Open && (m.asked || self.mends))
    }

    /// Hat der Mensch um eine Reparatur gebeten, die noch aussteht?
    pub fn asked_to_mend(&self) -> bool {
        !self.alarms.is_empty()
            || self
                .mendings
                .iter()
                .any(|m| m.asked && m.state == MendState::Open)
    }

    /// Wer hinter eine Korrektur zurückgeht, hat sie nicht mehr. Von selbst
    /// kommt sie dann nicht wieder.
    pub(super) fn unmend(&mut self, since: i64) {
        for mending in &mut self.mendings {
            if mending.state == MendState::Mended && mending.at > since {
                mending.state = MendState::GivenUp {
                    reason: "Der jetzige Stand ist älter als die Korrektur.".into(),
                };
            }
        }
    }

    /// Wie es um die Fehler steht, die das Produkt gerade meldet. `None`, wenn
    /// sich noch niemand darum gekümmert hat.
    pub fn mend_report(&self, faults: &[Fault]) -> Option<MendReport> {
        let mut after = self.clone();
        for alarm in std::mem::take(&mut after.alarms) {
            after.alarmed(&alarm.faults, true, alarm.at);
        }
        let groups = grouped(faults);
        let of = |g: &Vec<Fault>| after.mendings.iter().find(|m| m.key() == key(&g[0]));
        let known: Vec<&Mending> = groups.iter().filter_map(of).collect();
        let open = known
            .iter()
            .any(|m| m.state == MendState::Open && (m.asked || after.mends));
        let mended = known.iter().filter(|m| m.state == MendState::Mended);
        let last = mended.clone().map(|m| m.at).max();
        // Erst die ganze Endkontrolle macht eine Korrektur zu einer Fassung.
        let proved = self.stage == Stage::Live;
        if open || (last.is_some() && !proved) {
            let waits = !matches!(self.status, Status::Working | Status::Idle);
            return Some(MendReport::Underway { waits });
        }
        if let Some(at) = last {
            let left = groups.len() - mended.count();
            return Some(MendReport::Ready { at, left });
        }
        known.iter().find_map(|m| match &m.state {
            MendState::GivenUp { reason } => Some(MendReport::GivenUp {
                // Ein Absturz des Agenten bringt sonst sein ganzes Protokoll mit.
                reason: shorten(reason, 240),
            }),
            _ => None,
        })
    }
}
