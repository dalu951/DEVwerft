//! Der Ablauf selbst. Die Reihenfolge gibt DEVwerft vor, der Agent plant und
//! ändert. Ob es geklappt hat, entscheiden die Prüfungen und die Suche nach
//! Resten, nie seine Worte.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::brief::{self, Look, Partner, Plan};
use super::guide::{Leap, find as find_guide};
use super::{CheckNote, Companion, Ending, Hit, Jump, Stage, State, Step, finds};
use crate::care::{
    DirRunner, Ecosystem, Inspector, RaiseError, Snapshot, Want, compatible, locked_version,
    manifests_naming, raise, relock, scan_secrets, snapshot,
};
use crate::ciwatch::log_excerpt;
use crate::copies::{Copies, CopyError};
use crate::flow::{
    Agent, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, FlowError, Memory,
    Phase, limit_hint, remove_secrets,
};
use crate::forge::HttpClient;
use crate::git::{FileSince, GitError, Repo};
use crate::hunt::Answer;
use crate::proof::{compare, inventory, losses, none_ran};

/// So oft darf der Agent nach roten Prüfungen nachbessern.
const FIXES: usize = 4;
/// So oft darf er Reste entfernen.
const SWEEPS: usize = 2;
/// So oft fragt DEVwerft nach Paketen, die mit müssen.
const CONFLICTS: usize = 2;
const MAX_OUTPUT: usize = 8000;

/// Die Arbeitskopie, in der alles stattfindet.
pub struct Desk<'a> {
    copies: &'a Copies,
    repo: &'a Repo,
    pub name: String,
    pub branch: String,
    /// Branch, von dem die Kopie ausgeht.
    pub base: Option<String>,
    /// Ordner der Kopie.
    pub root: PathBuf,
    start: String,
    /// Was die Einrichtung des Agenten in die Kopie legt. Es gehört nicht zur
    /// Umstellung.
    aside: Vec<String>,
}

impl<'a> Desk<'a> {
    /// `from` ist der Branch, von dem es losgeht, sonst der jetzige Stand. Es
    /// kommen keine Geheimdateien mit: Der Agent liest fremde Texte.
    pub fn open(
        copies: &'a Copies,
        repo: &'a Repo,
        jump: &Jump,
        agent: &str,
        from: Option<&str>,
    ) -> Result<Self, CopyError> {
        let title = format!("{} {}", jump.name, jump.target);
        let made = copies.create_bare_from(repo, &title, agent, from)?.worktree;
        let start = Repo::open(&made.path)?
            .log(1)?
            .into_iter()
            .next()
            .map(|commit| commit.id)
            .unwrap_or_default();
        Ok(Self {
            copies,
            repo,
            name: made.name,
            branch: made.branch,
            base: made.base,
            root: made.path,
            start,
            aside: Vec::new(),
        })
    }

    /// Was jetzt schon anders ist, kommt in keinen Commit und ist am Ende
    /// wieder weg.
    pub fn set_aside(&mut self) -> Result<(), GitError> {
        self.aside = self.repo.worktree(&self.name)?.changes;
        Ok(())
    }

    /// Git stellt den alten Stand her, dann stimmen auch die Zeilenenden.
    fn tidy(&self) {
        let (Ok(repo), Ok(now)) = (Repo::open(&self.root), self.changes()) else {
            return;
        };
        for file in now.iter().filter(|f| self.aside.contains(&f.path)) {
            let _ = repo
                .unstage(&[&file.path])
                .and_then(|()| repo.discard_file(&file.path));
        }
    }

    /// Alles, was seit Beginn anders ist, gesichert oder nicht.
    fn changes(&self) -> Result<Vec<FileSince>, GitError> {
        Repo::open(&self.root)?.since(&self.start)
    }
}

/// Womit gearbeitet wird.
pub struct Tools<'a, R: DirRunner> {
    pub agent: &'a mut dyn Agent,
    pub checker: &'a dyn Checker,
    pub runner: &'a R,
    pub inspector: &'a Inspector<'a>,
    pub http: &'a dyn HttpClient,
    /// Befehle, die die Kopie startklar machen.
    pub setup: Vec<Vec<String>>,
    /// Sprache, in der der Agent dem Menschen berichtet.
    pub answer: Answer,
    pub cancel: &'a AtomicBool,
}

/// Stellt um und liefert den letzten Stand, immer mit einem Ende.
pub fn upgrade<'a, R: DirRunner>(
    desk: &'a Desk<'a>,
    jump: &Jump,
    tools: Tools<'a, R>,
    on: &mut dyn FnMut(&State),
) -> State {
    let mut run = Run {
        desk,
        jump: jump.clone(),
        tools,
        on,
        state: State::default(),
        green: Vec::new(),
        results: Vec::new(),
        raised: Vec::new(),
        locked: Vec::new(),
        installed: None,
        refused: None,
    };
    let ending = match run.steps() {
        Ok(()) => Ending::Done,
        Err(Stop::Flow(FlowError::Cancelled)) => Ending::Cancelled,
        // Angehaltene Programme melden sich als Fehler.
        Err(_) if run.tools.cancel.load(Ordering::Relaxed) => Ending::Cancelled,
        Err(Stop::Flow(err)) => Ending::Stopped {
            reason: err.to_string(),
            detail: String::new(),
        },
        Err(Stop::Halt { reason, detail }) => Ending::Stopped { reason, detail },
    };
    desk.tidy();
    run.state.stage = None;
    run.state.ending = Some(ending);
    (run.on)(&run.state);
    run.state
}

enum Stop {
    Halt { reason: String, detail: String },
    Flow(FlowError),
}

impl From<FlowError> for Stop {
    fn from(err: FlowError) -> Self {
        Stop::Flow(err)
    }
}

impl From<GitError> for Stop {
    fn from(err: GitError) -> Self {
        halt(err.to_string(), "")
    }
}

impl From<CopyError> for Stop {
    fn from(err: CopyError) -> Self {
        halt(err.to_string(), "")
    }
}

fn halt(reason: impl Into<String>, detail: impl Into<String>) -> Stop {
    Stop::Halt {
        reason: reason.into(),
        detail: detail.into(),
    }
}

fn broken(name: &str, output: impl Into<String>) -> CheckResult {
    CheckResult {
        name: name.into(),
        outcome: CheckOutcome::Failed,
        output: output.into(),
        count: None,
    }
}

fn names(results: &[CheckResult]) -> String {
    results
        .iter()
        .map(|r| r.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn output(results: &[CheckResult]) -> String {
    results
        .iter()
        .map(|r| format!("{}\n{}", r.name, r.output))
        .collect::<Vec<_>>()
        .join("\n\n")
}

struct Run<'a, 'b, R: DirRunner> {
    desk: &'a Desk<'a>,
    jump: Jump,
    tools: Tools<'a, R>,
    on: &'b mut dyn FnMut(&State),
    state: State,
    /// Prüfungen, die vorher grün waren.
    green: Vec<String>,
    results: Vec<CheckResult>,
    raised: Vec<Want>,
    /// Manifeste und Sperrdateien, wie DEVwerft sie zuletzt gesehen hat.
    locked: Snapshot,
    /// Dieselben zur Zeit der letzten Einrichtung.
    installed: Option<Snapshot>,
    /// Ein Hook hat den letzten Commit abgelehnt.
    refused: Option<CheckResult>,
}

impl<R: DirRunner> Run<'_, '_, R> {
    fn begin(&mut self, stage: Stage) -> Result<(), Stop> {
        self.going()?;
        self.state.stage = Some(stage);
        (self.on)(&self.state);
        Ok(())
    }

    fn going(&self) -> Result<(), Stop> {
        if self.tools.cancel.load(Ordering::Relaxed) {
            return Err(FlowError::Cancelled.into());
        }
        Ok(())
    }

    fn steps(&mut self) -> Result<(), Stop> {
        self.set_up()?;
        self.measure()?;
        let plan = self.plan()?;
        self.raise(plan.companions)?;
        self.change()?;
        self.verify()?;
        self.ask_about_tests()?;
        self.sweep()?;
        self.note_tests()
    }

    /// Fragt den Agenten. Gibt er auf, endet der Ablauf mit seinem Grund.
    fn ask(&mut self, prompt: String, read_only: bool) -> Result<String, Stop> {
        self.going()?;
        let phase = if read_only {
            Phase::Plan
        } else {
            Phase::Implement
        };
        let step = AgentStep {
            phase,
            prompt,
            read_only,
        };
        let reply = self.tools.agent.run(&step, &mut |_, _| {})?;
        self.going()?;
        if !reply.success {
            return Err(halt("Der Agent hat abgebrochen.", reply.summary.trim()));
        }
        match brief::gave_up(&reply.summary) {
            Some(why) => Err(halt("Der Agent kommt nicht weiter.", why)),
            None => Ok(reply.summary),
        }
    }

    /// Fragt nach einem JSON-Objekt mit dem Feld `key`, notfalls zweimal.
    fn ask_for<T: serde::de::DeserializeOwned>(
        &mut self,
        prompt: String,
        key: &str,
    ) -> Result<T, Stop> {
        let reply = self.ask(prompt, true)?;
        if let Some(found) = brief::read(&reply, key) {
            return Ok(found);
        }
        let reply = self.ask(brief::not_readable(key), true)?;
        brief::read(&reply, key)
            .ok_or_else(|| halt("Die Antwort des Agenten war nicht lesbar.", reply))
    }

    fn set_up(&mut self) -> Result<(), Stop> {
        self.begin(Stage::SettingUp)?;
        let jump = &self.jump;
        if manifests_naming(&self.desk.root, &jump.project, &jump.name).is_empty() {
            return Err(halt(
                format!(
                    "„{}“ steht im neuesten Stand nicht in den Abhängigkeiten.",
                    jump.name
                ),
                "",
            ));
        }
        if let Some(version) = locked_version(&self.desk.root, &jump.project, &jump.name) {
            if compatible(&jump.target, &version) {
                return Err(halt(
                    format!(
                        "Der neueste Stand nutzt „{}“ schon in {version}.",
                        jump.name
                    ),
                    "",
                ));
            }
            self.jump.current = version;
        }
        if let Some(failed) = self.install()? {
            return Err(halt(
                format!(
                    "Die Arbeitskopie ließ sich nicht einrichten: {}",
                    failed.name
                ),
                failed.output,
            ));
        }
        Ok(())
    }

    /// Installiert, was in den Sperrdateien steht. Ein Fehler ist das Ergebnis.
    fn install(&mut self) -> Result<Option<CheckResult>, Stop> {
        let desk = self.desk;
        let mut commands: Vec<(PathBuf, Vec<String>)> = self
            .tools
            .setup
            .iter()
            .map(|words| (desk.root.clone(), words.clone()))
            .collect();
        if commands.is_empty() {
            commands = own_python(&desk.root, &self.jump);
        }
        for (dir, words) in commands {
            self.going()?;
            let Some((program, args)) = words.split_first() else {
                continue;
            };
            let shown = words.join(" ");
            // `./einrichten.sh` meint die Datei in der Arbeitskopie.
            let program = if program.contains('/') {
                dir.join(program).display().to_string()
            } else {
                program.clone()
            };
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let output = match self.tools.runner.run_in(&dir, &program, &args) {
                Ok(out) if out.success => continue,
                Ok(out) => format!("{}\n{}", out.stdout.trim(), out.stderr.trim()),
                Err(err) => err.to_string(),
            };
            self.going()?;
            return Ok(Some(broken(&shown, log_excerpt(output.trim(), MAX_OUTPUT))));
        }
        self.locked = snapshot(&desk.root, &self.jump.project);
        self.installed = Some(self.locked.clone());
        Ok(None)
    }

    fn run_checks(&mut self) -> Result<Vec<(Check, CheckResult)>, Stop> {
        let mut results = Vec::new();
        for check in self.tools.checker.checks() {
            self.going()?;
            let result = self.tools.checker.run(&check);
            results.push((check, result));
        }
        self.going()?;
        Ok(results)
    }

    /// Prüft vor der Umstellung. Ohne grüne Prüfung ließe sich danach nicht
    /// sagen, ob es geklappt hat.
    fn measure(&mut self) -> Result<(), Stop> {
        self.begin(Stage::Baseline)?;
        let results = self.run_checks()?;
        self.state.before = results.iter().map(|(_, r)| note(r)).collect();
        let red: Vec<CheckResult> = results
            .iter()
            .filter(|(check, r)| check.kind != CheckKind::Lint && r.failed())
            .map(|(_, r)| r.clone())
            .collect();
        if !red.is_empty() {
            return Err(halt(
                format!(
                    "Schon vor der Umstellung sind Prüfungen rot: {}{}",
                    names(&red),
                    limit_hint(&red)
                ),
                output(&red),
            ));
        }
        let passed = |kinds: &[CheckKind]| {
            results
                .iter()
                .any(|(c, r)| kinds.contains(&c.kind) && r.outcome == CheckOutcome::Passed)
        };
        if !passed(&[CheckKind::Test, CheckKind::Types, CheckKind::Build]) {
            return Err(halt(
                "Keine Prüfung des Projekts zeigt, ob nach der Umstellung noch alles läuft. \
                 Dafür braucht es Tests, eine Typprüfung oder einen Build.",
                "",
            ));
        }
        self.state.untested = !results.iter().any(|(c, r)| {
            c.kind == CheckKind::Test
                && r.outcome == CheckOutcome::Passed
                && r.count.is_none_or(|count| count.ran > 0)
        });
        self.green = results
            .into_iter()
            .filter(|(_, r)| r.outcome == CheckOutcome::Passed)
            .map(|(_, r)| r.name)
            .collect();
        Ok(())
    }

    fn plan(&mut self) -> Result<Plan, Stop> {
        self.begin(Stage::Reading)?;
        let root = &self.desk.root;
        let ecosystem = self.jump.project.ecosystem;
        self.state.finds = finds::uses(
            root,
            &self.desk.aside,
            &self.jump.project.dir,
            ecosystem,
            &self.jump.name,
        );
        let guide = find_guide(
            self.tools.http,
            &Leap {
                ecosystem,
                name: &self.jump.name,
                from: &self.jump.current,
                to: &self.jump.target,
            },
            &self.state.finds,
        );
        self.state.origins.clone_from(&guide.origins);
        self.state.left_out = guide.left_out;
        self.state.hidden.clone_from(&guide.hidden);

        self.begin(Stage::Planning)?;
        let mut prompt = brief::plan(&self.jump, &self.state.finds, &guide, self.tools.answer);
        if let Some(note) = self.desk.copies.note(&self.desk.root) {
            prompt = format!("{note}\n\n{prompt}");
        }
        let plan: Plan = self.ask_for(prompt, "steps")?;
        if let Some(why) = given(&plan.blocked) {
            return Err(halt("Der Agent rät von der Umstellung ab.", why));
        }
        self.state.summary = plan.summary.trim().to_string();
        self.state.steps = plan.steps();
        self.state.old = plan
            .old(&self.jump.name)
            .into_iter()
            // Was jetzt nirgends steht, kann auch nicht übrig bleiben.
            .filter(|old| {
                finds::leftovers(&self.desk.root, &self.desk.aside, std::slice::from_ref(old)).total
                    > 0
            })
            .collect();
        self.state.old_total =
            finds::leftovers(&self.desk.root, &self.desk.aside, &self.state.old).total;
        Ok(plan)
    }

    /// Mitläufer mit einer Version, die die Wartefrist hinter sich hat.
    fn partners(&self, named: &[Partner]) -> Result<Vec<Want>, Stop> {
        let (project, inspector) = (&self.jump.project, self.tools.inspector);
        let mut wants: Vec<Want> = Vec::new();
        for partner in named {
            let name = partner.name.trim();
            if name == self.jump.name
                || wants.iter().any(|w| w.name == name)
                || manifests_naming(&self.desk.root, project, name).is_empty()
            {
                continue;
            }
            let unreachable = |err: crate::care::DepsError| halt(err.to_string(), "");
            let wished = match given(&partner.version) {
                Some(v)
                    if inspector
                        .is_ripe(project.ecosystem, name, &v)
                        .map_err(unreachable)? =>
                {
                    Some(v)
                }
                _ => inspector
                    .ripe(project.ecosystem, name)
                    .map_err(unreachable)?,
            };
            if let Some(target) = wished {
                wants.push(Want {
                    name: name.to_string(),
                    target,
                });
            }
        }
        Ok(wants)
    }

    fn raise(&mut self, mut named: Vec<Partner>) -> Result<(), Stop> {
        self.begin(Stage::Raising)?;
        let mut asked = 0;
        loop {
            let partners = self.partners(&named)?;
            let mut wants = vec![Want {
                name: self.jump.name.clone(),
                target: self.jump.target.clone(),
            }];
            wants.extend(partners.iter().cloned());
            let result = raise(
                &self.desk.root,
                &self.jump.project,
                &wants,
                self.tools.runner,
                self.tools.inspector,
            );
            self.going()?;
            match result {
                Ok(()) => {
                    self.raised = wants;
                    self.state.companions = partners
                        .into_iter()
                        .map(|w| Companion {
                            name: w.name,
                            version: w.target,
                        })
                        .collect();
                    break;
                }
                Err(RaiseError::Conflict(output)) if asked < CONFLICTS => {
                    asked += 1;
                    let plan: Plan =
                        self.ask_for(brief::conflict(&self.jump, &output), "companions")?;
                    if let Some(why) = given(&plan.blocked) {
                        return Err(halt("Der Agent rät von der Umstellung ab.", why));
                    }
                    named = plan.companions;
                }
                Err(RaiseError::Conflict(output)) => {
                    return Err(halt("Es gibt keine Versionen, die zusammenpassen.", output));
                }
                Err(err) => return Err(halt(err.to_string(), "")),
            }
        }
        if let Some(held) = self.tools.checker.gate()?.filter(CheckResult::failed) {
            return Err(halt(
                "Die neue Version bringt Pakete mit, die DEVwerft noch zurückhält.",
                held.name,
            ));
        }
        self.locked = snapshot(&self.desk.root, &self.jump.project);
        self.save(&format!(
            "chore(deps): {} auf {} anheben",
            self.jump.name, self.jump.target
        ))
    }

    /// Ein Schritt nach dem anderen, jeder in einem eigenen Commit.
    fn change(&mut self) -> Result<(), Stop> {
        if self.state.steps.is_empty() {
            return Ok(());
        }
        self.begin(Stage::Checking)?;
        // Was jetzt bricht, zeigt dem Agenten, worum es geht.
        let failures = self.examine()?;
        for at in 0..self.state.steps.len() {
            self.begin(Stage::Changing)?;
            let shown: &[CheckResult] = if at == 0 { &failures } else { &[] };
            let prompt = brief::step(&self.jump, &self.state.steps, at, shown, self.tools.answer);
            self.ask(prompt, false)?;
            self.keep_secrets_out()?;
            let title = self.state.steps[at].title.clone();
            self.save(&format!("refactor(deps): {title}"))?;
            mark_done(&mut self.state.steps, at);
        }
        Ok(())
    }

    /// Sichert, was offen ist. Lehnt ein Hook ab, erfährt es der Agent mit den
    /// Prüfungen: Mitten in der Umstellung darf das noch vorkommen.
    fn save(&mut self, message: &str) -> Result<(), Stop> {
        match self
            .desk
            .copies
            .commit(self.desk.repo, &self.desk.name, message, &self.desk.aside)
        {
            Ok(_) => self.refused = None,
            Err(CopyError::Git(GitError::Hook { hook, reason })) => {
                self.refused = Some(broken(&format!("Hook {hook}"), reason));
            }
            Err(err) => return Err(err.into()),
        }
        Ok(())
    }

    /// Neue Stellen, die wie Zugangsdaten aussehen.
    fn secrets(&self) -> Result<Vec<String>, Stop> {
        let mut found = Vec::new();
        for file in self.desk.changes()? {
            let Some(after) = &file.after else { continue };
            let old = scan_secrets(&file.path, file.before.as_deref().unwrap_or_default());
            for secret in scan_secrets(&file.path, after) {
                let known = old
                    .iter()
                    .any(|o| o.rule == secret.rule && o.preview == secret.preview);
                if !known {
                    found.push(format!("{}:{} ({})", secret.file, secret.line, secret.rule));
                }
            }
        }
        Ok(found)
    }

    fn keep_secrets_out(&mut self) -> Result<(), Stop> {
        let found = self.secrets()?;
        if found.is_empty() {
            return Ok(());
        }
        self.ask(remove_secrets(&found.join("\n")), false)?;
        let left = self.secrets()?;
        if left.is_empty() {
            return Ok(());
        }
        Err(halt(
            "In der Änderung steht etwas, das wie Zugangsdaten aussieht.",
            left.join("\n"),
        ))
    }

    /// Alles, was vorher grün war und es jetzt nicht ist.
    fn examine(&mut self) -> Result<Vec<CheckResult>, Stop> {
        if let Some(held) = self.tools.checker.gate()?.filter(CheckResult::failed) {
            return Ok(vec![held]);
        }
        let (desk, project) = (self.desk, self.jump.project.clone());
        if snapshot(&desk.root, &project) != self.locked {
            let result = relock(
                &desk.root,
                &project,
                &self.raised,
                self.tools.runner,
                self.tools.inspector,
            );
            self.going()?;
            match result {
                Ok(()) => {}
                Err(RaiseError::Conflict(output)) => {
                    return Ok(vec![broken("Sperrdatei", output)]);
                }
                Err(err) => return Err(halt(err.to_string(), "")),
            }
            if let Some(held) = self.tools.checker.gate()?.filter(CheckResult::failed) {
                return Ok(vec![held]);
            }
            self.locked = snapshot(&desk.root, &project);
        }
        for want in &self.raised {
            let version = locked_version(&desk.root, &project, &want.name);
            if !version.is_some_and(|v| compatible(&want.target, &v)) {
                return Ok(vec![broken(
                    &format!("{} {}", want.name, want.target),
                    format!(
                        "The project must use {} {} again. Put the version in the manifest back.",
                        want.name, want.target
                    ),
                )]);
            }
        }
        if self.installed.as_ref() != Some(&self.locked)
            && let Some(failed) = self.install()?
        {
            return Ok(vec![failed]);
        }
        self.results = self.run_checks()?.into_iter().map(|(_, r)| r).collect();
        self.state.after = self.results.iter().map(note).collect();
        let mut failures: Vec<CheckResult> = Vec::new();
        for name in &self.green {
            match self.results.iter().find(|r| r.name == *name) {
                Some(result) if result.outcome == CheckOutcome::Passed => {}
                Some(result) => failures.push(result.clone()),
                None => failures.push(broken(
                    name,
                    "This check ran before the upgrade and is gone now. Bring it back.",
                )),
            }
        }
        failures.extend(self.refused.clone());
        Ok(failures)
    }

    /// Prüft und lässt nachbessern, bis alles grün ist oder es nicht weitergeht.
    fn verify(&mut self) -> Result<(), Stop> {
        loop {
            self.begin(Stage::Checking)?;
            let failures = self.examine()?;
            if failures.is_empty() {
                return Ok(());
            }
            if self.state.fixes >= FIXES {
                return Err(halt(
                    format!(
                        "Auch nach {FIXES} Nachbesserungen sind Prüfungen rot: {}{}",
                        names(&failures),
                        limit_hint(&failures)
                    ),
                    output(&failures),
                ));
            }
            self.state.fixes += 1;
            self.begin(Stage::Fixing)?;
            let before = self.desk.changes()?;
            self.ask(brief::fix(&failures, self.tools.answer), false)?;
            if self.desk.changes()? == before && self.refused.is_none() {
                return Err(halt(
                    format!(
                        "Der Agent findet keine Lösung für rote Prüfungen: {}",
                        names(&failures)
                    ),
                    output(&failures),
                ));
            }
            self.keep_secrets_out()?;
            self.save("fix(deps): Prüfungen nach der Umstellung reparieren")?;
        }
    }

    /// Verlorene Tests und stummgeschaltete Prüfungen.
    fn note_tests(&mut self) -> Result<(), Stop> {
        let files = self.desk.changes()?;
        let (before, after) = inventory(&files);
        self.state.alarms = compare(&before, &after);
        if !self.state.untested {
            self.state.alarms.extend(none_ran(&self.results));
        }
        self.state.muted = finds::muted(&files);
        Ok(())
    }

    /// Fragt einmal nach. Was danach bleibt, sieht der Mensch.
    fn ask_about_tests(&mut self) -> Result<(), Stop> {
        self.note_tests()?;
        if self.state.alarms.is_empty() && self.state.muted.is_empty() {
            return Ok(());
        }
        self.begin(Stage::Fixing)?;
        let lost = if self.state.alarms.is_empty() {
            String::new()
        } else {
            losses(&self.state.alarms)
        };
        self.ask(
            brief::honest(&lost, &self.state.muted, self.tools.answer),
            false,
        )?;
        self.keep_secrets_out()?;
        self.save("test(deps): Prüfungen nach der Umstellung wiederherstellen")?;
        self.verify()
    }

    /// Sucht Reste, wörtlich und mit frischen Augen, und lässt sie entfernen.
    fn sweep(&mut self) -> Result<(), Stop> {
        let mut sweeps = 0;
        loop {
            self.begin(Stage::Leftovers)?;
            let hits = finds::leftovers(&self.desk.root, &self.desk.aside, &self.state.old);
            // Wer die Änderung gemacht hat, hält sie für fertig.
            let earlier = self.tools.agent.memory();
            self.tools.agent.recall(&Memory::default());
            let prompt = brief::look(&self.jump, &self.state.old, &hits, self.tools.answer);
            let look: Result<Look, Stop> = self.ask_for(prompt, "leftovers");
            self.tools.agent.recall(&earlier);
            let look = look?;

            let (kept, mut open) = look.sort(&hits.hits);
            for rest in &look.leftovers {
                let path = rest.path.trim_start_matches("./");
                let known = open.iter().any(|h| h.path == path && h.line == rest.line);
                if !known && self.desk.root.join(path).is_file() {
                    open.push(Hit {
                        path: path.to_string(),
                        line: rest.line.max(1),
                        text: crate::harness::shorten(&rest.what, 300),
                    });
                }
            }
            self.state.kept = kept;
            self.state.leftovers.clone_from(&open);
            if open.is_empty() {
                return Ok(());
            }
            if sweeps == SWEEPS {
                return Err(halt(
                    "Es stehen noch Stellen der alten Version im Projekt.",
                    "",
                ));
            }
            sweeps += 1;
            self.begin(Stage::Fixing)?;
            self.ask(brief::rest(&open, self.tools.answer), false)?;
            self.keep_secrets_out()?;
            self.save("refactor(deps): Reste der alten Version entfernen")?;
            self.verify()?;
        }
    }
}

fn note(result: &CheckResult) -> CheckNote {
    CheckNote {
        name: result.name.clone(),
        outcome: result.outcome,
    }
}

fn mark_done(steps: &mut [Step], at: usize) {
    if let Some(step) = steps.get_mut(at) {
        step.done = true;
    }
}

/// Agenten schreiben statt `null` gern einen leeren Text.
fn given(text: &Option<String>) -> Option<String> {
    let text = text.as_deref()?.trim();
    (!text.is_empty() && text != "null").then(|| text.to_string())
}

/// Python ohne Sperrdatei: eine eigene Umgebung in der Kopie, damit nichts auf
/// dem Rechner landet.
fn own_python(root: &Path, jump: &Jump) -> Vec<(PathBuf, Vec<String>)> {
    if jump.project.ecosystem != Ecosystem::Python {
        return Vec::new();
    }
    let dir = root.join(&jump.project.dir);
    let mut lists: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|f| f.starts_with("requirements") && f.ends_with(".txt"))
        .collect();
    if lists.is_empty() {
        return Vec::new();
    }
    lists.sort();
    let (python, inside) = if cfg!(windows) {
        ("python", ".venv/Scripts/python.exe")
    } else {
        ("python3", ".venv/bin/python")
    };
    let words = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let mut install = words(&[inside, "-m", "pip", "install", "--quiet"]);
    for list in lists {
        install.extend(["-r".to_string(), list]);
    }
    let mut commands = Vec::new();
    if !dir.join(".venv").exists() {
        commands.push((dir.clone(), words(&[python, "-m", "venv", ".venv"])));
    }
    commands.push((dir, install));
    commands
}
