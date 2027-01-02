//! Das Brett eines Projekts: Gespräch, Threads und wer welche Dateien besitzt.
//! Hier fällt jede Entscheidung, wer wann starten darf, ohne Uhr und ohne Dateien.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::area::Area;
use super::plan::Plan;
use crate::automation::CheckNote;
use crate::harness::{Autonomy, HarnessKind};
use crate::history::too_late;

/// Mehr Threads arbeiten nie zugleich.
pub const AT_ONCE: usize = 10;
/// So oft darf die Leitung von sich aus nachfassen, bis der Mensch wieder etwas
/// schreibt.
pub const FOLLOW_UPS: u32 = 3;
const MESSAGES: usize = 200;
/// Mehr beendete Threads hebt das Brett nicht auf.
const ENDED: usize = 60;

/// Was der Mensch der Projektleitung erlaubt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None`, solange niemand gewählt hat.
    pub harness: Option<HarnessKind>,
    pub autonomy: Autonomy,
    pub at_once: usize,
    /// Fertige Arbeit ohne Rückfrage übernehmen.
    pub merge: bool,
    /// Danach zum Git-Dienst übertragen.
    pub push: bool,
    /// Nach einer Nutzungsgrenze von selbst weitermachen (ADR-0117).
    pub resume: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            harness: None,
            autonomy: Autonomy::Careful,
            at_once: AT_ONCE,
            merge: true,
            push: false,
            resume: true,
        }
    }
}

impl Settings {
    fn sound(mut self) -> Self {
        self.at_once = self.at_once.clamp(1, AT_ONCE);
        self.push &= self.merge;
        if self.autonomy == Autonomy::ReadOnly {
            self.autonomy = Autonomy::Careful;
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speaker {
    User,
    Lead,
    /// DEVwerft selbst, etwa wenn etwas schiefging.
    App,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub at: i64,
    pub from: Speaker,
    pub text: String,
    /// Threads, die mit dieser Nachricht entstanden.
    #[serde(default)]
    pub threads: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Waiting,
    Running,
    /// Geprüft, der Mensch muss das Übernehmen erlauben oder ermöglichen.
    Ready,
    /// Kommt allein nicht weiter.
    Stuck,
    /// Angehalten, vom Menschen, einer Nutzungsgrenze oder dem Ende der App.
    Paused,
    Done,
    Dropped,
}

/// Was der Commit eines Threads für eine Art von Änderung ist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sort {
    #[default]
    Feat,
    Fix,
    Docs,
    Refactor,
    Test,
    Chore,
}

impl Sort {
    pub fn prefix(self) -> &'static str {
        match self {
            Sort::Feat => "feat",
            Sort::Fix => "fix",
            Sort::Docs => "docs",
            Sort::Refactor => "refactor",
            Sort::Test => "test",
            Sort::Chore => "chore",
        }
    }
}

/// Die Arbeitskopie eines Threads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    /// Commit, mit dem die Arbeit verglichen wird.
    pub start: String,
    /// Reste der Einrichtung, die nicht zur Arbeit gehören.
    #[serde(default)]
    pub aside: Vec<String>,
    /// Die Einrichtung ist durch. Vorher hat der Agent noch nichts getan.
    #[serde(default)]
    pub set_up: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: u64,
    pub title: String,
    pub task: String,
    #[serde(default)]
    pub sort: Sort,
    pub area: Area,
    /// Erst wenn diese Threads übernommen sind, geht es los.
    #[serde(default)]
    pub after: Vec<u64>,
    pub state: State,
    /// Warum er hängt, ruht oder wartet.
    #[serde(default)]
    pub reason: Option<String>,
    /// Dateien im Projektordner, die das Übernehmen aufhalten.
    #[serde(default)]
    pub unsaved: Vec<String>,
    #[serde(default)]
    pub place: Option<Place>,
    /// Alles, was er geändert hat, auch außerhalb seines Bereichs.
    #[serde(default)]
    pub files: Vec<String>,
    /// Noch nicht zugestellte Nachrichten.
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub report: String,
    #[serde(default)]
    pub checks: Vec<CheckNote>,
    /// Commit auf dem Branch des Projekts.
    #[serde(default)]
    pub commit: Option<String>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    /// Prüfungen, die schon vor der Arbeit rot waren. `None`: noch nicht
    /// nachgesehen.
    #[serde(default)]
    pub red: Option<Vec<String>>,
    /// Die Selbstprüfung ist schon gelaufen.
    #[serde(default)]
    pub reviewed: bool,
    /// Der Mensch hat das Übernehmen dieses Threads erlaubt.
    #[serde(default)]
    pub approved: bool,
    /// Die Leitung hat ihn von sich aus gestartet, niemand sieht zu.
    #[serde(default)]
    pub alone: bool,
    /// Die Leitung kennt sein Ergebnis noch nicht.
    #[serde(default)]
    pub news: bool,
    /// Dann geht es nach einer Nutzungsgrenze von selbst weiter, in
    /// Unix-Sekunden (ADR-0117). Bleibt stehen, bis er wirklich läuft, damit ein
    /// Neustart der App dazwischen nichts verliert.
    #[serde(default)]
    pub again: Option<i64>,
    /// Er lief schon einmal von selbst wieder an. Stößt er erneut an eine
    /// Grenze, entscheidet der Mensch.
    #[serde(default)]
    pub woken: bool,
    /// Eine Nachricht oder ein Klick am Handy treibt ihn an. So lange arbeitet er
    /// vorsichtig, egal was am Rechner erlaubt ist (ADR-0144).
    #[serde(default)]
    pub afar: bool,
    pub created: i64,
    #[serde(default)]
    pub started: Option<i64>,
    #[serde(default)]
    pub ended: Option<i64>,
}

impl Thread {
    /// Übernommen oder verworfen: Er hält nichts mehr auf.
    pub fn over(&self) -> bool {
        matches!(self.state, State::Done | State::Dropped)
    }

    /// Besitzt er gerade Dateien? Wer schon etwas geändert hat, behält sie, bis
    /// die Arbeit übernommen oder verworfen ist.
    pub fn holds(&self) -> bool {
        !self.over() && (self.state == State::Running || self.place.is_some())
    }

    /// Ruht er an einer Nutzungsgrenze und macht danach von selbst weiter?
    pub fn rests(&self) -> bool {
        self.state == State::Paused && self.again.is_some()
    }

    fn extent(&self) -> Area {
        self.area.with(&self.files)
    }

    /// Betreff des Commits.
    pub fn subject(&self) -> String {
        format!("{}: {}", self.sort.prefix(), self.title)
    }
}

/// Eine Datei, die einem anderen Thread gehört.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub file: String,
    pub by: u64,
    /// Er ist fertig, nur kennt diese Kopie seinen Stand noch nicht.
    pub done: bool,
}

/// Warum die Leitung dran ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Call {
    /// Der Mensch hat geschrieben.
    User,
    /// Es gibt Ergebnisse, und kein Thread kommt mehr allein weiter.
    Results,
}

/// Threads, deren Nutzungsgrenze vorbei ist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Due {
    pub ready: Vec<u64>,
    /// Die App war zu lange aus. Von selbst startet hier nichts mehr.
    pub missed: Vec<u64>,
}

/// Wie ein Lauf eines Threads ausging.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ending {
    pub state: Option<State>,
    pub reason: Option<String>,
    pub unsaved: Vec<String>,
    /// Leer lässt den bisherigen Bericht stehen.
    pub report: String,
    pub checks: Vec<CheckNote>,
    pub commit: Option<String>,
    pub reviewed: bool,
    pub red: Option<Vec<String>>,
    /// Wann es nach einer Nutzungsgrenze weitergehen könnte.
    pub again: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub project: PathBuf,
    pub settings: Settings,
    pub talk: Vec<Message>,
    pub threads: Vec<Thread>,
    last: u64,
    /// Die Leitung überlegt gerade.
    pub busy: bool,
    pub call: Option<Call>,
    follow_ups: u32,
    /// Threads mit Neuem, das die Leitung in diesem Zug zu lesen bekommt.
    pub fresh: Vec<u64>,
    /// Zählt jedes `halt()`, damit ein danach eintreffender Zug der Leitung
    /// keine neuen Threads anlegt.
    halt_gen: u64,
}

impl Board {
    pub fn new(project: impl Into<PathBuf>) -> Self {
        Self {
            project: project.into(),
            ..Self::default()
        }
    }

    pub fn halt_gen(&self) -> u64 {
        self.halt_gen
    }

    pub fn thread(&self, id: u64) -> Option<&Thread> {
        self.threads.iter().find(|t| t.id == id)
    }

    pub fn thread_mut(&mut self, id: u64) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|t| t.id == id)
    }

    pub fn configure(&mut self, settings: Settings) {
        self.settings = settings.sound();
        if !self.settings.resume {
            self.stay_down();
        }
    }

    pub fn tell(&mut self, from: Speaker, text: impl Into<String>, threads: Vec<u64>, at: i64) {
        self.talk.push(Message {
            at,
            from,
            text: text.into(),
            threads,
        });
        let surplus = self.talk.len().saturating_sub(MESSAGES);
        self.talk.drain(..surplus);
    }

    /// Der Mensch schreibt der Leitung.
    pub fn say(&mut self, text: &str, at: i64) {
        self.tell(Speaker::User, text.trim(), Vec::new(), at);
        self.call = Some(Call::User);
        self.follow_ups = 0;
    }

    /// Nimmt den nächsten Zug der Leitung. `None`, wenn sie nichts zu tun hat
    /// oder schon überlegt.
    pub fn take_turn(&mut self) -> Option<Call> {
        if self.busy {
            return None;
        }
        let call = self.call.take()?;
        self.busy = true;
        if call == Call::Results {
            self.follow_ups += 1;
        }
        // Was während des Zuges fertig wird, sieht sie erst beim nächsten.
        let news = self.threads.iter_mut().filter(|t| t.news);
        self.fresh = news
            .map(|t| {
                t.news = false;
                t.id
            })
            .collect();
        Some(call)
    }

    /// Kommt kein Thread mehr allein weiter und gibt es Neues, soll die Leitung
    /// es ansehen. Ruht einer an einer Nutzungsgrenze, stieße sie selbst daran.
    pub fn follow_up(&mut self) {
        let working = self.threads.iter().any(|t| t.state == State::Running);
        let news = self.threads.iter().any(|t| t.news);
        let resting = self.threads.iter().any(Thread::rests);
        if news
            && !working
            && !resting
            && !self.busy
            && self.call.is_none()
            && self.follow_ups < FOLLOW_UPS
            && self.startable().is_empty()
        {
            self.call = Some(Call::Results);
        }
    }

    /// Worauf ein wartender Thread wartet: Vorgänger und Besitzer von Dateien,
    /// die er braucht. Leer heißt, er dürfte starten, sobald ein Platz frei ist.
    pub fn waits_for(&self, id: u64) -> Vec<u64> {
        let Some(thread) = self.thread(id) else {
            return Vec::new();
        };
        let extent = thread.extent();
        self.threads
            .iter()
            .filter(|other| other.id != id)
            .filter(|other| {
                let before = thread.after.contains(&other.id) && !other.over();
                let holds = other.holds();
                // Wer früher dran ist, geht vor, außer er muss selbst noch auf
                // Vorgänger warten. Sonst könnten alle aufeinander warten.
                let earlier =
                    other.state == State::Waiting && other.id < id && self.after_met(other);
                before || ((holds || earlier) && extent.overlaps(&other.extent()))
            })
            .map(|other| other.id)
            .collect()
    }

    fn after_met(&self, thread: &Thread) -> bool {
        thread
            .after
            .iter()
            .all(|id| self.thread(*id).is_none_or(Thread::over))
    }

    /// Threads, die jetzt starten dürfen, die ältesten zuerst.
    pub fn startable(&self) -> Vec<u64> {
        let running = self
            .threads
            .iter()
            .filter(|t| t.state == State::Running)
            .count();
        let room = self.settings.at_once.clamp(1, AT_ONCE);
        self.threads
            .iter()
            .filter(|t| t.state == State::Waiting && self.waits_for(t.id).is_empty())
            .map(|t| t.id)
            .take(room.saturating_sub(running))
            .collect()
    }

    /// Vergibt die Plätze. Was hier herauskommt, läuft.
    pub fn start(&mut self, at: i64) -> Vec<Thread> {
        let ids = self.startable();
        let mut begun = Vec::new();
        for thread in self.threads.iter_mut().filter(|t| ids.contains(&t.id)) {
            thread.state = State::Running;
            thread.reason = None;
            thread.unsaved.clear();
            thread.started = Some(at);
            thread.ended = None;
            if thread.again.take().is_some() {
                (thread.woken, thread.alone) = (true, true);
            }
            begun.push(thread.clone());
        }
        begun
    }

    /// Ein Thread meldet an, was er geändert hat. Was einem anderen gehört,
    /// kommt zurück und zählt nicht als seines. Alles andere gehört ab jetzt ihm.
    ///
    /// `newer` sind die Dateien, die im Projekt inzwischen anders sind als in
    /// seiner Kopie. Darunter gehört auch das eines fertigen Threads noch diesem:
    /// Sonst bearbeiteten zwei dieselbe Datei, ohne voneinander zu wissen.
    pub fn claim(&mut self, id: u64, files: &[String], newer: &[String]) -> Vec<Taken> {
        let area = self.thread(id).map(|t| t.area.clone()).unwrap_or_default();
        let mut own = Vec::new();
        let mut taken = Vec::new();
        for file in files {
            let behind = newer.contains(file) && !area.contains(file);
            let owner = |done: bool| {
                self.threads.iter().find(|other| {
                    let owns = if done {
                        behind && other.state == State::Done
                    } else {
                        other.holds()
                    };
                    other.id != id && owns && other.extent().contains(file)
                })
            };
            let owner = owner(false).or_else(|| owner(true));
            match owner {
                Some(owner) => taken.push(Taken {
                    file: file.clone(),
                    by: owner.id,
                    done: owner.state == State::Done,
                }),
                None => own.push(file.clone()),
            }
        }
        if let Some(thread) = self.thread_mut(id) {
            thread.files = own;
        }
        taken
    }

    /// Bereiche, von denen ein Thread die Finger lassen muss.
    pub fn others(&self, id: u64) -> Vec<(String, Area)> {
        self.threads
            .iter()
            .filter(|t| t.id != id && !t.over())
            .filter(|t| t.holds() || t.state == State::Waiting)
            .map(|t| (t.title.clone(), t.extent()))
            .collect()
    }

    /// Hält fest, wie ein Lauf ausging.
    pub fn finish(&mut self, id: u64, ending: Ending, at: i64) {
        let resume = self.settings.resume;
        let Some(thread) = self.thread_mut(id) else {
            return;
        };
        thread.state = ending.state.unwrap_or(State::Stuck);
        thread.reason = ending.reason;
        thread.unsaved = ending.unsaved;
        if !ending.report.is_empty() {
            thread.report = ending.report;
        }
        if !ending.checks.is_empty() {
            thread.checks = ending.checks;
        }
        thread.commit = ending.commit.or(thread.commit.take());
        thread.reviewed = ending.reviewed;
        thread.red = ending.red.or(thread.red.take());
        let rests = resume && !thread.woken && thread.state == State::Paused;
        thread.again = ending.again.filter(|_| rests);
        thread.ended = Some(at);
        // Wer nur unterbrochen ist, hat den Auftrag vom Handy noch vor sich.
        thread.afar &= thread.state == State::Paused || !thread.notes.is_empty();
        // Wer angehalten wurde, hat kein Ergebnis. Und wessen Arbeit der Mensch
        // gerade übernehmen will, dem hilft die Leitung nicht.
        thread.news = match thread.state {
            State::Paused => false,
            State::Ready => !thread.approved,
            _ => true,
        };
        if thread.over() {
            thread.place = None;
        }
        self.tidy();
    }

    /// Beendetes wächst nicht ohne Ende.
    fn tidy(&mut self) {
        let over = self.threads.iter().filter(|t| t.over()).count();
        let mut surplus = over.saturating_sub(ENDED);
        self.threads.retain(|t| {
            let drop = surplus > 0 && t.over();
            surplus -= usize::from(drop);
            !drop
        });
    }

    /// Schickt einen Thread wieder los. Er macht in seiner Kopie weiter.
    pub fn resume(&mut self, id: u64) -> bool {
        let Some(thread) = self.thread_mut(id) else {
            return false;
        };
        if !matches!(thread.state, State::Ready | State::Stuck | State::Paused) {
            return false;
        }
        thread.approved |= thread.state == State::Ready;
        thread.state = State::Waiting;
        thread.news = false;
        // Der Mensch ist wieder dabei.
        (thread.again, thread.woken, thread.alone) = (None, false, false);
        thread.afar = false;
        self.follow_ups = 0;
        true
    }

    /// Nimmt einen Thread aus dem Spiel. Liefert ihn, damit seine Kopie weg kann.
    pub fn abandon(&mut self, id: u64, at: i64) -> Option<Thread> {
        let thread = self.thread_mut(id)?;
        if thread.over() || thread.state == State::Running {
            return None;
        }
        let before = thread.clone();
        thread.state = State::Dropped;
        thread.again = None;
        thread.place = None;
        thread.reason = None;
        thread.news = false;
        thread.ended = Some(at);
        Some(before)
    }

    /// Eine Nachricht an einen Thread. Wer hängt, macht damit weiter.
    pub fn note(&mut self, id: u64, text: &str) -> bool {
        let text = text.trim();
        let Some(thread) = self.thread_mut(id).filter(|t| !t.over()) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        thread.notes.push(text.to_string());
        if matches!(thread.state, State::Stuck | State::Ready) {
            thread.state = State::Waiting;
            thread.news = false;
            thread.approved = false;
        }
        true
    }

    /// Die Leitung hat geantwortet. Liefert die Threads, die anhalten sollen.
    pub fn follow(&mut self, plan: Plan, call: Call, at: i64) -> Vec<u64> {
        let first = self.last + 1;
        let new = plan.threads.len() as u64;
        for draft in plan.threads {
            self.last += 1;
            let mut after: Vec<u64> = draft.after.iter().map(|i| first + *i as u64).collect();
            after.extend(
                draft
                    .after_known
                    .iter()
                    .filter(|id| self.thread(**id).is_some()),
            );
            self.threads.push(Thread {
                id: self.last,
                title: draft.title,
                task: draft.task,
                sort: draft.sort,
                area: draft.area,
                after,
                state: State::Waiting,
                reason: None,
                unsaved: Vec::new(),
                place: None,
                files: Vec::new(),
                notes: Vec::new(),
                report: String::new(),
                checks: Vec::new(),
                commit: None,
                cost_usd: None,
                red: None,
                reviewed: false,
                approved: false,
                alone: call == Call::Results,
                news: false,
                again: None,
                woken: false,
                afar: false,
                created: at,
                started: None,
                ended: None,
            });
        }
        for (id, text) in &plan.notes {
            if self.note(*id, text) && call == Call::Results {
                self.thread_mut(*id).expect("gerade gefunden").alone = true;
            }
        }
        self.busy = false;
        self.tell(
            Speaker::Lead,
            plan.reply,
            (first..first + new).collect(),
            at,
        );
        plan.stop
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|id| self.thread(*id).is_some_and(|t| !t.over()))
            .collect()
    }

    /// Die Leitung konnte nicht antworten. Die Ergebnisse liest sie, wenn der
    /// Mensch das nächste Mal schreibt; von sich aus versucht sie es nicht noch
    /// einmal.
    pub fn fail_turn(&mut self, reason: &str, at: i64) {
        self.busy = false;
        self.follow_ups = FOLLOW_UPS;
        for id in std::mem::take(&mut self.fresh) {
            if let Some(thread) = self.thread_mut(id).filter(|t| t.state != State::Dropped) {
                thread.news = true;
            }
        }
        self.warn(reason, at);
    }

    /// DEVwerft meldet etwas, dasselbe aber nicht zweimal hintereinander.
    pub fn warn(&mut self, reason: &str, at: i64) {
        let known = self.talk.last();
        if !known.is_some_and(|m| m.from == Speaker::App && m.text == reason) {
            self.tell(Speaker::App, reason, Vec::new(), at);
        }
    }

    /// Was noch nicht läuft, bleibt liegen, bis der Mensch es fortsetzt, nach
    /// einer Nutzungsgrenze bis `again`. `true`, wenn das etwas betraf.
    pub fn hold_back(&mut self, reason: Option<&str>, again: Option<i64>) -> bool {
        let again = again.filter(|_| self.settings.resume);
        let mut any = false;
        for thread in &mut self.threads {
            if thread.state == State::Waiting {
                thread.state = State::Paused;
                thread.reason = reason.map(Into::into);
                thread.again = again.filter(|_| !thread.woken);
                any = true;
            }
        }
        any
    }

    /// Der Mensch hält alles an. Auch die Leitung wartet dann auf ihn.
    pub fn halt(&mut self) {
        self.halt_gen = self.halt_gen.wrapping_add(1);
        self.call = None;
        self.follow_ups = FOLLOW_UPS;
        self.hold_back(None, None);
        self.stay_down();
    }

    /// Nichts macht mehr von selbst weiter.
    fn stay_down(&mut self) {
        self.threads.iter_mut().for_each(|t| t.again = None);
    }

    /// Wer jetzt nach einer Nutzungsgrenze dran ist.
    pub fn due(&self, now: i64) -> Due {
        let due = |t: &&Thread| t.rests() && t.again.is_some_and(|at| at <= now);
        let (missed, ready): (Vec<&Thread>, Vec<_>) = self
            .threads
            .iter()
            .filter(due)
            .partition(|t| t.again.is_some_and(|at| too_late(at, now)));
        let ids = |list: Vec<&Thread>| list.into_iter().map(|t| t.id).collect();
        Due {
            ready: ids(ready),
            missed: ids(missed),
        }
    }

    /// Die Nutzungsgrenze ist vorbei. Wer sie abgewartet hat, stellt sich wieder
    /// an. Liefert, wie viele das sind.
    pub fn wake(&mut self, now: i64) -> usize {
        let ready = self.due(now).ready;
        let woken = self.threads.iter_mut().filter(|t| ready.contains(&t.id));
        woken.map(|t| t.state = State::Waiting).count()
    }

    /// Diese Threads machen doch nicht von selbst weiter. Liefert den Titel des
    /// ersten, den das noch betraf.
    pub fn give_up(&mut self, ids: &[u64], reason: &str) -> Option<String> {
        let mut first = None;
        let resting = self.threads.iter_mut().filter(|t| t.rests());
        for thread in resting.filter(|t| ids.contains(&t.id)) {
            thread.again = None;
            thread.reason = Some(reason.into());
            first.get_or_insert_with(|| thread.title.clone());
        }
        first
    }

    /// Geht alles, was noch offen ist, nach einer Nutzungsgrenze von selbst
    /// weiter? Dann braucht niemand den Menschen.
    pub fn resting(&self) -> bool {
        self.quiet()
            && self.threads.iter().any(Thread::rests)
            && self
                .threads
                .iter()
                .all(|t| t.over() || t.rests() || t.state == State::Waiting)
    }

    /// Läuft gerade nichts, auch die Leitung nicht?
    pub fn quiet(&self) -> bool {
        !self.busy && self.threads.iter().all(|t| t.state != State::Running)
    }

    /// Die Kopie eines Threads ist weg. Er fängt von vorn an.
    pub fn uproot(&mut self, id: u64) {
        if let Some(thread) = self.thread_mut(id) {
            thread.place = None;
            thread.red = None;
            thread.files.clear();
            (thread.reviewed, thread.approved) = (false, false);
        }
    }

    /// Hält einen Thread an, der nicht läuft. Laufende hält ihr Prozess an. Wer an
    /// einer Nutzungsgrenze ruht, macht danach nicht mehr von selbst weiter.
    pub fn pause(&mut self, id: u64) {
        if let Some(thread) = self.thread_mut(id) {
            thread.again = None;
            if thread.state == State::Waiting {
                thread.state = State::Paused;
            }
        }
    }

    /// Beim Start der App läuft noch nichts. Liefert, was unterbrochen wurde.
    pub fn interrupt(&mut self, reason: &str, at: i64) -> Vec<Thread> {
        let mut broken = Vec::new();
        for thread in &mut self.threads {
            if thread.state == State::Running {
                thread.state = State::Paused;
                thread.reason = Some(reason.into());
                thread.ended = Some(at);
                broken.push(thread.clone());
            }
        }
        // Ohne Klick startet nach einem Neustart nichts von selbst, außer was nach
        // einer Nutzungsgrenze noch dran ist.
        for thread in &mut self.threads {
            if thread.state == State::Waiting {
                thread.state = State::Paused;
                thread.reason = None;
            }
        }
        if self.busy || self.call.is_some() {
            self.busy = false;
            self.call = None;
            self.tell(Speaker::App, reason, Vec::new(), at);
        }
        broken
    }

    /// Räumt Beendetes und das Gespräch weg. Offene Threads bleiben.
    pub fn clear(&mut self) {
        self.threads.retain(|t| !t.over());
        self.talk.clear();
    }
}
