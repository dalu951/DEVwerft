//! Ein Thread bei der Arbeit: Der Agent arbeitet in seiner Kopie, DEVwerft prüft,
//! lässt nachbessern und übernimmt. Uhr, Ablage und Oberfläche kennt nur
//! [`Office`].

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};

use super::area::Area;
use super::board::{Ending, State, Taken, Thread};
use crate::automation::CheckNote;
use crate::automation::work::{Desk, WITHOUT, ask_watched, verify};
use crate::copies::{Copies, CopyError};
use crate::diagnostics;
use crate::flow::{
    Agent, CheckOutcome, CheckResult, Checker, FlowError, failure_report, remove_secrets,
    review_prompt, unresolved,
};
use crate::git::{GitError, MergeOutcome, Operation, Repo, Segment, SyncOutcome, parse_conflicts};

/// So oft hintereinander bessert ein Agent nach, bevor der Mensch gefragt ist.
const FIXES: u32 = 3;
/// So oft kommt fertige Arbeit vom Übernehmen zurück.
const RETURNS: u32 = 3;
/// Name der Prüfung, ob ein Thread fremde Dateien geändert hat.
pub const FOREIGN_FILES: &str = "Dateien anderer Pins";
const RED_BEFORE: &str = "Das war schon vor dieser Arbeit rot.";

/// Womit ein Thread gerade beschäftigt ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    SettingUp,
    /// Prüfungen vor der Arbeit.
    Baseline,
    Working,
    Checking,
    Fixing,
    Reviewing,
    /// Wartet, bis andere übernommen haben.
    Queue,
    TakingOver,
}

/// Was ein Thread von seiner Umgebung braucht.
pub trait Office {
    fn stage(&self, stage: Stage);
    fn activity(&self, tool: &str, detail: &str);
    /// Meldet geänderte Dateien an. Zurück kommt, was anderen gehört. `newer` ist
    /// im Projekt inzwischen anders als in der Kopie.
    fn claim(&self, files: &[String], newer: &[String]) -> Result<Vec<Taken>, FlowError>;
    /// Holt neue Nachrichten ab.
    fn notes(&self) -> Result<Vec<String>, FlowError>;
    /// Bereiche der anderen Threads, mit ihrem Titel.
    fn others(&self) -> Vec<(String, Area)>;
    /// Womit die Kopie ab jetzt verglichen wird: mit diesem Commit, ohne diese
    /// Reste der Einrichtung.
    fn moved(&self, start: &str, aside: &[String]);
    /// Welche Prüfungen bei `commit` schon rot sind. `look` sieht nach, falls es
    /// noch kein Thread weiß.
    fn red_before(
        &self,
        commit: &str,
        look: &mut dyn FnMut() -> Result<Vec<String>, FlowError>,
    ) -> Result<Vec<String>, FlowError>;
    /// Hält das am Thread fest, bevor sein Agent beginnt. Endet die App mitten in
    /// der Arbeit, ließe es sich in der Kopie nicht mehr feststellen.
    fn keep_red(&self, red: &[String]) -> Result<(), FlowError>;
    /// Wartet, bis dieser Thread übernehmen darf. Solange es den Wert gibt,
    /// übernimmt kein anderer und niemand schreibt im Projektordner.
    fn turn(&self) -> Result<Turn<'_>, FlowError>;
}

/// Irgendetwas, das den Platz freigibt, sobald es verschwindet.
pub trait Held {}
impl<T> Held for T {}

/// Ein Platz am Projektordner. `Err` sagt, was ihn gerade blockiert.
pub type Turn<'a> = Result<Box<dyn Held + 'a>, String>;

pub struct Crew<'a> {
    pub agent: &'a mut dyn Agent,
    pub checker: &'a dyn Checker,
    pub office: &'a dyn Office,
    pub copies: &'a Copies,
    pub repo: &'a Repo,
    pub cancel: &'a AtomicBool,
}

struct Job<'a, 'c, 'd> {
    thread: &'a Thread,
    desk: &'a mut Desk<'d>,
    crew: Crew<'c>,
    merge: bool,
    /// Was schon vor dieser Arbeit rot war. `None`, wenn es niemand weiß.
    red: Option<Vec<String>>,
    /// Manche Pakete ließen sich in der Kopie nicht einspielen.
    gaps: bool,
    report: String,
    checks: Vec<CheckNote>,
    reviewed: bool,
    /// Der zuletzt für gut befundene Stand der Dateien.
    approved: Option<u64>,
}

/// Führt einen Thread aus, bis er übernommen ist oder jemanden braucht. Ein
/// Fehler kommt aus der Umgebung (Budget, Nutzungsgrenze, Anhalten …); was bis
/// dahin entstand, liegt in der Kopie.
pub fn carry_out(
    thread: &Thread,
    desk: &mut Desk<'_>,
    crew: Crew<'_>,
    merge: bool,
) -> (Ending, Option<FlowError>) {
    let mut job = Job {
        merge: merge || thread.approved,
        red: thread.red.clone(),
        gaps: false,
        report: String::new(),
        checks: Vec::new(),
        reviewed: thread.reviewed,
        approved: None,
        thread,
        desk,
        crew,
    };
    let result = job.run();
    let mut ending = Ending {
        report: std::mem::take(&mut job.report),
        checks: std::mem::take(&mut job.checks),
        reviewed: job.reviewed,
        red: job.red.take(),
        ..Ending::default()
    };
    let error = match result {
        Ok(end) => {
            (ending.state, ending.reason) = (Some(end.state), end.reason);
            (ending.unsaved, ending.commit) = (end.unsaved, end.commit);
            None
        }
        Err(err) => Some(if job.crew.cancel.load(Ordering::Relaxed) {
            FlowError::Cancelled
        } else {
            err
        }),
    };
    (ending, error)
}

struct End {
    state: State,
    reason: Option<String>,
    unsaved: Vec<String>,
    commit: Option<String>,
}

fn end(state: State, reason: impl Into<Option<String>>) -> End {
    End {
        state,
        reason: reason.into(),
        unsaved: Vec::new(),
        commit: None,
    }
}

/// Was beim Übernehmen herauskam.
enum Handover {
    Over(End),
    /// Der Agent muss noch einmal ran.
    Back(String),
}

fn trouble(err: impl std::fmt::Display) -> FlowError {
    FlowError::Workspace(err.to_string())
}

impl Job<'_, '_, '_> {
    fn run(&mut self) -> Result<End, FlowError> {
        self.baseline()?;
        let files = self.changes()?;
        // Wer nur noch übernehmen soll, braucht keinen Agenten mehr.
        let finished = self.thread.reviewed && !files.is_empty() && self.thread.notes.is_empty();
        if !finished {
            let prompt = self.order(&files);
            self.report = self.ask(Stage::Working, prompt)?;
        }
        let (mut fixes, mut returns) = (0, 0);
        loop {
            let notes = self.crew.office.notes()?;
            if !notes.is_empty() {
                self.report = self.ask(Stage::Working, notes_prompt(&notes))?;
                fixes = 0;
                continue;
            }
            let files = self.changes()?;
            if files.is_empty() && !self.merging()? {
                // Eine Frage beantwortet oder alles war schon da.
                self.crew.office.claim(&[], &[])?;
                return Ok(end(State::Done, None));
            }
            if let Some(prompt) = self.examine(&files)? {
                fixes += 1;
                if fixes > FIXES {
                    return Ok(end(State::Stuck, self.stuck_reason()));
                }
                self.fix(prompt)?;
                continue;
            }
            fixes = 0;
            if !self.reviewed {
                self.ask(Stage::Reviewing, review_prompt())?;
                // Erst danach: Bricht sie ab, etwa an einer Nutzungsgrenze, steht
                // sie noch aus.
                self.reviewed = true;
                continue;
            }
            match self.hand_over()? {
                Handover::Over(end) => return Ok(end),
                Handover::Back(prompt) => {
                    returns += 1;
                    if returns > RETURNS {
                        return Ok(end(
                            State::Stuck,
                            "Die Arbeit passt auch nach mehreren Versuchen nicht zum neuen Stand \
                             des Projekts."
                                .to_string(),
                        ));
                    }
                    self.fix(prompt)?;
                }
            }
        }
    }

    fn ask(&mut self, stage: Stage, prompt: String) -> Result<String, FlowError> {
        let office = self.crew.office;
        office.stage(stage);
        ask_watched(
            self.crew.agent,
            prompt,
            false,
            self.crew.cancel,
            &mut |tool, detail| office.activity(tool, detail),
        )
    }

    /// Nachbessern. Der Bericht bleibt der über die ganze Arbeit.
    fn fix(&mut self, prompt: String) -> Result<(), FlowError> {
        self.ask(Stage::Fixing, prompt).map(|_| ())
    }

    fn copy(&self) -> Result<Repo, FlowError> {
        Repo::open(&self.desk.path).map_err(trouble)
    }

    /// Alles, was sich gegenüber dem Projekt geändert hat, ohne die Einrichtung.
    fn changes(&self) -> Result<Vec<String>, FlowError> {
        let start = self.desk.start().unwrap_or("HEAD");
        let aside = self.desk.aside();
        let mut files: Vec<String> = self
            .copy()?
            .since(start)
            .map_err(trouble)?
            .into_iter()
            .map(|f| f.path)
            .filter(|f| !aside.contains(f))
            .collect();
        files.sort();
        files.dedup();
        Ok(files)
    }

    /// Spielt Pakete ein und sieht nach, was schon rot ist, bevor der Agent
    /// etwas ändert.
    fn baseline(&mut self) -> Result<(), FlowError> {
        let office = self.crew.office;
        office.stage(Stage::Baseline);
        self.pick_up()?;
        self.gaps = !self.desk.supply(self.crew.checker)?.gaps.is_empty();
        if let Some(start) = self.desk.start() {
            office.moved(start, &self.desk.aside());
        }
        let (None, Some(start)) = (&self.thread.red, self.desk.start()) else {
            return Ok(());
        };
        // Steckt schon Arbeit in der Kopie, gälten deren Fehler als alte, und das
        // für alle Threads. Dann zählt lieber jede rote Prüfung.
        if !self.changes()?.is_empty() {
            return Ok(());
        }
        let (desk, crew) = (&*self.desk, &self.crew);
        let red = office.red_before(start, &mut || {
            let verdict = verify(desk, &[], true, crew.checker, crew.cancel)?;
            Ok(verdict.failures.into_iter().map(|f| f.name).collect())
        })?;
        office.keep_red(&red)?;
        self.red = Some(red);
        Ok(())
    }

    /// Endete die App mitten in einem Merge, liegen Sperren von Git herum, und die
    /// Kopie enthält schon mehr vom Projekt als vermerkt. Mit dem alten Vergleich
    /// gälte die Arbeit anderer Threads als die dieses Threads.
    fn pick_up(&mut self) -> Result<(), FlowError> {
        let copy = self.copy()?;
        copy.clear_abandoned_locks().map_err(trouble)?;
        let worktree = self.crew.repo.worktree(self.desk.name()).map_err(trouble)?;
        let (Some(start), Some(base)) = (self.desk.start(), worktree.base) else {
            return Ok(());
        };
        let known = copy.contains_up_to(&base).map_err(trouble)?;
        if copy.is_before(start, &known).map_err(trouble)? {
            self.desk.compare_with(known);
        }
        Ok(())
    }

    fn order(&self, files: &[String]) -> String {
        let thread = self.thread;
        let mut text = format!(
            "You are a PIN of a software project led by DEVwerft. You do one piece of work on \
             your own. Nobody is watching and nobody can answer questions. If something is \
             unclear, take the most careful reading and say so in your report.\n\n\
             <order title=\"{}\">\n{}\n</order>\n\n\
             You work in a separate copy of the project. Other pins change other parts of it \
             at the same time in copies of their own.\n",
            thread.title.replace('"', "'"),
            thread.task
        );
        if thread.area.whole() {
            text.push_str("You may change any file the order needs.\n");
        } else {
            text.push_str(&format!(
                "Only these files and folders are yours: {}\n\
                 If the order really needs a change elsewhere, keep it as small as possible.\n",
                thread.area.paths().join(", ")
            ));
        }
        let others = self.crew.office.others();
        if !others.is_empty() {
            text.push_str(
                "Never change files of other pins. Such work is not merged. If you need \
                 something from them, say so in your report:\n",
            );
            for (title, area) in others.iter().filter(|(_, area)| !area.whole()) {
                text.push_str(&format!("- \"{title}\": {}\n", area.paths().join(", ")));
            }
        }
        text.push_str(
            "\nRead the relevant code first. For new or changed behaviour write a failing test \
             first, then the smallest clean change, then tidy up. Follow the project's own rules \
             and style. Do not weaken, skip or delete tests and do not disable lints. DEVwerft \
             checks your work and merges it. Do not commit, push, merge or switch branches.\n",
        );
        if !files.is_empty() {
            text.push_str(&format!(
                "\nThis work was started before and interrupted. The copy already contains \
                 changes in: {}. Look at them first and carry on from there.\n",
                files.join(", ")
            ));
        }
        if let Some(reason) = &thread.reason {
            text.push_str(&format!("The last attempt ended with: {reason}\n"));
        }
        text.push_str(
            "\nFinish with a short report in the language of the order. Its first line says the \
             result in one sentence. Report only what you really did and saw.",
        );
        let mut text = self.desk.brief(text);
        if self.gaps {
            text.push_str(&format!("\n\n{WITHOUT}"));
        }
        text
    }

    /// Prüft den Stand. `Some` ist der Auftrag zum Nachbessern.
    fn examine(&mut self, files: &[String]) -> Result<Option<String>, FlowError> {
        self.crew.office.stage(Stage::Checking);
        // Billig und zuerst: Gehört alles davon diesem Thread?
        // Wird dabei gerade ein anderer fertig, steht seine Arbeit erst danach fest.
        let mut newer = self.newer()?;
        let taken = loop {
            let taken = self.crew.office.claim(files, &newer)?;
            let now = self.newer()?;
            if now == newer {
                break taken;
            }
            newer = now;
        };
        if !taken.is_empty() {
            self.checks = vec![CheckNote {
                name: FOREIGN_FILES.into(),
                outcome: CheckOutcome::Failed,
                why: None,
            }];
            self.approved = None;
            return self.give_back(&taken).map(Some);
        }
        let mark = self.fingerprint(files);
        if self.approved == Some(mark) {
            return Ok(None);
        }
        let mut verdict = verify(self.desk, files, true, self.crew.checker, self.crew.cancel)?;
        let red = self.red.as_deref().unwrap_or_default();
        verdict.failures.retain(|f| !red.contains(&f.name));
        for note in &mut verdict.notes {
            if red.contains(&note.name) && note.outcome != CheckOutcome::Passed {
                note.why.get_or_insert_with(|| RED_BEFORE.into());
            }
        }
        verdict.notes.push(CheckNote {
            name: FOREIGN_FILES.into(),
            outcome: CheckOutcome::Passed,
            why: None,
        });
        self.checks.clone_from(&verdict.notes);
        if verdict.clean() {
            // Prüfungen schreiben manchmal selbst Dateien.
            self.approved = Some(self.fingerprint(&self.changes()?));
            return Ok(None);
        }
        self.approved = None;
        Ok(Some(follow_up(&verdict.failures, &verdict.secrets)))
    }

    /// Fremde Dateien sind danach wieder so wie im Projekt. Ist ihr Besitzer
    /// schon fertig, kommt sein Stand gleich mit in die Kopie.
    fn give_back(&mut self, taken: &[Taken]) -> Result<String, FlowError> {
        let copy = self.copy()?;
        let start = self.desk.start().unwrap_or("HEAD");
        let (mut others, mut done) = (String::new(), String::new());
        for taken in taken {
            let (file, by) = (&taken.file, taken.by);
            copy.put_back(start, file).map_err(trouble)?;
            if taken.done {
                done.push_str(&format!("- {file} (pin #{by})\n"));
            } else {
                others.push_str(&format!("- {file} (belongs to pin #{by})\n"));
            }
        }
        let mut parts = Vec::new();
        if !others.is_empty() {
            parts.push(format!(
                "You changed files that belong to other pins. DEVwerft put them back as they are \
                 in the project:\n{others}Solve your order without changing them. If something is \
                 impossible that way, leave it out and say in your report what you need. Do not \
                 commit."
            ));
        }
        if !done.is_empty() {
            // Erst sichern, dann holen. Beides kann etwas für den Agenten übrig lassen.
            let open = match self.commit()? {
                Some(prompt) => Some(prompt),
                None => match self.take_in()? {
                    Some(SyncOutcome::Conflicts { files }) => Some(conflict_prompt(&files)),
                    _ => None,
                },
            };
            parts.push(format!(
                "You changed files that other pins changed too. Those pins finished meanwhile and \
                 their work counts, so your changes to these files are gone:\n{done}Look at the \
                 files as they are now. Only if your order still needs something in them, change \
                 them again on top of that, as little as possible, and keep the work of the other \
                 pins. Do not commit."
            ));
            parts.extend(open);
        }
        Ok(parts.join("\n\n"))
    }

    /// Wo das Projekt gerade steht, falls die Kopie das noch nicht kennt.
    fn tip(&self) -> Result<Option<String>, FlowError> {
        let worktree = self.crew.repo.worktree(self.desk.name()).map_err(trouble)?;
        let Some(base) = worktree.base.filter(|_| worktree.behind > 0) else {
            return Ok(None);
        };
        self.crew
            .repo
            .commit_named(&base)
            .map(Some)
            .map_err(trouble)
    }

    /// Dateien, die im Projekt inzwischen anders sind als am Anfang der Kopie.
    fn newer(&self) -> Result<Vec<String>, FlowError> {
        let (Some(start), Some(tip)) = (self.desk.start(), self.tip()?) else {
            return Ok(Vec::new());
        };
        self.crew.repo.changed_from(start, &tip).map_err(trouble)
    }

    /// Holt den neuen Stand des Projekts in die Kopie. `None`, wenn sie ihn hat.
    fn take_in(&mut self) -> Result<Option<SyncOutcome>, FlowError> {
        let Some(tip) = self.tip()? else {
            return Ok(None);
        };
        let merged = self.copy()?.merge(&tip).map_err(trouble)?;
        // Ab jetzt zählt, was sich gegenüber dem neuen Stand ändert.
        self.desk.compare_with(tip.clone());
        self.crew.office.moved(&tip, &self.desk.aside());
        Ok(Some(merged))
    }

    fn fingerprint(&self, files: &[String]) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.desk.start().hash(&mut hasher);
        for file in files {
            file.hash(&mut hasher);
            fs::read(self.desk.path.join(file)).ok().hash(&mut hasher);
        }
        hasher.finish()
    }

    fn stuck_reason(&self) -> String {
        let red: Vec<&str> = self
            .checks
            .iter()
            .filter(|c| c.why.is_none())
            .filter(|c| matches!(c.outcome, CheckOutcome::Failed | CheckOutcome::TimedOut))
            .map(|c| c.name.as_str())
            .collect();
        format!(
            "Auch nach mehrmaligem Nachbessern sind Prüfungen rot: {}",
            red.join(", ")
        )
    }

    /// Ist in der Kopie gerade ein Merge offen?
    fn merging(&self) -> Result<bool, FlowError> {
        let state = self.copy()?.sync_state().map_err(trouble)?;
        Ok(state.operation == Operation::Merge)
    }

    /// Schließt einen Merge ab, den der Agent gelöst hat, und sichert die Arbeit
    /// im Branch der Kopie. `Some` ist, was ihm noch fehlt.
    fn commit(&mut self) -> Result<Option<String>, FlowError> {
        let copy = self.copy()?;
        let open = copy.sync_state().map_err(trouble)?.conflicts;
        let mut left = Vec::new();
        for file in open {
            // Wer keine Befehle ausführen darf, kann Gelöstes nicht eintragen.
            let text = fs::read(self.desk.path.join(&file)).ok();
            let text = text.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            let unsolved = text.as_deref().is_some_and(|text| {
                parse_conflicts(text)
                    .iter()
                    .any(|part| matches!(part, Segment::Conflict { .. }))
            });
            if unsolved {
                left.push(file);
            } else {
                copy.stage(&[&file]).map_err(trouble)?;
            }
        }
        if !left.is_empty() {
            return Ok(Some(conflict_prompt(&left)));
        }
        let (copies, repo) = (self.crew.copies, self.crew.repo);
        let saved = copies.commit(
            repo,
            self.desk.name(),
            &self.thread.subject(),
            &self.desk.aside(),
        );
        match saved {
            Ok(_) => {}
            Err(CopyError::Git(GitError::Hook { hook, reason })) => {
                return Ok(Some(hook_prompt(&hook, &reason)));
            }
            Err(err) => return Err(trouble(err)),
        }
        if self.merging()? {
            // Vom Merge blieb kein Unterschied übrig, abgeschlossen ist er nicht.
            self.copy()?.continue_operation().map_err(trouble)?;
        }
        Ok(None)
    }

    /// Reste der Einrichtung gehören nicht ins Projekt.
    fn tidy(&self) -> Result<(), FlowError> {
        let copy = self.copy()?;
        let aside = self.desk.aside();
        for change in copy.status().map_err(trouble)? {
            if aside.contains(&change.path) {
                copy.unstage(&[&change.path])
                    .and_then(|()| copy.discard_file(&change.path))
                    .map_err(trouble)?;
            }
        }
        Ok(())
    }

    fn hand_over(&mut self) -> Result<Handover, FlowError> {
        if let Some(prompt) = self.commit()? {
            return Ok(Handover::Back(prompt));
        }
        if !self.merge {
            return Ok(Handover::Over(end(State::Ready, None)));
        }
        let office = self.crew.office;
        office.stage(Stage::Queue);
        let _turn = match office.turn()? {
            Ok(turn) => turn,
            Err(reason) => return Ok(Handover::Over(end(State::Ready, reason))),
        };
        office.stage(Stage::TakingOver);
        if let Some(back) = self.catch_up()? {
            return Ok(Handover::Back(back));
        }
        self.tidy()?;
        let (copies, repo) = (self.crew.copies, self.crew.repo);
        let done = copies.merge(repo, self.desk.name(), &self.thread.subject());
        let over = |state, reason: String| Ok(Handover::Over(end(state, reason)));
        match done {
            Ok(MergeOutcome::Merged { commit, .. }) => Ok(Handover::Over(End {
                commit: Some(commit),
                ..end(State::Done, None)
            })),
            Ok(MergeOutcome::UpToDate) => Ok(Handover::Over(end(State::Done, None))),
            Ok(MergeOutcome::Conflicts { files }) => Ok(Handover::Back(conflict_prompt(&files))),
            Ok(MergeOutcome::Markers { found }) => Ok(Handover::Back(
                unresolved(&found).map(|f| f.output).unwrap_or_default(),
            )),
            Ok(MergeOutcome::Secrets { files }) => over(
                State::Stuck,
                format!(
                    "In den Commits stecken Dateien, die geheim bleiben sollen: {}",
                    files.join(", ")
                ),
            ),
            Ok(MergeOutcome::Unsaved { files, .. }) => Ok(Handover::Over(End {
                unsaved: files,
                ..end(
                    State::Ready,
                    "Im Projektordner liegen ungesicherte Änderungen.".to_string(),
                )
            })),
            // Zum Beispiel ist im Projekt gerade ein anderer Branch aktiv.
            Err(err) => over(State::Ready, err.to_string()),
        }
    }

    /// Holt den neuen Stand des Projekts in die Kopie und prüft ihn dort.
    fn catch_up(&mut self) -> Result<Option<String>, FlowError> {
        match self.take_in()? {
            None => return Ok(None),
            Some(SyncOutcome::Conflicts { files }) => return Ok(Some(conflict_prompt(&files))),
            Some(_) => {}
        }
        let files = self.changes()?;
        if files.is_empty() {
            return Ok(None);
        }
        let back = self.examine(&files)?;
        self.crew.office.stage(Stage::TakingOver);
        Ok(back)
    }
}

fn notes_prompt(notes: &[String]) -> String {
    format!(
        "New message about your order. It takes precedence where it differs:\n<message>\n{}\n\
         </message>\nCarry on with your work accordingly. Then write the whole report again, \
         same form as before. Do not commit.",
        notes.join("\n\n")
    )
}

fn conflict_prompt(files: &[String]) -> String {
    format!(
        "Meanwhile the project moved on. DEVwerft is merging its new state into your copy and \
         these files conflict:\n- {}\nResolve each conflict in the files so that the intent of \
         both sides survives, and remove all conflict markers. Do not commit, abort or reset; \
         DEVwerft finishes the merge.",
        files.join("\n- ")
    )
}

fn hook_prompt(hook: &str, reason: &str) -> String {
    format!(
        "The project's Git hook \"{hook}\" refused the commit of your work. Fix what it complains \
         about. Do not commit and do not change the hook.\n<feedback>\n{reason}\n</feedback>"
    )
}

fn follow_up(failures: &[CheckResult], secrets: &[String]) -> String {
    let mut text = String::new();
    if !failures.is_empty() {
        text.push_str(&format!(
            "DEVwerft checked your work and this failed. Fix the cause. Do not weaken, skip or \
             delete tests and do not disable lints. Do not commit.\n<feedback>\n{}\n</feedback>\n",
            failure_report(failures)
        ));
    }
    if !secrets.is_empty() {
        text.push_str(&remove_secrets(&secrets.join("\n")));
    }
    text
}

/// Entfernt die Kopie eines verworfenen Threads samt ihrer Arbeit.
pub fn discard(copies: &Copies, repo: &Repo, thread: &Thread) -> Result<(), CopyError> {
    let Some(place) = &thread.place else {
        return Ok(());
    };
    // Vielleicht hat der Mensch sie schon selbst entfernt.
    if repo.worktree(&place.name).is_err() {
        return Ok(());
    }
    copies.remove(repo, &place.name, None)
}

/// Räumt die Kopie eines fertigen Threads weg, falls es sie noch gibt.
pub fn sweep(copies: &Copies, repo: &Repo, name: &str) {
    if repo.worktree(name).is_ok()
        && let Err(err) = copies.remove(repo, name, None)
    {
        diagnostics::fault("Arbeitskopie eines fertigen Pins nicht entfernt", err);
    }
}
