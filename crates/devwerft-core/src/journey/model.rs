//! Der gespeicherte Stand eines Wegs. Texte für Menschen stehen hier nur als
//! Schlüssel ([`LogKind`]) mit Einzelheit, damit die Oberfläche sie übersetzt.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::cover::Away;
use super::effort::Tally;
use super::hours::Hours;
use super::mending::{Alarm, Mending};
use super::overhaul::Overhaul;
use super::picture::ProductPicture;
use super::report::{CareReport, Round};
use super::struggle::{Struggle, Way};
use super::taste::Liking;
use super::thrift::Thrift;
use crate::harness::HarnessKind;
use crate::takeover::Found;
use crate::trial::Report;

pub(crate) const MAX_LOG: usize = 200;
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
    /// Für eine bestimmte Zeit vorgemerkt (ADR-0149).
    Tonight,
    /// Außerhalb der festen Arbeitszeiten.
    Hours,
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
    /// Das Produkt braucht Zugangsschlüssel (ADR-0129). Einzelheiten kennt
    /// [`super::KeyStore`].
    Keys {
        services: Vec<String>,
    },
    /// Zur vorgemerkten Zeit schlief der Rechner oder DEVwerft war aus (ADR-0149).
    Overslept,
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
    /// Als Kopie entstanden (ADR-0145). Einzelheit: der Name des Originals.
    Copied,
    PictureReady,
    Confirmed,
    Planned,
    WishPlanned,
    /// Angeheftete Wünsche aus der Vorschau (ADR-0071). Einzelheit: der Wunsch.
    MarksPlanned,
    /// Der Mensch hat einen Text oder das Aussehen selbst geändert.
    Edited,
    /// Eine Funktion läuft auf Wunsch anders als bisher, ihr aufgehobener
    /// Klickweg gilt neu (ADR-0125). Einzelheit: Funktion und Wunsch.
    RouteChanged,
    TaskDone,
    /// Die Aufgabe davor hat ein kleineres Modell gebaut (ADR-0137). Einzelheit:
    /// sein Name.
    LightDone,
    /// Das kleinere Modell kam nicht hin, das starke hat übernommen.
    LightRaised,
    TaskRetry,
    /// In kleinere Teile zerlegt. Einzelheit: die Aufgabe.
    TaskSplit,
    /// Ein anderer Agent übernimmt. Einzelheit: sein Name.
    HelperTook,
    /// Der andere Agent ist gerade nicht zu gebrauchen. Einzelheit: sein Name.
    HelperAway,
    /// Ein anderer Agent springt für den ausgeschöpften ein. Einzelheit: sein Name.
    CoverTook,
    /// Auch er kann gerade nicht. Einzelheit: sein Name.
    CoverAway,
    /// Der eigene Agent ist wieder an der Reihe.
    CoverEnded,
    TaskStuck,
    TaskSkipped,
    Polishing,
    Repaired,
    /// Ein Fehler aus dem Betrieb ist behoben (ADR-0150). Einzelheit: der Fehler.
    FaultMended,
    /// Er ließ sich nicht beheben.
    FaultGivenUp,
    Finished,
    /// Die Startseite sieht seitdem deutlich anders aus (ADR-0138).
    LookChanged,
    CareUpdated,
    CareOk,
    CareSkipped,
    /// Bleibt vorerst offen, weil es noch keine Lösung gibt.
    OpenIssue,
    /// Diese Dateien ließen sich nicht auf Sicherheitslücken prüfen.
    Unchecked,
    /// Nachgesehen, aber nicht alles ist in Ordnung. Einzelheit: was offen ist.
    CareOpen,
    /// Eine große Umstellung steht zur Wahl (ADR-0141). Einzelheit: Baustein und
    /// Versionen.
    OverhaulOffered,
    /// Umgestellt und übernommen. Einzelheit wie oben.
    Overhauled,
    /// Nicht gelungen, das Produkt ist wie zuvor. Einzelheit wie oben.
    OverhaulFailed,
    Waiting,
    /// Der vorgemerkte Bau begann nicht.
    Overslept,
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
    /// So nennt der Mensch diesen Stand (ADR-0130).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Gemerkt: bleibt beim Aufräumen erhalten.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
    /// Die Datenkopie, die mit diesem Stand gemerkt ist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// Commits, unter denen derselbe Stand früher lief: Aufgehobene Klickwege
    /// (ADR-0125) hängen ihm einen Commit an, Name und Stern bleiben (ADR-0130).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub earlier: Vec<String>,
}

impl Savepoint {
    /// Der Stand zu `commit`, auch wenn er inzwischen bei einem neuen steht.
    pub(super) fn find(states: &[Self], commit: &str) -> Option<usize> {
        let now = states.iter().position(|s| s.commit == commit);
        now.or_else(|| {
            let was = |s: &Self| s.earlier.iter().any(|c| c == commit);
            states.iter().position(was)
        })
    }

    /// Derselbe Stand steht jetzt bei einem neuen Commit.
    pub(super) fn moved(&mut self, commit: String) {
        if self.commit != commit {
            self.earlier.retain(|c| *c != commit);
            let before = std::mem::replace(&mut self.commit, commit);
            self.earlier.push(before);
        }
    }

    pub fn shown(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.label)
    }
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
    /// Dieser Agent darf übernehmen, wenn der eigene an einem Schritt scheitert
    /// oder an seiner Nutzungsgrenze steht.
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
    /// Schritt scheitert (ADR-0112) oder an seiner Nutzungsgrenze steht
    /// (ADR-0120). Der Mensch kann ihn jederzeit ändern.
    #[serde(default)]
    pub helper: Option<HarnessKind>,
    /// Dieser Agent macht den laufenden Schritt anstelle des eigenen.
    #[serde(default)]
    pub cover: Option<HarnessKind>,
    /// Wer gerade nicht arbeiten kann.
    #[serde(default)]
    pub away: BTreeMap<HarnessKind, Away>,
    /// Nur in dieser Zeit wird von selbst gearbeitet (ADR-0149). Der Mensch kann
    /// sie jederzeit ändern.
    #[serde(default)]
    pub hours: Option<Hours>,
    /// Der Mensch ließ außerhalb der Arbeitszeiten weiterbauen. Gilt, bis sie
    /// wieder beginnen.
    #[serde(default)]
    pub overtime: bool,
    /// Ob einfache Schritte ein kleineres Modell macht (ADR-0137). Der Mensch
    /// kann das jederzeit ändern.
    #[serde(default)]
    pub thrift: Thrift,
    /// Fehler im Betrieb ohne Nachfrage reparieren (ADR-0150). Kostet Kontingent,
    /// deshalb ab Werk aus. Der Mensch kann das jederzeit ändern.
    #[serde(default)]
    pub mends: bool,
    /// Der Branch, auf dem nur Geprüftes landet.
    pub base: String,
    pub stage: Stage,
    pub status: Status,
    #[serde(default)]
    pub picture: Option<ProductPicture>,
    /// Vorlieben des Menschen, die für dieses Produkt gelten (ADR-0146).
    #[serde(default)]
    pub taste: Vec<Liking>,
    /// Wünsche, die noch eingeplant werden.
    #[serde(default)]
    pub wishes: Vec<String>,
    /// Eingang für neue Wünsche. Nur die Befehle schreiben hier hinein, der
    /// laufende Weg leert ihn beim Speichern (siehe [`super::JourneyStore::sync`]).
    #[serde(default)]
    pub inbox: Vec<String>,
    /// Eingang für Bitten um eine Reparatur, sonst wie [`Self::inbox`].
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    /// Fehler aus dem Betrieb und was daraus wurde.
    #[serde(default)]
    pub mendings: Vec<Mending>,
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
    /// Der Bericht zur letzten Prüfung (ADR-0128).
    #[serde(default)]
    pub care: Option<CareReport>,
    /// Was bis zum nächsten Bericht zusammenkommt.
    #[serde(default)]
    pub round: Round,
    /// Umstellungen auf neue Hauptversionen (ADR-0141).
    #[serde(default)]
    pub overhaul: Overhaul,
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
            cover: None,
            away: BTreeMap::new(),
            hours: None,
            overtime: false,
            thrift: Thrift::default(),
            mends: false,
            base: base.to_string(),
            stage: Stage::Picture,
            status: Status::Working,
            picture: None,
            taste: Vec::new(),
            wishes: Vec::new(),
            inbox: Vec::new(),
            alarms: Vec::new(),
            mendings: Vec::new(),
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
            care: None,
            round: Round::default(),
            overhaul: Overhaul::default(),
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
        // Führte ein Rückweg zu genau diesem Commit, rückt der Eintrag nach vorn.
        let known = self.savepoints.iter().position(|s| s.commit == commit);
        let mut state = match known {
            Some(nr) => self.savepoints.remove(nr),
            None => Savepoint {
                commit: commit.to_string(),
                label: label.to_string(),
                at: now,
                name: None,
                starred: false,
                copy: None,
                earlier: Vec::new(),
            },
        };
        state.at = now;
        self.savepoints.insert(0, state);
        let mut room = MAX_SAVEPOINTS;
        self.savepoints.retain(|s| {
            let stays = s.starred || room > 0;
            if !s.starred {
                room = room.saturating_sub(1);
            }
            stays
        });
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
        // Der Mensch weiß es besser: Das Kontingent kann schon wieder da sein.
        self.away.clear();
        self.cover = None;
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
            self.resume_now();
        }
        ready
    }

    /// Worum es insgesamt geht, für jeden Auftrag an den Agenten.
    pub fn goal(&self) -> String {
        let goal = match (&self.picture, &self.taken) {
            (Some(picture), Some(found)) => {
                format!("{}\n{}\n", picture.brief(&self.idea, true), found.brief())
            }
            (Some(picture), None) => picture.brief(&self.idea, false),
            (None, _) => self.idea.clone(),
        };
        goal + &self.standing()
    }
}
