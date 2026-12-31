//! Entscheidet, was als Nächstes passiert. Kennt weder Agent noch Git, nur die
//! Mannschaft ([`Crew`]), und lässt sich deshalb vollständig ohne echte
//! Werkzeuge testen.

use std::sync::atomic::{AtomicBool, Ordering};

use super::effort::{Effort, Estimate};
use super::mending::{MAX_TRIES, MendState, Mending};
use super::model::{Journey, LogKind, Need, Stage, Status, StuckTask, TaskRef, WaitReason};
use super::picture::ProductPicture;
use super::report::{CareReport, Facts};
use super::struggle::{Move, Struggle, Way, plain_ways};
use super::trouble::Trouble;
use super::workshop::Built;
use crate::ciwatch::FailedCheck;
use crate::harness::HarnessKind;
use crate::preview::split;
use crate::takeover::Found;
use crate::trial::Report;
use crate::upgrade::Jump;
use crate::uptime::split_reports;

/// So oft wird eine Aufgabe versucht, bevor der Mensch gefragt wird. Andere
/// Aufgaben laufen solange weiter.
pub const MAX_ATTEMPTS: u32 = 3;
/// Abstand der selbstständigen Pflege.
pub const CARE_EVERY: i64 = 24 * 60 * 60;
/// So bald nach einer Pflege lohnt sich keine weitere.
const CARE_PAUSE: i64 = 60 * 60;
/// Ab so vielen neuen Aufgaben lohnt sich ein weiterer Feinschliff.
const POLISH_FROM: usize = 3;
/// So oft wird die Bedienbarkeit nachgebessert. Danach steht offen da, was fehlt.
const MAX_SMOOTHINGS: u32 = 2;
/// Schlüssel für den Hinweis aus einem verworfenen Versuch.
const SMOOTHING: &str = "bedienbarkeit";
/// Schlüssel für den Grund, an dem die letzte Reparatur scheiterte.
const REPAIRING: &str = "endkontrolle";
const NETWORK_WAITS: [i64; 4] = [1, 5, 15, 30];

/// Wer die Arbeit macht. Jede Methode lässt bei einem Fehler den Hauptstand
/// unberührt. Steht in [`Journey::cover`] eine Vertretung, arbeitet sie anstelle
/// des eigenen Agenten.
pub trait Crew {
    /// Darf gerade gearbeitet werden (Budget)?
    fn allowance(&mut self) -> Result<(), Trouble>;
    /// Bringt das Projekt auf den Hauptstand, Angefangenes bleibt gesichert.
    /// `true`, wenn dabei eigene Änderungen des Menschen gesichert wurden.
    fn settle(&mut self, journey: &Journey) -> Result<bool, Trouble>;
    fn picture(&mut self, journey: &Journey) -> Result<ProductPicture, Trouble>;
    /// Plant das Produkt oder einen Wunsch ein, gibt die Zahl der Aufgaben zurück.
    fn plan(&mut self, journey: &Journey, wish: Option<&str>) -> Result<usize, Trouble>;
    fn next_task(&mut self) -> Result<Option<TaskRef>, Trouble>;
    /// Baut, prüft und übernimmt eine Aufgabe. Mit `by` arbeitet daran ein
    /// anderer Agent als der des Produkts.
    fn build(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        hint: Option<&str>,
        by: Option<HarnessKind>,
    ) -> Result<Built, Trouble>;
    /// Sucht die Ursache, warum die Versuche `tried` scheiterten, ohne etwas zu
    /// ändern. Ergebnis: Ursache und ein anderer Ansatz.
    fn diagnose(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<String, Trouble>;
    /// Zerlegt eine Aufgabe im Plan und nennt die Teile. Leer, wenn das nicht geht.
    fn split(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<Vec<String>, Trouble>;
    /// Vorschläge für den Menschen, wie es weitergehen könnte.
    fn advise(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<Vec<Way>, Trouble>;
    /// Stellt eine gescheiterte Aufgabe zurück.
    fn park(&mut self, task: &TaskRef, reason: &str) -> Result<(), Trouble>;
    fn parked(&mut self) -> Result<Vec<StuckTask>, Trouble>;
    /// Endkontrolle des ganzen Produkts.
    fn inspect(&mut self, journey: &Journey) -> Result<Inspection, Trouble>;
    fn repair(&mut self, journey: &Journey, problems: &[FailedCheck]) -> Result<Built, Trouble>;
    /// Behebt Hürden bei der Bedienung in einem kleinen, eigenen Auftrag. Bricht
    /// dabei eine Funktion, wird der Versuch verworfen (ADR-0072).
    fn smooth(
        &mut self,
        journey: &Journey,
        barriers: &[FailedCheck],
        hint: Option<&str>,
    ) -> Result<Built, Trouble>;
    /// Sucht nach Schwächen und plant ihre Behebung ein.
    fn polish(&mut self, journey: &Journey) -> Result<usize, Trouble>;
    /// Aktualisiert Bausteine, `None` wenn alles aktuell ist.
    fn update(&mut self, journey: &Journey) -> Result<Option<Built>, Trouble>;
    /// Neue Hauptversionen, auf die sich das Produkt umstellen ließe (ADR-0141).
    fn majors(&mut self, _journey: &Journey) -> Vec<Jump> {
        Vec::new()
    }
    /// Stellt in einer Kopie um und übernimmt das Ergebnis nur, wenn dort alle
    /// aufgehobenen Klickwege klappen.
    fn overhaul(&mut self, _journey: &Journey, _jump: &Jump) -> Result<Built, Trouble> {
        Err(Trouble::Failed(
            "Hier lässt sich das Produkt nicht in einer Kopie umstellen.".into(),
        ))
    }

    /// Wie weit eine unterbrochene Umstellung schon war. Mehr ist weiter.
    fn overhaul_reached(&mut self, _jump: &Jump) -> usize {
        0
    }
    /// Dienste, deren Zugangsschlüssel der Mensch noch nicht eingetragen oder
    /// aufgeschoben hat (ADR-0129).
    fn open_keys(&mut self, _journey: &Journey) -> Vec<String> {
        Vec::new()
    }
    /// Schätzt den Bau, samt eingestelltem Modell (ADR-0111).
    fn forecast(&mut self, _journey: &Journey) -> Option<Estimate> {
        None
    }
    /// Sieht bei etwas Übernommenem nach, woran es noch hängt (ADR-0127).
    fn survey(&mut self, _journey: &Journey) -> Option<Found> {
        None
    }
    /// Stellt einen Fehler aus dem Betrieb mit einem Test nach und behebt ihn
    /// (ADR-0150). Ohne scheiternden Test zählt es nicht als behoben.
    fn mend_fault(&mut self, journey: &Journey, mending: &Mending) -> Result<Built, Trouble>;
    /// Bisherige Kosten in Cent, falls der Agent welche meldet.
    fn spent(&mut self, _journey: &Journey) -> Option<u64> {
        None
    }
}

/// Ergebnis der Endkontrolle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inspection {
    /// Leer heißt: nichts zu beanstanden.
    pub problems: Vec<Problem>,
    /// Hürden bei der Bedienung. Sie halten nie auf und kommen erst dran, wenn
    /// sonst alles klappt.
    pub barriers: Vec<FailedCheck>,
    /// Dateien, deren Bausteine sich nicht auf Sicherheitslücken prüfen ließen.
    pub unchecked: Vec<String>,
    /// Der Probelauf im Browser, falls es so weit kam.
    pub trial: Option<Report>,
    /// Für den Pflegebericht (ADR-0128).
    pub facts: Facts,
    /// Klickwege, die sich auf Wunsch geändert haben: Funktion und Wunsch.
    pub rerouted: Vec<String>,
    /// Der letzte geprüfte Stand samt neu aufgehobenen Klickwegen (ADR-0125).
    pub recorded: Option<String>,
}

/// Was die Endkontrolle beanstandet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub check: FailedCheck,
    /// Hält das Produkt auf. Eine Schwachstelle in einem fremden Baustein, die
    /// sich noch nicht beheben lässt, tut das nicht; sie wird offen genannt.
    pub blocking: bool,
}

impl Problem {
    pub fn blocking(name: impl Into<String>, excerpt: impl Into<String>) -> Self {
        Self {
            check: FailedCheck {
                name: name.into(),
                excerpt: Some(excerpt.into()),
                own: true,
                ..Default::default()
            },
            blocking: true,
        }
    }
}

enum Next {
    Continue,
    Stop,
}

pub fn care_due(journey: &Journey, now: i64) -> bool {
    journey.stage == Stage::Live && now - journey.last_care >= CARE_EVERY
}

impl Journey {
    /// Im Netz fiel eine Lücke auf (ADR-0162): Die tägliche Pflege kommt gleich
    /// dran, außer sie war gerade erst.
    pub fn hasten_care(&mut self, now: i64) {
        if now - self.last_care >= CARE_PAUSE {
            self.last_care = self.last_care.min(now - CARE_EVERY);
        }
    }

    /// Der Mensch will die Pflege sofort. `false`, wenn das Produkt nicht ruht.
    pub fn care_now(&mut self, now: i64) -> bool {
        let ready = open_for_ideas(self);
        if ready {
            self.last_care = self.last_care.min(now - CARE_EVERY);
            self.resume_now();
        }
        ready
    }
}

/// Soll der Hintergrund diesen Weg jetzt starten?
pub fn should_run(journey: &Journey, now: i64) -> bool {
    match &journey.status {
        Status::Working => true,
        Status::Waiting { until, .. } => *until <= now,
        Status::Idle => {
            ((care_due(journey, now) || journey.next_mending().is_some())
                && journey.off_duty(now).is_none())
                || !journey.alarms.is_empty()
                || !journey.wishes.is_empty()
                || !journey.inbox.is_empty()
                || journey.overhaul.wanted.is_some()
        }
        Status::Paused | Status::NeedsYou { .. } => false,
    }
}

/// Darf nebenher ein Agent von selbst nach Ideen suchen? Erst, wenn das
/// Produkt fertig ist und nichts ansteht: Angehalten heißt angehalten, und im
/// Bau plant der Weg selbst.
pub fn open_for_ideas(journey: &Journey) -> bool {
    journey.stage == Stage::Live && journey.status == Status::Idle
}

/// Arbeitet, bis das Produkt fertig ist, der Mensch gebraucht wird oder
/// jemand anhält. `sync` speichert den Stand und holt neue Wünsche.
pub fn drive(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    cancel: &AtomicBool,
    clock: &dyn Fn() -> i64,
    sync: &mut dyn FnMut(&mut Journey),
) {
    journey.status = Status::Working;
    // Was eine Vertretung hinderte, kann der Mensch inzwischen gelöst haben.
    journey.away.retain(|_, away| away.reason.is_none());
    loop {
        sync(journey);
        // Erst nach dem Speichern: Dabei kommt eine geänderte Erlaubnis an.
        while journey.relieve(clock()) {
            sync(journey);
        }
        let began = clock();
        let (stage, steps) = (journey.stage, journey.steps());
        let paid = match stage {
            Stage::Picture => crew.spent(journey),
            _ => None,
        };
        let result = if cancel.load(Ordering::Relaxed) {
            Err(Trouble::Cancelled)
        } else {
            step(journey, crew, clock)
        };
        if journey.worked(clock() - began) {
            let cents = crew.spent(journey);
            journey.close_tally(cents);
        }
        if result.is_ok() {
            journey.proved(clock());
            if stage == Stage::Picture {
                let cents = crew
                    .spent(journey)
                    .map(|c| c.saturating_sub(paid.unwrap_or(0)));
                journey.probed(clock() - began, cents);
            }
            if journey.steps() > steps {
                let cents = crew.spent(journey);
                journey.reached(cents);
            }
        }
        match result {
            Ok(Next::Continue) => {
                journey.waits = 0;
                continue;
            }
            Ok(Next::Stop) => {
                journey.waits = 0;
            }
            Err(trouble) => {
                if !halt(journey, crew, trouble, clock()) {
                    continue;
                }
            }
        }
        sync(journey);
        // Ein Wunsch, der genau beim Fertigwerden kam, geht gleich weiter, ebenso
        // ein weiterer Fehler aus dem Betrieb und eine Umstellung, auf die sich der
        // Mensch schon eingelassen hat.
        let more = !journey.wishes.is_empty()
            || journey.overhaul.wanted.is_some()
            || (journey.next_mending().is_some() && journey.off_duty(clock()).is_none());
        if journey.status == Status::Idle && more {
            journey.status = Status::Working;
            continue;
        }
        return;
    }
}

/// Ordnet eine Störung ein. `false` heißt: gleich noch einmal versuchen.
fn halt(journey: &mut Journey, crew: &mut dyn Crew, trouble: Trouble, now: i64) -> bool {
    let need = |need| Status::NeedsYou { need };
    // Aufräumen, damit das Projekt auch im Stillstand auf dem geprüften Stand
    // steht. Klappt das nicht, holt es der nächste Start nach.
    match &trouble {
        Trouble::Secrets(_) | Trouble::Failed(_) => {}
        _ => {
            let _ = crew.settle(journey);
        }
    }
    match trouble {
        Trouble::Cancelled => {
            journey.status = Status::Paused;
            journey.note(now, LogKind::Paused, "");
        }
        Trouble::Limit(message) => {
            let worker = journey.cover.unwrap_or(journey.harness);
            journey.exhausted(worker, &message, now);
            return relay(journey, message, now);
        }
        // Eine Vertretung ist nur eine Hilfe. Fehlt ihre Anmeldung, wartet der
        // Weg auf den eigenen Agenten, statt den Menschen zu fragen.
        Trouble::Agent(message) if journey.cover.is_some() => {
            if let Some(cover) = journey.cover {
                journey.unfit(cover, message.clone(), now);
            }
            return relay(journey, message, now);
        }
        Trouble::Network(message) => {
            if journey.waits == 0 {
                journey.note(now, LogKind::Waiting, message);
            }
            let minutes = NETWORK_WAITS[(journey.waits as usize).min(NETWORK_WAITS.len() - 1)];
            journey.waits += 1;
            journey.status = Status::Waiting {
                until: now + minutes * 60,
                reason: WaitReason::Network,
            };
        }
        Trouble::Agent(message) => journey.status = need(Need::Agent { message }),
        Trouble::Budget(message) => journey.status = need(Need::Budget { message }),
        Trouble::Untrusted(message) => journey.status = need(Need::Trust { message }),
        Trouble::Secrets(files) => journey.status = need(Need::Secrets { files }),
        Trouble::Failed(message) => {
            journey.failures += 1;
            if journey.failures < MAX_ATTEMPTS {
                return false;
            }
            journey.status = need(Need::Problem { message });
        }
    }
    true
}

/// Wer gerade arbeitete, kann nicht mehr. `false`, wenn gleich jemand anders
/// weitermacht.
fn relay(journey: &mut Journey, message: String, now: i64) -> bool {
    if let Some(cover) = journey.cover {
        journey.note(now, LogKind::CoverAway, cover.label());
    }
    if journey.next_worker(now).is_some() {
        return false;
    }
    if journey.waits == 0 {
        journey.note(now, LogKind::Waiting, message);
    }
    journey.waits += 1;
    journey.rest(now);
    true
}

fn step(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    clock: &dyn Fn() -> i64,
) -> Result<Next, Trouble> {
    if journey.stage == Stage::Confirm {
        journey.status = Status::NeedsYou {
            need: Need::Confirm,
        };
        return Ok(Next::Stop);
    }
    // Das Bild malt DEVwerft sofort, darauf wartet der Mensch.
    if journey.stage != Stage::Picture {
        journey.clock_in(clock());
        if let Some(until) = journey.off_duty(clock()) {
            let only_care = journey.stage == Stage::Live
                && journey.wishes.is_empty()
                && journey.overhaul.wanted.is_none();
            journey.status = if only_care {
                Status::Idle
            } else {
                Status::Waiting {
                    until,
                    reason: WaitReason::Hours,
                }
            };
            return Ok(Next::Stop);
        }
    }
    // Etwa nach einem Neustart: Vor der genannten Zeit wird nicht probiert.
    if journey.next_worker(clock()).is_none() {
        journey.rest(clock());
        return Ok(Next::Stop);
    }
    crew.allowance()?;
    if crew.settle(journey)? {
        journey.note(clock(), LogKind::OwnChangesSaved, "");
    }

    // Wünsche gehen vor, sobald die erste Planung steht.
    if matches!(journey.stage, Stage::Build | Stage::Check | Stage::Live)
        && !journey.arriving()
        && let Some(wish) = journey.wishes.first().cloned()
    {
        let tasks = crew.plan(journey, Some(&wish))?;
        journey.wishes.remove(0);
        if let Some(tally) = &mut journey.tally
            && !journey.released
        {
            tally.wishes += 1;
        }
        journey.failures = 0;
        journey.stage = Stage::Build;
        journey.polished = journey.polished && tasks < POLISH_FROM;
        // Angaben für den Agenten gehören nicht in den Verlauf. Und was an einer
        // markierten Stelle anders aussieht, ist keine neue Funktion für den
        // Probelauf. Dasselbe gilt für Rückmeldungen (ADR-0154), deren Text auch
        // sonst nirgends als Wort des Menschen gelten darf.
        let (text, marks) = split(&wish);
        let (text, reports) = split_reports(text);
        let kind = if marks.or(reports).is_some() {
            LogKind::MarksPlanned
        } else {
            LogKind::WishPlanned
        };
        journey.note(clock(), kind, text);
        return Ok(Next::Continue);
    }

    match journey.stage {
        Stage::Confirm => unreachable!("oben behandelt"),
        Stage::Picture => {
            let picture = crew.picture(journey)?;
            journey.failures = 0;
            journey.note(clock(), LogKind::PictureReady, picture.title.clone());
            if journey.trust {
                journey.confirm(picture, clock());
            } else {
                journey.picture = Some(picture);
                journey.stage = Stage::Confirm;
            }
        }
        Stage::Plan => {
            let forecast = crew.forecast(journey);
            journey.expect(forecast);
            let tasks = crew.plan(journey, None)?;
            journey.failures = 0;
            journey.stage = Stage::Build;
            journey.note(clock(), LogKind::Planned, tasks.to_string());
        }
        Stage::Build => return build(journey, crew, clock),
        Stage::Check => return check(journey, crew, clock),
        Stage::Live if journey.overhaul.wanted.is_some() => {
            return overhaul(journey, crew, clock);
        }
        Stage::Live => {
            if let Some(nr) = journey.next_mending() {
                return mend(journey, crew, clock, nr);
            }
            if !care_due(journey, clock()) {
                journey.status = Status::Idle;
                return Ok(Next::Stop);
            }
            let updated = crew.update(journey);
            journey.round.left_out = None;
            match updated {
                Ok(Some(built)) => {
                    let now = clock();
                    journey.savepoint(now, &built.commit, &built.summary);
                    journey.note(now, LogKind::CareUpdated, built.summary);
                }
                Ok(None) => {}
                // Ein Update, das etwas kaputt macht, wird nicht übernommen.
                Err(Trouble::Failed(reason)) => {
                    journey.round.left_out = Some(reason.clone());
                    journey.note(clock(), LogKind::CareSkipped, reason);
                }
                Err(other) => return Err(other),
            }
            journey.last_care = clock();
            journey.repairs = 0;
            journey.smoothings = 0;
            journey.polished = true;
            journey.stage = Stage::Check;
        }
    }
    Ok(Next::Continue)
}

fn build(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    clock: &dyn Fn() -> i64,
) -> Result<Next, Trouble> {
    let Some(task) = crew.next_task()? else {
        let mut tasks = crew.parked()?;
        if tasks.is_empty() {
            journey.stage = Stage::Check;
            journey.repairs = 0;
            journey.smoothings = 0;
            return Ok(Next::Continue);
        }
        for task in &mut tasks {
            if let Some(struggle) = journey.struggles.get(&task.id) {
                task.ways.clone_from(&struggle.ways);
            }
        }
        journey.status = Status::NeedsYou {
            need: Need::Stuck { tasks },
        };
        return Ok(Next::Stop);
    };
    if let Some(tip) = journey.hints.remove(&task.id) {
        journey.struggles.entry(task.id.clone()).or_default().tip = Some(tip);
    }
    // Jeder Zug ist ein eigener Schritt: Davor wird gespeichert und das Budget
    // geprüft, danach geht es nach jeder Unterbrechung genau hier weiter.
    let mut struggle = journey.struggles.get(&task.id).cloned().unwrap_or_default();
    match struggle.next {
        Move::Build => return attempt(journey, crew, clock, task, struggle),
        Move::Diagnose => {
            struggle.finding = maybe(crew.diagnose(journey, &task, &struggle.tried))?;
            struggle.next = Move::Build;
        }
        Move::Split => {
            let parts = maybe(crew.split(journey, &task, &struggle.tried))?.unwrap_or_default();
            if !parts.is_empty() {
                journey.struggles.remove(&task.id);
                for part in parts {
                    // Was der Mensch für das Ganze entschieden hat, gilt auch hier.
                    let inherited = Struggle {
                        tip: struggle.tip.clone(),
                        by: struggle.by,
                        ..Struggle::default()
                    };
                    journey.struggles.insert(part, inherited);
                }
                journey.note(clock(), LogKind::TaskSplit, task.title);
                return Ok(Next::Continue);
            }
            struggle.next = Move::Build;
            // Springt er schon ein, ist er kein anderer mehr.
            let helper = journey.helper.filter(|kind| {
                *kind != journey.harness && journey.cover.is_none() && journey.free(*kind, clock())
            });
            if let (None, Some(helper)) = (struggle.by, helper) {
                struggle.by = Some(helper);
                journey.note(clock(), LogKind::HelperTook, helper.label());
            }
        }
        Move::Advise => {
            struggle.ways = maybe(crew.advise(journey, &task, &struggle.tried))?
                .unwrap_or_else(|| plain_ways(&journey.language));
            struggle.next = Move::Build;
            let reason = struggle.tried.last().cloned().unwrap_or_default();
            crew.park(&task, &reason)?;
            journey.note(clock(), LogKind::TaskStuck, task.title);
        }
    }
    journey.struggles.insert(task.id, struggle);
    Ok(Next::Continue)
}

/// Ein Versuch, einen Fehler aus dem Betrieb zu beheben. Danach folgt die ganze
/// Endkontrolle, erst dann ist die Korrektur eine Fassung.
fn mend(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    clock: &dyn Fn() -> i64,
    nr: usize,
) -> Result<Next, Trouble> {
    let mut mending = journey.mendings[nr].clone();
    let result = crew.mend_fault(journey, &mending);
    let now = clock();
    match result {
        Ok(built) => {
            journey.savepoint(now, &built.commit, &mending.title());
            journey.note(now, LogKind::FaultMended, mending.title());
            mending.state = MendState::Mended;
            mending.hint = None;
            journey.failures = 0;
            journey.repairs = 0;
            journey.smoothings = 0;
            journey.polished = true;
            journey.stage = Stage::Check;
        }
        Err(Trouble::Failed(reason)) => {
            if mending.tries + 1 >= MAX_TRIES {
                journey.note(now, LogKind::FaultGivenUp, mending.title());
                mending.state = MendState::GivenUp {
                    reason: reason.clone(),
                };
            }
            mending.hint = Some(reason);
        }
        // Eine Unterbrechung ist kein Versuch.
        Err(other) => return Err(other),
    }
    mending.tries += 1;
    mending.at = now;
    journey.mendings[nr] = mending;
    Ok(Next::Continue)
}

/// Stellt auf eine neue Hauptversion um. Klappt es nicht, bleibt das Produkt,
/// wie es ist, und der Weg geht ohne Halt weiter.
fn overhaul(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    clock: &dyn Fn() -> i64,
) -> Result<Next, Trouble> {
    let Some(wanted) = journey.overhaul.wanted.clone() else {
        return Ok(Next::Continue);
    };
    let (began, paid) = (clock(), crew.spent(journey));
    let reached = crew.overhaul_reached(&wanted.jump);
    let reason = match crew.overhaul(journey, &wanted.jump) {
        Ok(built) => {
            let now = clock();
            let cents = crew.spent(journey);
            journey.overhaul.done(Effort {
                seconds: u64::try_from(now - began).unwrap_or_default(),
                cents: cents.map(|c| c.saturating_sub(paid.unwrap_or(0))),
            });
            journey.savepoint(now, &built.commit, &built.summary);
            journey.note(now, LogKind::Overhauled, built.summary);
            // Die Endkontrolle sieht das übernommene Produkt noch einmal ganz an.
            journey.last_care = now;
            journey.repairs = 0;
            journey.smoothings = 0;
            journey.polished = true;
            journey.stage = Stage::Check;
            return Ok(Next::Continue);
        }
        Err(Trouble::Failed(reason)) => reason,
        Err(trouble @ (Trouble::Limit(_) | Trouble::Network(_))) => {
            // Nur Abbrüche ohne Fortschritt zählen: Sonst scheiterte eine lange
            // Umstellung daran, dass sie mehrere Kontingente braucht (ADR-0157).
            let further = crew.overhaul_reached(&wanted.jump) > reached;
            let breaks = if further { 1 } else { wanted.breaks + 1 };
            if breaks < MAX_ATTEMPTS {
                if let Some(wanted) = &mut journey.overhaul.wanted {
                    wanted.breaks = breaks;
                }
                return Err(trouble);
            }
            trouble.to_string()
        }
        Err(other) => return Err(other),
    };
    let now = clock();
    let gaps = journey.care.as_ref().map_or(&[][..], |c| &c.gaps);
    journey.overhaul.failed(now, reason, gaps);
    journey.note(now, LogKind::OverhaulFailed, wanted.jump.title());
    Ok(Next::Continue)
}

/// Sieht nach der Pflege nach, ob eine große Umstellung ansteht. Hält nichts auf.
fn suggest(journey: &mut Journey, crew: &mut dyn Crew, now: i64) {
    if !journey.provable() {
        journey.overhaul.offer = None;
        return;
    }
    let gaps = journey.care.as_ref().map_or(&[][..], |c| &c.gaps).to_vec();
    if !journey.overhaul.looks(now, &gaps) {
        return;
    }
    let jumps = crew.majors(journey);
    if !journey.overhaul.consider(now, jumps, &gaps) {
        return;
    }
    let forecast = crew.forecast(journey).map(|(forecast, _)| forecast);
    let guess = journey.overhaul_guess(forecast.as_ref());
    if let Some(offer) = &mut journey.overhaul.offer {
        offer.guess = Some(guess);
        let title = offer.jump.title();
        journey.note(now, LogKind::OverhaulOffered, title);
    }
}

/// Hilfe, die selbst nicht gelingt, hält den Weg nicht auf. Es geht ohne weiter.
fn maybe<T>(result: Result<T, Trouble>) -> Result<Option<T>, Trouble> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Trouble::Failed(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

/// Ein Versuch, die Aufgabe zu bauen.
fn attempt(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    clock: &dyn Fn() -> i64,
    task: TaskRef,
    mut struggle: Struggle,
) -> Result<Next, Trouble> {
    let hint = struggle.hint();
    let chosen = struggle.by.filter(|kind| journey.free(*kind, clock()));
    let by = chosen.or(journey.cover);
    match (crew.build(journey, &task, hint.as_deref(), by), chosen) {
        (Ok(built), _) => {
            let now = clock();
            journey.struggles.remove(&task.id);
            journey.failures = 0;
            journey.savepoint(now, &built.commit, &task.title);
            journey.stepped();
            journey.note(now, LogKind::TaskDone, task.title);
            if let Some(light) = built.light {
                let kind = if light.raised {
                    LogKind::LightRaised
                } else {
                    LogKind::LightDone
                };
                journey.note(now, kind, light.model);
            }
            return Ok(Next::Continue);
        }
        (Err(Trouble::Failed(reason)), _) => {
            struggle.failed(&reason);
            if struggle.next == Move::Diagnose {
                journey.note(clock(), LogKind::TaskRetry, task.title);
            }
        }
        // Der andere Agent ist nur eine Hilfe. Fehlt seine Anmeldung oder sein
        // Kontingent, baut der eigene weiter, statt den Menschen zu fragen.
        (Err(trouble @ (Trouble::Agent(_) | Trouble::Limit(_))), Some(helper)) => {
            let now = clock();
            struggle.by = None;
            match trouble {
                Trouble::Limit(message) => journey.exhausted(helper, &message, now),
                other => journey.unfit(helper, other.to_string(), now),
            }
            let kind = if journey.free(journey.harness, now) {
                LogKind::HelperAway
            } else {
                LogKind::CoverAway
            };
            journey.note(now, kind, helper.label());
        }
        (Err(other), _) => return Err(other),
    }
    journey.struggles.insert(task.id, struggle);
    Ok(Next::Continue)
}

/// Sagt der nächsten Reparatur, woran die vorige scheiterte.
fn earlier_repair(reason: &str) -> FailedCheck {
    FailedCheck {
        name: "Vorige Reparatur".into(),
        excerpt: Some(format!(
            "The previous repair of the problems above was discarded:\n{reason}\n\
             Find another cause and take a different approach."
        )),
        own: true,
        ..FailedCheck::default()
    }
}

fn check(
    journey: &mut Journey,
    crew: &mut dyn Crew,
    clock: &dyn Fn() -> i64,
) -> Result<Next, Trouble> {
    // Vor dem Probelauf: Ohne Schlüssel sähe er nur, dass etwas fehlt.
    let services = crew.open_keys(journey);
    if !services.is_empty() {
        journey.status = Status::NeedsYou {
            need: Need::Keys { services },
        };
        return Ok(Next::Stop);
    }
    let Inspection {
        problems: found,
        barriers,
        unchecked,
        trial,
        facts,
        rerouted,
        recorded,
    } = crew.inspect(journey)?;
    let tried = trial.as_ref().map_or(0, Report::working);
    for detail in rerouted {
        journey.note(clock(), LogKind::RouteChanged, detail);
    }
    // Wer dorthin zurückgeht, bekommt die Klickwege von damals mit.
    if let (Some(commit), Some(last)) = (recorded, journey.savepoints.first_mut()) {
        last.moved(commit);
    }
    if trial.is_some() {
        journey.trial = trial;
    }
    let blocks = facts.gaps.iter().map(|gap| gap.block.clone());
    journey.round.gaps.extend(blocks);
    if journey.taken.is_some()
        && let Some(found) = crew.survey(journey)
    {
        journey.taken = Some(found);
    }
    let names = |list: &[Problem]| {
        let mut names: Vec<String> = list.iter().map(|p| p.check.name.clone()).collect();
        names.dedup();
        names
    };
    journey.known.retain(|k| {
        let mut open = found.iter().map(|p| &p.check).chain(&barriers);
        open.any(|check| check.name == *k)
    });
    // Bekannte, vergeblich behandelte Schwachstellen kosten nicht jeden Tag
    // neue Versuche. Neue Updates holt die Pflege trotzdem.
    let problems: Vec<Problem> = found
        .into_iter()
        .filter(|p| p.blocking || !journey.known.contains(&p.check.name))
        .collect();
    if !problems.is_empty() {
        let list = names(&problems);
        if journey.repairs < MAX_ATTEMPTS {
            journey.repairs += 1;
            let mut checks: Vec<FailedCheck> = problems.into_iter().map(|p| p.check).collect();
            if let Some(reason) = journey.hints.get(REPAIRING) {
                checks.push(earlier_repair(reason));
            }
            match crew.repair(journey, &checks) {
                Ok(built) => {
                    let now = clock();
                    journey.hints.remove(REPAIRING);
                    journey.savepoint(now, &built.commit, &built.summary);
                    journey.note(now, LogKind::Repaired, list.join(", "));
                }
                // Zählt als Versuch; die nächste Runde prüft erneut.
                Err(Trouble::Failed(reason)) => {
                    journey.hints.insert(REPAIRING.into(), reason);
                }
                Err(other) => {
                    // Eine Unterbrechung ist kein Versuch.
                    journey.repairs -= 1;
                    return Err(other);
                }
            }
            return Ok(Next::Continue);
        }
        if problems.iter().any(|p| p.blocking) {
            journey.status = Status::NeedsYou {
                need: Need::Problem {
                    message: list.join(", "),
                },
            };
            return Ok(Next::Stop);
        }
        journey.note(clock(), LogKind::OpenIssue, list.join(", "));
        journey.known.extend(list);
    }
    let hurdles: Vec<String> = barriers.iter().map(|b| b.name.clone()).collect();
    let barriers: Vec<FailedCheck> = barriers
        .into_iter()
        .filter(|b| !journey.known.contains(&b.name))
        .collect();
    if !barriers.is_empty() {
        let list: Vec<String> = barriers.iter().map(|b| b.name.clone()).collect();
        if journey.smoothings < MAX_SMOOTHINGS {
            let hint = journey.hints.get(SMOOTHING).cloned();
            let result = crew.smooth(journey, &barriers, hint.as_deref());
            if let Err(trouble) = &result
                && !matches!(trouble, Trouble::Failed(_))
            {
                return Err(trouble.clone());
            }
            journey.smoothings += 1;
            journey.hints.remove(SMOOTHING);
            match result {
                Ok(built) => {
                    let now = clock();
                    journey.savepoint(now, &built.commit, &built.summary);
                    journey.note(now, LogKind::Repaired, list.join(", "));
                }
                Err(trouble) => {
                    journey.hints.insert(SMOOTHING.into(), trouble.to_string());
                }
            }
            return Ok(Next::Continue);
        }
        journey.note(clock(), LogKind::OpenIssue, list.join(", "));
        journey.known.extend(list);
    }
    journey.hints.remove(SMOOTHING);
    journey.hints.remove(REPAIRING);
    if !journey.polished {
        let tasks = crew.polish(journey)?;
        journey.polished = true;
        journey.failures = 0;
        if tasks > 0 {
            journey.stage = Stage::Build;
            journey.note(clock(), LogKind::Polishing, tasks.to_string());
            return Ok(Next::Continue);
        }
    }
    let now = clock();
    let caring = journey.released
        && journey
            .log
            .iter()
            .take_while(|e| e.at >= journey.last_care)
            .all(|e| e.kind != LogKind::TaskDone);
    let round = std::mem::take(&mut journey.round);
    let before = journey.care.take();
    let report = CareReport::new(
        now,
        facts,
        unchecked,
        &journey.known,
        tried,
        round,
        before.as_ref(),
    );
    // „Alles sicher“ nur, wenn wirklich alles geprüft wurde und nichts offen
    // ist. Hürden bei der Bedienung nennt schon die Überschrift.
    let open: Vec<String> = report
        .gaps
        .iter()
        .map(|gap| gap.block.clone())
        .chain(report.open.iter().filter(|o| !hurdles.contains(o)).cloned())
        .collect();
    let (kind, detail) = if !report.unchecked.is_empty() {
        (LogKind::Unchecked, report.unchecked.join(", "))
    } else if !open.is_empty() {
        (LogKind::CareOpen, open.join(", "))
    } else {
        (LogKind::CareOk, String::new())
    };
    // Ab jetzt ist dieses Aussehen das gewohnte, an dem sich das nächste misst.
    if let Some(trial) = journey.trial.as_mut().filter(|t| !t.settled) {
        trial.settled = true;
        if !trial.changed.is_empty() {
            journey.note(now, LogKind::LookChanged, "");
        }
    }
    // Gilt, bis eine Aktualisierung gelingt, auch über weitere Prüfungen hinweg.
    journey.round.left_out.clone_from(&report.left_out);
    journey.care = Some(report);
    if caring {
        // Nicht jeden Tag eine neue Zeile mit demselben Ergebnis.
        if journey.log.first().is_some_and(|e| e.kind == kind) {
            journey.log.remove(0);
        }
        journey.note(now, kind, detail);
        if journey.overhaul.wanted.is_none() {
            suggest(journey, crew, now);
        }
    } else {
        journey.note(now, LogKind::Finished, journey.name.clone());
        if kind != LogKind::CareOk {
            journey.note(now, kind, detail);
        }
        journey.last_care = now;
    }
    journey.released = true;
    journey.failures = 0;
    journey.stage = Stage::Live;
    journey.status = Status::Idle;
    Ok(Next::Stop)
}
