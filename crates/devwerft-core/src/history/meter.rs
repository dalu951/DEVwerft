//! Die Bremse vor jedem Agentenstart (ADR-0049). [`Books`] kennt das Budget und
//! allen Verbrauch, auch den noch laufender Agenten. Jeder Lauf bekommt daraus
//! einen [`Meter`]: Er fragt vor dem Start, ob noch Budget da ist, zählt mit und
//! schreibt den Verbrauch am Ende genau einmal auf.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Datelike, Local};
use serde::Serialize;

use super::usage::valid_cost;
use super::{
    BudgetConfig, BudgetLevel, BudgetStore, PhaseUse, Share, UsageEntry, UsageLedger,
    evaluate_budget,
};
use crate::damaged;
use crate::flow::Phase;
use crate::harness::{HarnessKind, QuotaWindow, Tokens};
use crate::models::ModelSettings;
use crate::sandbox::SandboxStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetScope {
    Total,
    Project,
    /// Die eigene Grenze der ersten Fassung eines Produkts (ADR-0111).
    Product,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetUnit {
    Usd,
    Tokens,
    Minutes,
}

/// Welche Grenze erreicht ist.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BudgetBlock {
    pub scope: BudgetScope,
    pub unit: BudgetUnit,
    pub spent: f64,
    pub limit: f64,
}

/// Warum kein Agent starten darf.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BudgetStop {
    #[error("{}", used_up(.0))]
    Exceeded(BudgetBlock),
    /// Ohne lesbare Zahlen gibt es keine Bremse, also startet nichts.
    #[error("Das Budget lässt sich nicht prüfen: {0}")]
    Unreadable(String),
    /// Eine Datei mit Schutzregeln war beschädigt und gilt als leer (ADR-0105).
    #[error(
        "Eine Datei mit Einstellungen war beschädigt. Kein Agent startet, bis du den Hinweis oben in DEVwerft am Rechner bestätigt hast."
    )]
    Damaged,
}

fn used_up(block: &BudgetBlock) -> String {
    if block.scope == BudgetScope::Product {
        return match block.unit {
            BudgetUnit::Minutes => format!(
                "Die Grenze für dieses Produkt ist erreicht ({:.0} von {:.0} Minuten).",
                block.spent, block.limit
            ),
            _ => format!(
                "Die Grenze für dieses Produkt ist erreicht ({:.2} $ von {:.2} $).",
                block.spent, block.limit
            ),
        };
    }
    let scope = match block.scope {
        BudgetScope::Total => "Das Monatsbudget",
        _ => "Das Monatsbudget dieses Projekts",
    };
    match block.unit {
        BudgetUnit::Usd => format!(
            "{scope} ist aufgebraucht ({:.2} $ von {:.2} $).",
            block.spent, block.limit
        ),
        _ => format!(
            "{scope} ist aufgebraucht ({:.0} von {:.0} Tokens).",
            block.spent, block.limit
        ),
    }
}

/// Darf der Lauf über das Budget hinaus arbeiten?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetRule {
    /// Kein Agent startet, sobald eine Grenze erreicht ist.
    Strict,
    /// Der Mensch hat diesem einen Lauf ausdrücklich zugestimmt.
    Approved,
}

/// Verbrauch eines Laufs, der noch nicht in der Verbrauchsdatei steht.
struct Running {
    project: PathBuf,
    kind: &'static str,
    model: Option<String>,
    cost_usd: Option<f64>,
    tokens: Option<Tokens>,
    phases: BTreeMap<Phase, Share>,
}

/// Budget und Verbrauch der ganzen App. Es darf nur eines davon geben, sonst
/// sehen gleichzeitige Läufe einander nicht.
pub struct Books {
    budget: PathBuf,
    ledger: PathBuf,
    running: Mutex<(u64, HashMap<u64, Running>)>,
    quota: Mutex<HashMap<HarnessKind, Vec<QuotaWindow>>>,
}

impl Books {
    pub fn new(budget: &Path, ledger: &Path) -> Arc<Self> {
        Arc::new(Self {
            budget: budget.to_path_buf(),
            ledger: ledger.to_path_buf(),
            running: Mutex::default(),
            quota: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, (u64, HashMap<u64, Running>)> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fehler, solange eine beschädigte Datei auf Bestätigung wartet, ohne die
    /// Agenten keine Grenze, das falsche Modell oder keine Netzregeln hätten.
    /// Liest die Dateien selbst: Vielleicht hat das noch niemand getan.
    fn sound(&self) -> Result<(), BudgetStop> {
        let dir = self.budget.parent().unwrap_or(Path::new("."));
        damaged::read::<BudgetConfig>(&self.budget)
            .map(drop)
            .and_then(|()| damaged::read::<ModelSettings>(&dir.join("models.json")).map(drop))
            .and_then(|()| SandboxStore::inspect(&dir.join("sandbox.json")))
            .map_err(|e| BudgetStop::Unreadable(e.to_string()))?;
        if damaged::halts(dir) {
            return Err(BudgetStop::Damaged);
        }
        Ok(())
    }

    /// Fehler, wenn eine Grenze für diesen Monat erreicht ist: insgesamt oder
    /// für `project`.
    pub fn check(&self, project: &Path) -> Result<(), BudgetStop> {
        self.sound()?;
        let unreadable = |e: super::HistoryError| BudgetStop::Unreadable(e.to_string());
        let config = BudgetStore::new(&self.budget).load().map_err(unreadable)?;
        let own = project.to_string_lossy();
        let own = own.as_ref();
        let limits = [
            (
                BudgetScope::Total,
                config.monthly_usd,
                config.monthly_tokens,
            ),
            (
                BudgetScope::Project,
                config.per_project_usd.get(own).copied(),
                config.per_project_tokens.get(own).copied(),
            ),
        ];
        if limits
            .iter()
            .all(|(_, usd, t)| usd.is_none() && t.is_none())
        {
            return Ok(());
        }
        // Unter der Sperre, damit ein Lauf beim Aufschreiben weder fehlt noch
        // doppelt zählt.
        let running = self.lock();
        let ledger = UsageLedger::new(&self.ledger);
        let since = month_start(Local::now());
        for (scope, usd, tokens) in limits {
            if usd.is_none() && tokens.is_none() {
                continue;
            }
            let filter = (scope == BudgetScope::Project).then_some(project);
            let mut spent = ledger.totals(since, filter).map_err(unreadable)?;
            for run in running.1.values() {
                if filter.is_none_or(|p| p == run.project) {
                    spent.cost_usd += run.cost_usd.and_then(valid_cost).unwrap_or_default();
                    let t = run.tokens.unwrap_or_default();
                    spent.input_tokens += t.input;
                    spent.output_tokens += t.output;
                }
            }
            let used = (spent.input_tokens + spent.output_tokens) as f64;
            for (unit, spent, limit) in [
                (BudgetUnit::Usd, spent.cost_usd, usd),
                (BudgetUnit::Tokens, used, tokens.map(|t| t as f64)),
            ] {
                let Some(limit) = limit else { continue };
                if !spent.is_finite()
                    || evaluate_budget(spent, limit, config.warn_percent)
                        .is_some_and(|s| s.level == BudgetLevel::Exceeded)
                {
                    return Err(BudgetStop::Exceeded(BudgetBlock {
                        scope,
                        unit,
                        spent: if spent.is_finite() { spent } else { limit },
                        limit,
                    }));
                }
            }
        }
        Ok(())
    }

    /// Kosten einer Aufgabenart im Projekt ab `since`, laufende Agenten zählen
    /// mit. `None`, wenn kein Lauf Kosten gemeldet hat.
    pub fn cost_of(&self, project: &Path, kind: &str, since: i64) -> Option<f64> {
        let running = self.lock();
        let live = running
            .1
            .values()
            .filter(|r| r.project == project && r.kind == kind)
            .filter_map(|r| r.cost_usd.and_then(valid_cost));
        UsageLedger::new(&self.ledger)
            .entries()
            .into_iter()
            .filter(|e| e.at >= since && e.project == project && e.kind.as_deref() == Some(kind))
            .filter_map(|e| e.cost_usd.and_then(valid_cost))
            .chain(live)
            .reduce(|sum, cost| sum + cost)
    }

    /// Wofür eine Aufgabenart im Projekt ab `since` verbraucht hat, je Schritt und
    /// Modell, laufende Agenten zählen mit (ADR-0137).
    pub fn work_of(&self, project: &Path, kind: &str, since: i64) -> Vec<PhaseUse> {
        let running = self.lock();
        let mut all: BTreeMap<(Phase, Option<String>), Share> = BTreeMap::new();
        let mut count = |model: &Option<String>, phases: &BTreeMap<Phase, Share>| {
            for (phase, share) in phases {
                all.entry((*phase, model.clone())).or_default().add(*share);
            }
        };
        for entry in UsageLedger::new(&self.ledger).entries() {
            if entry.at >= since && entry.project == project && entry.kind.as_deref() == Some(kind)
            {
                count(&entry.model, &entry.phases);
            }
        }
        for run in running.1.values() {
            if run.project == project && run.kind == kind {
                count(&run.model, &run.phases);
            }
        }
        all.into_iter()
            .map(|((phase, model), share)| PhaseUse {
                phase,
                model,
                share,
            })
            .collect()
    }

    /// Zuletzt gemeldetes Restkontingent. Nach einem Neustart wäre es veraltet.
    pub fn quota(&self, harness: HarnessKind) -> Vec<QuotaWindow> {
        let known = self.quota.lock().unwrap_or_else(|e| e.into_inner());
        known.get(&harness).cloned().unwrap_or_default()
    }

    /// Der Zähler für einen Lauf. `kind` ist die Aufgabenart in der Übersicht,
    /// `model` gilt, solange der Agent selbst keines meldet.
    pub fn meter(
        self: &Arc<Self>,
        project: &Path,
        harness: HarnessKind,
        model: Option<String>,
        kind: &'static str,
        rule: BudgetRule,
    ) -> Meter {
        let mut running = self.lock();
        running.0 += 1;
        Meter {
            books: Arc::clone(self),
            id: running.0,
            project: project.to_path_buf(),
            harness,
            model,
            kind,
            rule,
            guard: None,
        }
    }
}

/// Zählt einen Lauf, auch über mehrere Schritte. Der Verbrauch wird mit
/// [`Meter::finish`] aufgeschrieben, spätestens beim Verwerfen.
pub struct Meter {
    books: Arc<Books>,
    id: u64,
    project: PathBuf,
    harness: HarnessKind,
    model: Option<String>,
    kind: &'static str,
    rule: BudgetRule,
    guard: Option<Guard>,
}

/// Eine weitere Grenze, die nur für diesen Lauf gilt.
type Guard = Arc<dyn Fn() -> Result<(), BudgetStop> + Send + Sync>;

impl Meter {
    /// Fragt vor jedem Start zusätzlich `guard`.
    pub fn guarded(
        mut self,
        guard: impl Fn() -> Result<(), BudgetStop> + Send + Sync + 'static,
    ) -> Self {
        self.guard = Some(Arc::new(guard));
        self
    }

    /// Was der Anbieter zum Kontingent meldet.
    pub fn quota(&self, windows: Vec<QuotaWindow>) {
        let mut known = self.books.quota.lock().unwrap_or_else(|e| e.into_inner());
        known.insert(self.harness, windows);
    }

    /// Vor jedem Start des Agenten zu fragen.
    pub fn allow(&self) -> Result<(), BudgetStop> {
        match self.rule {
            // Zugestimmt hat der Mensch nur zum Budget.
            BudgetRule::Approved => self.books.sound(),
            BudgetRule::Strict => self.books.check(&self.project),
        }?;
        self.guard.as_ref().map_or(Ok(()), |guard| guard())
    }

    /// Das Modell, das der Agent meldet.
    pub fn uses(&mut self, model: &str) {
        if !model.is_empty() {
            self.model = Some(model.to_string());
        }
    }

    /// Verbrauch eines beendeten Agentenlaufs (nur sein eigener, siehe
    /// [`crate::harness::own_cost`]).
    pub fn add(&self, cost_usd: Option<f64>, tokens: Option<Tokens>) {
        self.count(None, cost_usd, tokens);
    }

    /// Wie [`Meter::add`], mit dem Schritt des Ablaufs.
    pub fn add_for(&self, phase: Phase, cost_usd: Option<f64>, tokens: Option<Tokens>) {
        self.count(Some(phase), cost_usd, tokens);
    }

    fn count(&self, phase: Option<Phase>, cost_usd: Option<f64>, tokens: Option<Tokens>) {
        let mut running = self.books.lock();
        let run = running.1.entry(self.id).or_insert_with(|| Running {
            project: self.project.clone(),
            kind: self.kind,
            model: None,
            cost_usd: None,
            tokens: None,
            phases: BTreeMap::new(),
        });
        run.model.clone_from(&self.model);
        let cost = cost_usd.and_then(valid_cost);
        if let Some(phase) = phase {
            run.phases.entry(phase).or_default().add(Share {
                runs: 1,
                cost_usd: cost.unwrap_or_default(),
                tokens: tokens.map_or(0, |t| t.total()),
            });
        }
        if let Some(cost) = cost {
            *run.cost_usd.get_or_insert(0.0) += cost;
        }
        if let Some(t) = tokens {
            let total = run.tokens.get_or_insert_default();
            total.input += t.input;
            total.output += t.output;
        }
    }

    /// Schreibt den Verbrauch auf. Lief kein Agent, geschieht nichts. Fehler
    /// dürfen die Arbeit nicht stören; der Lauf zählt dann bis zum Neustart
    /// aus dem Speicher weiter.
    pub fn finish(&mut self) {
        let mut running = self.books.lock();
        let Some(run) = running.1.get(&self.id) else {
            return;
        };
        let entry = UsageEntry {
            at: chrono::Utc::now().timestamp(),
            project: self.project.clone(),
            harness: self.harness,
            model: self.model.clone(),
            cost_usd: run.cost_usd,
            tokens: run.tokens,
            kind: Some(self.kind.to_string()),
            phases: run.phases.clone(),
        };
        match UsageLedger::new(&self.books.ledger).record(&entry) {
            Ok(()) => {
                running.1.remove(&self.id);
            }
            Err(err) => crate::diagnostics::fault("Verbrauch nicht gespeichert", err),
        }
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Mitternacht am Monatsersten in der Zeitzone des Rechners.
fn month_start(now: DateTime<Local>) -> Option<i64> {
    now.date_naive()
        .with_day(1)?
        .and_hms_opt(0, 0, 0)?
        .and_local_timezone(Local)
        .earliest()
        .map(|t| t.timestamp())
}
