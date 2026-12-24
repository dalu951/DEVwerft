//! Schranke vor den Prüfungen eines Ablaufs: Bevor Code eines neuen Pakets
//! läuft, muss feststehen, dass es das Paket gibt, dass es alt genug ist und
//! dass es nicht als Schadsoftware gemeldet ist.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use chrono::Utc;

use super::refresh::{before_flag, pin_crates, update_node};
use super::{Cooldown, Held, HoldReason, Inspector, added, explain_all};
use crate::care::ecosystem::{Ecosystem, detect_projects};
use crate::care::lockfiles::{LockedPackage, declared_packages, locked_in, scan_packages};
use crate::care::tool::DirRunner;
use crate::flow::checks::GATE_NAME as NAME;
use crate::flow::{CheckOutcome, CheckResult, FlowError};
use crate::forge::{ForgeError, HttpClient};

/// Was das Projekt an Paketen nutzt.
struct Inventory {
    locked: Vec<LockedPackage>,
    declared: BTreeSet<LockedPackage>,
}

impl Inventory {
    fn of(root: &Path) -> Self {
        Self {
            locked: scan_packages(root).packages,
            declared: declared_packages(root),
        }
    }

    /// Genannte Pakete, die es in `before` noch nicht gab und für die keine
    /// Sperrdatei die Version nennt.
    fn named_since(&self, before: &Self) -> Vec<LockedPackage> {
        let known: BTreeSet<(&str, &str)> = before
            .locked
            .iter()
            .chain(&before.declared)
            .chain(&self.locked)
            .map(|p| (p.ecosystem.as_str(), p.name.as_str()))
            .collect();
        self.declared
            .iter()
            .filter(|p| !known.contains(&(p.ecosystem.as_str(), p.name.as_str())))
            .cloned()
            .collect()
    }

    fn fingerprint(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        for p in self.locked.iter().chain(&self.declared) {
            (&p.ecosystem, &p.name, &p.version, &p.file).hash(&mut hash);
        }
        hash.finish()
    }
}

pub struct PackageGate<'a> {
    root: PathBuf,
    inspector: Inspector<'a>,
    /// Stand vor der Arbeit des Agenten. Nur was seitdem dazukam, zählt.
    before: RefCell<Inventory>,
    passed: Cell<Option<u64>>,
    /// Stand des Projekts, wenn die Kopie von woanders ausgeht.
    project: Option<Inventory>,
}

fn unverified(err: ForgeError) -> FlowError {
    // „network error“ lässt „Mein Produkt“ warten statt aufgeben.
    FlowError::Agent(format!(
        "Neue Pakete ließen sich nicht prüfen, deshalb geht es hier nicht weiter. Versuche es \
         später noch einmal. (network error: {err})"
    ))
}

impl<'a> PackageGate<'a> {
    /// Merkt sich den jetzigen Stand, also vor der Arbeit des Agenten anlegen.
    pub fn new(root: &Path, http: &'a (dyn HttpClient + Sync), cooldown: Cooldown) -> Self {
        Self::with_inspector(
            root,
            Inspector::new(http, cooldown, Utc::now()).with_registries_of(root),
        )
    }

    pub fn with_inspector(root: &Path, inspector: Inspector<'a>) -> Self {
        Self {
            root: root.to_path_buf(),
            inspector,
            before: RefCell::new(Inventory::of(root)),
            passed: Cell::new(None),
            project: None,
        }
    }

    /// Die Kopie steht auf einem fremden Stand, etwa dem eines Pull Requests.
    /// Was er gegenüber `project` mitbringt, muss auch erst reif sein.
    pub fn compared_to(mut self, project: &Path) -> Self {
        self.project = Some(Inventory::of(project));
        self
    }

    /// Warum Pakete des fremden Stands noch nicht hinein dürfen.
    pub(crate) fn inherited(&self) -> Option<String> {
        let project = self.project.as_ref()?;
        let now = Inventory::of(&self.root);
        let mut new = added(&project.locked, &now.locked);
        new.extend(now.named_since(project));
        if new.is_empty() {
            return None;
        }
        match self.inspector.judge(&new, &project.locked) {
            Ok(held) if held.is_empty() => None,
            Ok(held) => Some(format!(
                "Dieser Stand bringt Pakete mit, die DEVwerft noch zurückhält: {}",
                explain_all(&held)
            )),
            Err(err) => Some(format!(
                "Neue Pakete ließen sich nicht prüfen, deshalb läuft hier nichts: {err}"
            )),
        }
    }

    /// Nimmt den jetzigen Stand als neuen Ausgangspunkt.
    pub fn rebase(&self) {
        self.before.replace(Inventory::of(&self.root));
        self.passed.set(None);
    }

    /// `--before` für eine Installation, die nur reife Versionen holt.
    pub(crate) fn install_limit(&self) -> Option<String> {
        (self.inspector.cooldown.days > 0).then(|| before_flag(self.inspector.cutoff()))
    }

    /// Prüft, was im Manifest neu dazugekommen ist. Das geht ohne Installation.
    pub(crate) fn names(&self) -> Result<Option<CheckResult>, FlowError> {
        let new = Inventory::of(&self.root).named_since(&self.before.borrow());
        if new.is_empty() {
            return Ok(None);
        }
        let held = self
            .inspector
            .judge(&new, &self.before.borrow().locked)
            .map_err(unverified)?;
        Ok((!held.is_empty()).then(|| stopped(&held)))
    }

    /// Prüft alles Neue. `None`, wenn nichts dazugekommen ist oder der Stand
    /// schon bestanden hat.
    pub fn check<R: DirRunner>(&self, runner: &R) -> Result<Option<CheckResult>, FlowError> {
        let now = Inventory::of(&self.root);
        if self.passed.get() == Some(now.fingerprint()) {
            return Ok(None);
        }
        if let Some(result) = self.names()? {
            return Ok(Some(result));
        }
        self.lock_crates(runner)?;

        let mut held = self.held()?;
        if held
            .iter()
            .any(|h| matches!(h.reason, HoldReason::TooYoung { .. }))
        {
            self.swap_young(runner, &held);
            held = self.held()?;
        }
        if !held.is_empty() {
            return Ok(Some(stopped(&held)));
        }
        let now = Inventory::of(&self.root);
        self.passed.set(Some(now.fingerprint()));
        let before = self.before.borrow();
        let fresh =
            !added(&before.locked, &now.locked).is_empty() || !now.named_since(&before).is_empty();
        Ok(fresh.then(|| CheckResult {
            name: NAME.into(),
            outcome: CheckOutcome::Passed,
            output: String::new(),
            count: None,
        }))
    }

    fn held(&self) -> Result<Vec<Held>, FlowError> {
        let before = self.before.borrow();
        let now = Inventory::of(&self.root);
        let mut new = added(&before.locked, &now.locked);
        new.extend(now.named_since(&before));
        self.inspector
            .judge(&new, &before.locked)
            .map_err(unverified)
    }

    /// Cargo löst neue Einträge sonst erst beim Bauen auf und führt dabei schon
    /// Bauskripte aus. Hier entsteht nur die Sperrdatei.
    fn lock_crates<R: DirRunner>(&self, runner: &R) -> Result<(), FlowError> {
        let crates = |i: &Inventory| -> BTreeSet<LockedPackage> {
            i.declared
                .iter()
                .filter(|p| p.ecosystem == "crates.io")
                .cloned()
                .collect()
        };
        if crates(&Inventory::of(&self.root)) == crates(&self.before.borrow()) {
            return Ok(());
        }
        for project in detect_projects(&self.root) {
            if project.ecosystem != Ecosystem::Cargo {
                continue;
            }
            let dir = self.root.join(&project.dir);
            // Scheitert das, meldet es die Prüfung selbst mit der ganzen Ausgabe.
            let _ = runner.run_in(&dir, "cargo", &["update", "--workspace"]);
        }
        Ok(())
    }

    /// Tauscht zu junge Versionen gegen reife, wo das Werkzeug es kann. Vor
    /// allem mitgezogene Pakete, die der Agent gar nicht gewählt hat.
    fn swap_young<R: DirRunner>(&self, runner: &R, held: &[Held]) {
        let before = self.before.borrow();
        for project in detect_projects(&self.root) {
            let dir = self.root.join(&project.dir);
            let mine: BTreeSet<&str> = held
                .iter()
                .filter(|h| matches!(h.reason, HoldReason::TooYoung { .. }))
                .filter(|h| h.file.rsplit_once('/').map_or("", |(dir, _)| dir) == project.dir)
                .map(|h| h.name.as_str())
                .collect();
            if mine.is_empty() {
                continue;
            }
            // Geht es nicht, bleibt das Paket angehalten und der Agent erfährt es.
            let _ = match project.ecosystem {
                Ecosystem::Cargo => {
                    pin_crates(runner, &dir, &self.inspector, &before.locked, || {
                        locked_in(&dir)
                    })
                }
                Ecosystem::Npm | Ecosystem::Pnpm => update_node(
                    runner,
                    &dir,
                    project.ecosystem,
                    &mine.into_iter().collect::<Vec<_>>(),
                    self.inspector.cutoff(),
                    false,
                ),
                _ => Ok(()),
            };
        }
    }
}

fn stopped(held: &[Held]) -> CheckResult {
    let list: Vec<String> = held.iter().map(Held::brief).collect();
    CheckResult {
        name: format!("{NAME}: {}", explain_all(held)),
        outcome: CheckOutcome::Failed,
        output: format!(
            "Devwerft checks every newly added package before any of its code runs. These were \
             stopped, so no other check ran:\n{}\nRemove them, pick another version or solve it \
             without them. Do not work around this check.",
            list.join("\n")
        ),
        count: None,
    }
}
