//! Der gespeicherte Stand eines Wegs. Texte für Menschen stehen hier nur als
//! Schlüssel ([`LogKind`]) mit Einzelheit, damit die Oberfläche sie übersetzt.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::effort::Tally;
use super::picture::ProductPicture;
use super::struggle::{Struggle, Way};
use crate::harness::HarnessKind;
use crate::takeover::Found;
use crate::trial::Report;

const MAX_LOG: usize = 200;
const MAX_SAVEPOINTS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    /// Die Idee verstehen und als Produktbild beschreiben.
    Picture,
    /// Der Mensch bestätigt das Bild. Einziger geplanter Halt.
    Confirm,
    Plan,
    Build,
    /// Endkontrolle: Prüfungen, Sicherheit, Feinschliff.
    Check,
    /// Fertig und in laufender Pflege.
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaitReason {
    /// Nutzungsgrenze des Modells erreicht.
    Limit,
    /// Netz oder Dienst nicht erreichbar.
    Network,
}

/// Eine Aufgabe, an der der Agent mehrfach gescheitert ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StuckTask {
    pub id: String,
    pub title: String,
    pub reason: String,
    /// Vorschläge, wie es weitergehen könnte (ADR-0112).
    #[serde(default)]
    pub ways: Vec<Way>,
}

/// Wofür der Mensch gebraucht wird.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "need", rename_all = "kebab-case")]
pub enum Need {
    Confirm,
    Stuck {
        tasks: Vec<StuckTask>,
    },
    /// Der Agent fehlt oder ist nicht angemeldet.
    Agent {
        message: String,
    },
    /// Das eigene Budget ist aufgebraucht.
    Budget {
        message: String,
    },
    /// Neues im Projekt könnte von selbst laufen und ist nicht freigegeben.
    Trust {
        message: String,
    },
    /// In eigenen Änderungen stehen Zugangsdaten; nichts wird gesichert.
    Secrets {
        files: Vec<String>,
    },
    Problem {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Status {
    Working,
    Paused,
    /// Geht von selbst weiter, sobald `until` (Unix-Zeit) erreicht ist.
    Waiting {
        until: i64,
        reason: WaitReason,
    },
    NeedsYou {
        #[serde(flatten)]
        need: Need,
    },
    /// Nichts zu tun, die Pflege meldet sich nach Plan.
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LogKind {
    Started,
    PictureReady,
    Confirmed,
    Planned,
    WishPlanned,
    /// Angeheftete Wünsche aus der Vorschau (ADR-0071). Einzelheit: der Wunsch.
    MarksPlanned,
    /// Der Mensch hat einen Text oder das Aussehen selbst geändert.
    Edited,
    TaskDone,
    TaskRetry,
    /// In kleinere Teile zerlegt. Einzelheit: die Aufgabe.
    TaskSplit,
    /// Ein anderer Agent übernimmt. Einzelheit: sein Name.
    HelperTook,
    /// Der andere Agent ist gerade nicht zu gebrauchen. Einzelheit: sein Name.
    HelperAway,
    TaskStuck,
    TaskSkipped,
    Polishing,
    Repaired,
    Finished,
    CareUpdated,
    CareOk,
    CareSkipped,
    /// Bleibt vorerst offen, weil es noch keine Lösung gibt.
    OpenIssue,
    /// Diese Dateien ließen sich nicht auf Sicherheitslücken prüfen.
    Unchecked,
    Waiting,
    Paused,
    Restored,
    /// Nur die Daten kamen aus einer Kopie zurück.
    DataRestored,
    OwnChangesSaved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub at: i64,
    pub kind: LogKind,
    #[serde(default)]
    pub detail: String,
}

/// Ein geprüfter Stand, zu dem man jederzeit zurückkann.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Savepoint {
    pub commit: String,
    pub label: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub id: String,
    pub title: String,
}

/// Was der Mensch am Anfang angibt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewJourney {
    pub project: PathBuf,
    pub name: String,
    pub idea: String,
    pub harness: HarnessKind,
    /// Sprache der Oberfläche (`de` oder `en`).
    pub language: String,
    /// Ohne Halt beim Produktbild gleich weiterbauen.
    #[serde(default)]
    pub trust: bool,
    /// Zustimmung zu Prüfungen im Hintergrund bei der Agenten-Einrichtung.
    #[serde(default)]
    pub hooks: bool,
    /// Dieser Agent darf übernehmen, wenn der eigene an einem Schritt scheitert.
    #[serde(default)]
    pub helper: Option<HarnessKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journey {
    pub project: PathBuf,
    pub name: String,
    pub idea: String,
    pub harness: HarnessKind,
    pub language: String,
    #[serde(default)]
    pub trust: bool,
    #[serde(default)]
    pub hooks: bool,
    /// Dieser Agent darf ohne Nachfrage übernehmen, wenn der eigene an einem
    /// Schritt scheitert (ADR-0112). Der Mensch kann ihn jederzeit ändern.
    #[serde(default)]
    pub helper: Option<HarnessKind>,
    /// Der Branch, auf dem nur Geprüftes landet.
    pub base: String,
    pub stage: Stage,
    pub status: Status,
    #[serde(default)]
    pub picture: Option<ProductPicture>,
    /// Wünsche, die noch eingeplant werden.
    #[serde(default)]
    pub wishes: Vec<String>,
    /// Eingang für neue Wünsche. Nur die Befehle schreiben hier hinein, der
    /// laufende Weg leert ihn beim Speichern (siehe [`super::JourneyStore::sync`]).
    #[serde(default)]
    pub inbox: Vec<String>,
    /// Aufgaben, die haken, und was schon versucht wurde.
    #[serde(default)]
    pub struggles: BTreeMap<String, Struggle>,
    /// Woran Nachbesserungen der Endkontrolle scheiterten. Bei Wegen aus der Zeit
    /// vor ADR-0112 auch Hinweise zu Aufgaben.
    #[serde(default)]
    pub hints: BTreeMap<String, String>,
    /// Wartezeiten in Folge, bestimmt den Abstand bis zum nächsten Versuch.
    #[serde(default)]
    pub waits: u32,
    /// Fehlschläge des aktuellen Schritts (außer einzelner Aufgaben).
    #[serde(default)]
    pub failures: u32,
    #[serde(default)]
    pub repairs: u32,
    /// Nachbesserungen an der Bedienbarkeit seit der letzten Änderung.
    #[serde(default)]
    pub smoothings: u32,
    /// Der Feinschliff für diese Fassung ist gelaufen.
    #[serde(default)]
    pub polished: bool,
    /// Die erste Fassung war schon einmal fertig.
    #[serde(default)]
    pub released: bool,
    /// Offene Punkte, die der Agent nicht beheben konnte.
    #[serde(default)]
    pub known: Vec<String>,
    /// Der letzte Probelauf im Browser (ADR-0063).
    #[serde(default)]
    pub trial: Option<Report>,
    #[serde(default)]
    pub last_care: i64,
    /// Neuester Eintrag zuerst.
    #[serde(default)]
    pub log: Vec<LogEntry>,
    #[serde(default)]
    pub savepoints: Vec<Savepoint>,
    /// Fehlt bei Wegen aus der Zeit vor ADR-0111, von ihnen ist zu wenig bekannt.
    #[serde(default)]
    pub tally: Option<Tally>,
    /// Woanders begonnen und hierher übernommen (ADR-0127).
    #[serde(default)]
    pub taken: Option<Found>,
    pub created: i64,
}

impl Journey {
    pub fn new(new: NewJourney, base: &str, now: i64) -> Self {
        let mut journey = Self {
            project: new.project,
            name: new.name.trim().to_string(),
            idea: new.idea.trim().to_string(),
            harness: new.harness,
            language: new.language,
            trust: new.trust,
            hooks: new.hooks,
            helper: new.helper,
            base: base.to_string(),
            stage: Stage::Picture,
            status: Status::Working,
            picture: None,
            wishes: Vec::new(),
            inbox: Vec::new(),
            struggles: BTreeMap::new(),
            hints: BTreeMap::new(),
            waits: 0,
            failures: 0,
            repairs: 0,
            smoothings: 0,
            polished: false,
            released: false,
            known: Vec::new(),
            trial: None,
            last_care: 0,
            log: Vec::new(),
            savepoints: Vec::new(),
            tally: Some(Tally::default()),
            taken: None,
            created: now,
        };
        journey.note(now, LogKind::Started, "");
        journey
    }

    /// Der Weg für etwas, das es schon gibt. Was der Mensch dazu schreibt, ist
    /// der erste Wunsch.
    pub fn take_over(new: NewJourney, found: Found, base: &str, now: i64) -> Self {
        let mut journey = Self::new(new, base, now);
        let wish = std::mem::take(&mut journey.idea);
        journey.wishes.extend(Some(wish).filter(|w| !w.is_empty()));
        // Dauer und Kosten einer ersten Fassung sagen hier nichts.
        journey.tally = None;
        journey.taken = Some(found);
        journey
    }

    /// Übernommen und noch nicht ein Mal durch die Endkontrolle. Bis dahin
    /// warten Wünsche: Sonst wäre unklar, was vorher schon nicht ging.
    pub fn arriving(&self) -> bool {
        self.taken.is_some() && !self.released
    }

    pub fn note(&mut self, now: i64, kind: LogKind, detail: impl Into<String>) {
        let detail = detail.into();
        self.log.insert(
            0,
            LogEntry {
                at: now,
                kind,
                detail,
            },
        );
        self.log.truncate(MAX_LOG);
    }

    pub fn savepoint(&mut self, now: i64, commit: &str, label: &str) {
        if self.savepoints.first().is_some_and(|s| s.commit == commit) {
            return;
        }
        self.savepoints.insert(
            0,
            Savepoint {
                commit: commit.to_string(),
                label: label.to_string(),
                at: now,
            },
        );
        self.savepoints.truncate(MAX_SAVEPOINTS);
    }

    pub fn needs(&self) -> Option<&Need> {
        match &self.status {
            Status::NeedsYou { need } => Some(need),
            _ => None,
        }
    }

    /// Das Bild ist bestätigt, ab jetzt geht es ohne Halt weiter. Was es schon
    /// gibt, wird nicht geplant, sondern geprüft.
    pub fn confirm(&mut self, picture: ProductPicture, now: i64) {
        self.picture = Some(picture);
        self.stage = if self.arriving() {
            self.polished = true;
            Stage::Check
        } else {
            Stage::Plan
        };
        self.status = Status::Working;
        self.note(now, LogKind::Confirmed, "");
    }

    /// Etwas am Bild stimmt nicht: mit dem Hinweis neu beschreiben.
    pub fn revise(&mut self, text: &str) {
        self.idea = format!("{}\n\n{}", self.idea, text.trim());
        self.stage = Stage::Picture;
        self.status = Status::Working;
    }

    /// Gescheiterte Aufgaben mit frischen Versuchen erneut angehen. `ways` nennt
    /// je Aufgabe die Nummer des gewählten Vorschlags, für die übrigen gilt der
    /// Tipp. `by` lässt einen anderen Agenten übernehmen.
    pub fn retry(
        &mut self,
        ids: &[String],
        tip: &str,
        ways: &BTreeMap<String, usize>,
        by: Option<HarnessKind>,
    ) {
        let by = by.filter(|kind| *kind != self.harness);
        for id in ids {
            let struggle = self.struggles.entry(id.clone()).or_default();
            let way = ways.get(id).and_then(|nr| struggle.ways.get(*nr)).cloned();
            match way {
                Some(way) => struggle.again(&format!("{}\n{}", way.title, way.order), by),
                None => struggle.again(tip, by),
            }
        }
        self.resume();
    }

    pub fn resume(&mut self) {
        self.status = Status::Working;
        self.failures = 0;
        self.repairs = 0;
        self.smoothings = 0;
        self.waits = 0;
    }

    /// Das fertige Produkt noch einmal prüfen und vorführen. `false`, wenn es
    /// noch nicht so weit ist.
    pub fn show_again(&mut self) -> bool {
        let ready = self.stage == Stage::Live && self.status == Status::Idle;
        if ready {
            self.stage = Stage::Check;
            // Wer selbst darum bittet, bekommt auch offene Klickwege neu.
            if let Some(trial) = &mut self.trial {
                trial.commit.clear();
            }
            self.resume();
        }
        ready
    }

    /// Worum es insgesamt geht, für jeden Auftrag an den Agenten.
    pub fn goal(&self) -> String {
        match (&self.picture, &self.taken) {
            (Some(picture), Some(found)) => {
                format!("{}\n{}\n", picture.brief(&self.idea, true), found.brief())
            }
            (Some(picture), None) => picture.brief(&self.idea, false),
            (None, _) => self.idea.clone(),
        }
    }
}
