//! Stellt ein fertiges Produkt auf eine neue Hauptversion um (ADR-0141): in einer
//! Arbeitskopie, mit dem Ablauf aus [`crate::upgrade`]. In den Hauptstand kommt
//! das Ergebnis nur, wenn dort alle aufgehobenen Klickwege klappen. Bricht sie ab,
//! bleibt die Kopie und es geht dort weiter (ADR-0157).

use std::fs;
use std::path::{Path, PathBuf};

use super::demonstrate::harm;
use super::model::Journey;
use super::travel::repo_dir;
use super::trouble::Trouble;
use super::workshop::{Built, CrewEvent, PackageRules, Workshop, failed, git, settle_repo};
use crate::care::{
    DirRunner, Inspector, PackageGate, UpdateKind, can_raise, check_outdated, detect_projects,
    manifests_naming,
};
use crate::copies::Copies;
use crate::diagnostics;
use crate::flow::{Agent, AgentReply, AgentStep, Checker, FlowError, Memory, SystemChecker};
use crate::forge::HttpClient;
use crate::git::Repo;
use crate::harness::HarnessKind;
use crate::hunt::Answer;
use crate::proof::Alarm;
use crate::sandbox;
use crate::trial::kept;
use crate::upgrade::{Checkpoint, CheckpointFile, Desk, Ending, Jump, Tools, upgrade};

/// Merkt sich im Git-Ordner die Kopie, solange es sie gibt.
const MARK: &str = "devwerft-umstellung";

/// Macht einen Agenten in einer Arbeitskopie bereit.
type AgentIn<'a> = dyn Fn(HarnessKind, &Path) -> Result<Box<dyn Agent>, String> + 'a;

/// Was es für die Arbeit neben dem Produkt braucht.
#[derive(Clone, Copy)]
pub struct Annex<'a> {
    pub copies: &'a Copies,
    pub agent: &'a AgentIn<'a>,
    /// Holt die Umstiegsanleitungen.
    pub guides: &'a dyn HttpClient,
}

/// Merkt sich, warum der Agent nicht weiterkonnte. Der Ablauf selbst gibt nur
/// einen Satz weiter, hier zählt aber, ob es später von selbst weitergeht.
struct Heard {
    inner: Box<dyn Agent>,
    trouble: Option<Trouble>,
}

impl Agent for Heard {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let result = self.inner.run(step, activity);
        self.trouble = match &result {
            Err(err) => Some(err.clone().into()),
            Ok(reply) if !reply.success => Some(super::classify(&reply.summary)),
            Ok(_) => None,
        };
        result
    }

    fn memory(&self) -> Memory {
        self.inner.memory()
    }

    fn recall(&mut self, memory: &Memory) {
        self.inner.recall(memory);
    }

    fn forget(&mut self) {
        self.inner.forget();
    }
}

fn tip(root: &Path, name: &str) -> Result<String, Trouble> {
    git(root, &["rev-parse", name])
}

impl<R: DirRunner + Clone> Workshop<'_, R> {
    /// Bausteine, die es in einer neuen Hauptversion gibt und die sich umstellen
    /// lassen.
    pub(super) fn find_majors(&self) -> Vec<Jump> {
        let PackageRules { http, cooldown } = self.supplies.packages;
        let inspector =
            Inspector::new(http, cooldown, chrono::Utc::now()).with_registries_of(&self.root);
        let mut jumps = Vec::new();
        for project in detect_projects(&self.root) {
            if !can_raise(project.ecosystem) {
                continue;
            }
            // Ohne Netz oder Werkzeug sieht die nächste Pflege nach.
            let list = check_outdated(&self.root, &project, &self.runner, &inspector);
            for new in list.unwrap_or_default() {
                let fits = new.kind == UpdateKind::Major
                    && new.ready_on.is_none()
                    // Reine Beschreibungen gehen mit ihrem Paket mit.
                    && !new.name.starts_with("@types/")
                    && !manifests_naming(&self.root, &project, &new.name).is_empty();
                if fits {
                    jumps.push(Jump {
                        project: project.clone(),
                        name: new.name,
                        current: new.current,
                        target: new.target,
                    });
                }
            }
        }
        jumps
    }

    pub(super) fn switch_over(&mut self, journey: &Journey, jump: &Jump) -> Result<Built, Trouble> {
        let annex = (self.supplies.annex)
            .ok_or_else(|| failed("Hier lässt sich das Produkt nicht in einer Kopie umstellen."))?;
        let repo = self.repo()?;
        let mark = repo_dir(&self.root)?.join(MARK);
        let worker = journey.cover.unwrap_or(journey.harness);
        let base = Some(journey.base.as_str());
        let begun = self.begun().load().filter(|kept| kept.is_for(jump));
        let again = begun.and_then(|kept| {
            Desk::reopen(annex.copies, &repo, &kept, base)
                .map_err(|err| diagnostics::fault("Umstellung beginnt neu", err))
                .ok()
                .map(|desk| (desk, kept))
        });
        let (mut desk, kept) = match again {
            Some((desk, kept)) => (desk, Some(kept)),
            None => {
                self.drop_annex()?;
                let desk = Desk::open(annex.copies, &repo, jump, worker.program(), base)
                    .map_err(failed)?;
                if let Err(err) = crate::storage::write_atomic(&mark, desk.name.as_bytes()) {
                    diagnostics::fault("Kopie einer Umstellung nicht vermerkt", err);
                }
                (desk, None)
            }
        };
        let (name, branch) = (desk.name.clone(), desk.branch.clone());
        let result = self.beside(journey, jump, annex, worker, &mut desk, kept);
        // Es lag nicht an der Umstellung, der nächste Anlauf macht hier weiter. Endet
        // gerade die App, sagt ein Fehlschlag nichts.
        if let Err(trouble) = &result
            && (sandbox::ending() || !matches!(trouble, Trouble::Failed(_)))
            && self.begun().load().is_some()
        {
            return Err(trouble.clone());
        }
        self.begun().clear();
        // Der Branch bleibt nur, wenn er gleich übernommen wird.
        let title = jump.title();
        let keep = result.is_ok().then_some(title.as_str());
        let removed = annex.copies.remove(&repo, &name, keep).map_err(failed);
        // Ihr Name kann danach einer anderen Kopie gehören.
        if removed.is_ok() {
            let _ = fs::remove_file(&mark);
        }
        let proven = result?;
        removed?;
        // Übernommen wird genau der Stand, der ausprobiert wurde.
        if tip(&self.root, &branch)? != proven {
            git(&self.root, &["branch", "--force", &branch, &proven])?;
        }
        self.keep_data();
        let adopted = repo
            .switch_branch(&branch)
            .map_err(failed)
            .and_then(|()| self.adopt(&journey.base, &branch, &branch));
        if adopted.is_err() {
            repo.abandon_branch(&branch, &journey.base)
                .map_err(failed)?;
        }
        Ok(Built {
            light: None,
            commit: adopted?,
            summary: title,
        })
    }

    /// Der Zwischenstand der angefangenen Umstellung.
    fn begun(&self) -> CheckpointFile<PathBuf> {
        CheckpointFile(self.supplies.draft.with_extension("umbau.json"))
    }

    /// Wie weit die angefangene Umstellung schon war.
    pub(super) fn annex_reached(&self, jump: &Jump) -> usize {
        let kept = self.begun().load().filter(|kept| kept.is_for(jump));
        kept.map_or(0, |kept| kept.reached())
    }

    /// Räumt die Kopie einer Umstellung weg, die niemand mehr fortsetzt.
    pub(super) fn drop_annex(&self) -> Result<(), Trouble> {
        self.begun().clear();
        let mark = repo_dir(&self.root)?.join(MARK);
        if let (Some(annex), Ok(name)) = (self.supplies.annex, fs::read_to_string(&mark)) {
            let _ = annex.copies.remove(&self.repo()?, name.trim(), None);
            let _ = fs::remove_file(&mark);
        }
        Ok(())
    }

    /// Stellt in der Kopie um und probiert dort alles aus. Gibt den Commit
    /// zurück, für den das gilt.
    fn beside(
        &mut self,
        journey: &Journey,
        jump: &Jump,
        annex: Annex<'_>,
        worker: HarnessKind,
        desk: &mut Desk<'_>,
        kept: Option<Checkpoint>,
    ) -> Result<String, Trouble> {
        let root = desk.root.clone();
        let agent = (annex.agent)(worker, &root).map_err(Trouble::Agent)?;
        desk.set_aside().map_err(failed)?;
        let mut agent = Heard {
            inner: agent,
            trouble: None,
        };
        let start = tip(&self.root, &journey.base)?;
        let PackageRules { http, cooldown } = self.supplies.packages;
        let inspector =
            Inspector::new(http, cooldown, chrono::Utc::now()).with_registries_of(&root);
        let checker = SystemChecker::new(&root, self.runner.clone())
            .guarded(PackageGate::new(&root, http, cooldown));
        let setup = annex.copies.setup_commands(&self.repo()?).map_err(failed)?;
        let begun = self.begun();
        let emit = &mut *self.emit;
        let state = upgrade(
            desk,
            jump,
            Tools {
                agent: &mut agent,
                checker: &checker,
                runner: &self.runner,
                inspector: &inspector,
                http: annex.guides,
                setup,
                answer: match journey.language.as_str() {
                    "en" => Answer::En,
                    _ => Answer::De,
                },
                cancel: self.supplies.cancel,
                keep: &mut |checkpoint| begun.save(checkpoint),
            },
            kept,
            &mut |state| {
                if let Some(stage) = state.stage {
                    emit(CrewEvent::Overhaul { stage });
                }
            },
        );
        match state.ending {
            Some(Ending::Done) => {}
            Some(Ending::Stopped { reason, detail }) => {
                self.stopped()?;
                if let Some(trouble) = agent.trouble
                    && !matches!(trouble, Trouble::Failed(_))
                {
                    return Err(trouble);
                }
                // Etwa beim Laden der Bausteine.
                return Err(match super::classify(&detail) {
                    Trouble::Network(message) => Trouble::Network(message),
                    _ => Trouble::Failed(reason),
                });
            }
            Some(Ending::Cancelled) | None => return Err(Trouble::Cancelled),
        }
        // Danach gefragt wurde der Agent schon. Wer nicht programmiert, kann nicht
        // beurteilen, ob es ohne diesen Test geht.
        let lost: Vec<&str> = state.alarms.iter().map(shown).collect();
        if !lost.is_empty() {
            return Err(failed(format!(
                "Dabei wären eigene Prüfungen des Produkts verloren gegangen: {}",
                lost.join(", ")
            )));
        }
        self.catch_up(journey, &root, &start, &checker)?;
        self.proven(journey, &root)?;
        tip(&root, "HEAD")
    }

    /// Hat der Mensch das Produkt inzwischen selbst geändert, kommt das in die
    /// Kopie und wird mit geprüft.
    fn catch_up(
        &self,
        journey: &Journey,
        copy: &Path,
        start: &str,
        checker: &dyn Checker,
    ) -> Result<(), Trouble> {
        settle_repo(&self.repo()?, &self.root, &journey.base)?;
        let now = tip(&self.root, &journey.base)?;
        if now == start {
            return Ok(());
        }
        git(copy, &["merge", "--no-edit", "--quiet", &now]).map_err(|_| {
            failed("Du hast das Produkt währenddessen geändert, beides passt nicht zusammen.")
        })?;
        for check in checker.checks() {
            self.stopped()?;
            let result = checker.run(&check);
            if result.failed() {
                return Err(failed(format!(
                    "Zusammen mit deinen Änderungen sind Prüfungen rot: {}",
                    result.name
                )));
            }
        }
        // Prüfungen lassen manchmal etwas liegen, das gehört nicht dazu.
        let left = Repo::open(copy).and_then(|r| r.status()).map_err(failed)?;
        if !left.is_empty() {
            git(copy, &["reset", "--hard", "--quiet"])?;
        }
        Ok(())
    }

    /// Spielt in der Kopie alle aufgehobenen Klickwege durch.
    fn proven(&mut self, journey: &Journey, copy: &Path) -> Result<(), Trouble> {
        // Aus dem Hauptstand, nicht aus der Kopie: Dort hat ein Agent gearbeitet.
        let routes = kept(&self.root).map_err(failed)?;
        if routes.is_empty() || self.supplies.show.is_none() {
            return Err(failed(
                "Es gibt keine aufgehobenen Klickwege, mit denen sich das Ergebnis prüfen ließe.",
            ));
        }
        let after = self.watch(journey, copy, &routes, &[])?;
        if after.unseen.is_some() {
            return Err(failed(
                "Nach der Umstellung ließ sich das Produkt nicht ausprobieren.",
            ));
        }
        let known = journey.trial.as_ref().map_or(&[][..], |t| &t.faults);
        let harm = harm(known, &after);
        let mut broken = harm.features;
        for route in &routes {
            let tried = after.tried.iter().any(|t| t.route.feature == route.feature);
            if !tried && !broken.contains(&route.feature) {
                broken.push(route.feature.clone());
            }
        }
        if !broken.is_empty() {
            return Err(failed(format!(
                "Nach der Umstellung klappte nicht mehr: {}",
                broken.join(", ")
            )));
        }
        if after.leaked || !harm.faults.is_empty() {
            return Err(failed("Nach der Umstellung meldete das Produkt Fehler."));
        }
        Ok(())
    }
}

fn shown(alarm: &Alarm) -> &str {
    alarm.name.as_deref().unwrap_or(&alarm.path)
}
