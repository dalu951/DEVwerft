//! Probelauf von „Mein Produkt“ (ADR-0039) mit einem echten Agenten, ohne
//! Oberfläche. Verbraucht das Kontingent der angemeldeten Person.
//!
//! ```bash
//! cargo run -p devwerft-core --example probelauf -- <ordner> <grenze-usd> [modell] < idee.txt
//! ```
//!
//! Der Ordner enthält danach das Projekt (`produkt/`), den Stand
//! (`journeys.json`) und den Ablauf (`ereignisse.jsonl`). Ein zweiter Aufruf
//! setzt fort. Das Produktbild wird mit den Empfehlungen bestätigt.
//!
//! Eigenes oder lokales Modell, auf demselben Weg wie im Bereich „Modelle“:
//!
//! ```bash
//! PROBELAUF_AGENT=opencode PROBELAUF_API=openai \
//! PROBELAUF_ADRESSE=http://127.0.0.1:11434/v1 PROBELAUF_MINUTEN=120 \
//!   cargo run -p devwerft-core --example probelauf -- <ordner> 1000 <modell> < idee.txt
//! ```
//!
//! Lokale Modelle kosten nichts, deshalb begrenzt `PROBELAUF_MINUTEN` die
//! Arbeitszeit des Agenten (aus allen Aufrufen zusammen). Einen Schlüssel nimmt
//! `PROBELAUF_SCHLUESSEL` an.
//!
//! Gemini CLI meldet keine Kosten. `PROBELAUF_PREISE` nennt deshalb die Preise
//! je Million Tokens für Eingabe, zwischengespeicherte Eingabe und Ausgabe, und
//! der Probelauf rechnet alle zwei Sekunden mit, auch mitten in einem Schritt:
//!
//! ```bash
//! PROBELAUF_AGENT=gemini PROBELAUF_PREISE=1.5,0.075,7.5 \
//!   cargo run -p devwerft-core --example probelauf -- <ordner> 30 <modell> < idee.txt
//! ```

#[path = "probelauf/gemini.rs"]
mod gemini;

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::care::{Cooldown, LockedPackage, SystemDirRunner, find_vulnerabilities};
use devwerft_core::design::DesignChoice;
use devwerft_core::ecc::{Readiness, Setup, SetupStep, SystemRunner};
use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError, HarnessAgent};
use devwerft_core::forge::UreqClient;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{Books, BudgetRule};
use devwerft_core::journey::{
    Billing, Builder, Journey, JourneyStore, Need, NewJourney, PackageRules, PatientRunner, Stage,
    Status, Supplies, Workshop, drive, prepare,
};
use devwerft_core::models::{ApiKind, HarnessEnv, NewProfile, harness_env};
use devwerft_core::project::{NewProject, ProjectKind, StarterTemplate, Template, create_project};
use devwerft_core::sandbox::{self, Sandbox};
use devwerft_core::trial::{Look, visit};
use devwerft_core::vault::Vault;
use serde_json::{Value, json};

/// Schreibt mit, was geschieht, und zählt die Kosten.
struct Log {
    file: PathBuf,
    spent: RefCell<f64>,
    seconds: Cell<u64>,
}

impl Log {
    fn write(&self, value: Value) {
        let line = json!({ "zeit": now(), "eintrag": value });
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file);
        if let Err(err) = file.and_then(|mut f| writeln!(f, "{line}")) {
            eprintln!("Mitschrift: {err}");
        }
    }

    /// Kosten früherer Aufrufe zählen zur selben Grenze.
    fn open(file: PathBuf) -> Self {
        let entries: Vec<Value> = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        let spent = entries
            .iter()
            .filter_map(|v| v["eintrag"]["kosten_usd"].as_f64())
            .sum();
        let seconds = entries
            .iter()
            .filter_map(|v| v["eintrag"]["sekunden"].as_u64())
            .sum();
        Self {
            file,
            spent: RefCell::new(spent),
            seconds: Cell::new(seconds),
        }
    }

    /// Rechnet einen Schritt nach, der ohne Abrechnung blieb, etwa weil das
    /// Programm mittendrin beendet wurde. Sonst gälte er als umsonst.
    fn catch_up(&self, bill: &gemini::Bill) -> Result<(), Box<dyn Error>> {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let Some(missing) = bill.unpaid(&text)? else {
            return Ok(());
        };
        println!("Nachgerechnet: {missing:.2} $ aus einem abgebrochenen Schritt.");
        *self.spent.borrow_mut() += missing;
        self.write(json!({ "nachgerechnet": true, "kosten_usd": missing }));
        Ok(())
    }

    fn exhausted(&self, limits: Limits) -> bool {
        *self.spent.borrow() >= limits.usd
            || limits
                .minutes
                .is_some_and(|m| self.seconds.get() >= m.saturating_mul(60))
    }
}

#[derive(Clone, Copy)]
struct Limits {
    usd: f64,
    minutes: Option<u64>,
}

struct Metered {
    inner: HarnessAgent,
    log: Rc<Log>,
    limits: Limits,
    cancel: Arc<AtomicBool>,
    /// Rechnet mit, wenn der Agent selbst keine Kosten nennt.
    bill: Option<Rc<gemini::Bill>>,
}

impl Agent for Metered {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let before = self.inner.spent().cost_usd.unwrap_or_default();
        let started = Instant::now();
        let mut tools = Vec::new();
        if let Some(bill) = &self.bill {
            let total = bill.total().map_err(|e| FlowError::Agent(e.to_string()))?;
            self.log.write(json!({ "stand_usd": total }));
        }
        let watch = self.bill.as_ref().map(|bill| {
            let left = self.limits.usd - *self.log.spent.borrow();
            bill.watch(left, Arc::clone(&self.cancel))
        });
        let reply = self.inner.run(step, &mut |tool, detail| {
            tools.push(format!("{tool}: {detail}"));
            activity(tool, detail);
        });
        let cost = match watch {
            Some(watch) => watch
                .finish()
                .inspect_err(|why| {
                    eprintln!("Kosten unbekannt, halte an: {why}");
                    self.cancel.store(true, Ordering::Relaxed);
                })
                .ok(),
            None => Some(self.inner.spent().cost_usd.unwrap_or_default() - before),
        };
        *self.log.spent.borrow_mut() += cost.unwrap_or_default();
        let seconds = started.elapsed().as_secs();
        self.log.seconds.set(self.log.seconds.get() + seconds);
        self.log.write(json!({
            "phase": step.phase,
            "auftrag": step.prompt,
            "antwort": reply.as_ref().map(|r| &r.summary).map_err(ToString::to_string),
            "erfolg": reply.as_ref().is_ok_and(|r| r.success),
            "werkzeuge": tools,
            "sekunden": seconds,
            "kosten_usd": cost,
            "modell": self.inner.spent().model,
        }));
        if self.log.exhausted(self.limits) {
            eprintln!("Grenze erreicht, halte an.");
            self.cancel.store(true, Ordering::Relaxed);
        }
        reply
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Wie in der App: neues, leeres Projekt mit Standardaussehen.
fn begin(
    root: &Path,
    store: &JourneyStore,
    harness: HarnessKind,
) -> Result<PathBuf, Box<dyn Error>> {
    let mut idea = String::new();
    std::io::stdin().read_to_string(&mut idea)?;
    if idea.trim().is_empty() {
        return Err("Die Idee fehlt auf der Standardeingabe.".into());
    }
    let created = create_project(
        &NewProject {
            kind: ProjectKind::App,
            parent: root.to_path_buf(),
            name: "produkt".into(),
            starter: StarterTemplate::Blank,
            design: Some(DesignChoice::default()),
        },
        &SystemDirRunner,
        None,
        &Template::game_studios(),
    )?;
    let base = prepare(&created.path)?;
    let request = NewJourney {
        project: created.path.clone(),
        name: "Produkt".into(),
        idea,
        harness,
        language: "de".into(),
        trust: false,
        hooks: false,
        helper: None,
    };
    store.put(&Journey::new(request, &base, now()))?;
    Ok(created.path)
}

fn not_ready(harness: HarnessKind) -> Box<dyn Error> {
    format!(
        "{} ist für DEVwerft noch nicht eingerichtet.",
        harness.label()
    )
    .into()
}

/// Richtet wie die App nur das eigene Projekt ein. Fehlt dafür etwas auf dem
/// Rechner, bleibt es dabei.
fn furnish(
    setup: &Setup<'_, SystemRunner>,
    harness: HarnessKind,
    project: &Path,
) -> Result<(), Box<dyn Error>> {
    let mut ready = setup.check_harness(harness, Some(project));
    if let Readiness::NeedsSetup { steps } = &ready
        && !steps.contains(&SetupStep::InstallPackage)
    {
        ready = setup.prepare_harness(harness, Some(project), false)?;
    }
    println!("Einrichtung im Projekt: {ready:?}");
    if ready == Readiness::Ready {
        Ok(())
    } else {
        Err(not_ready(harness))
    }
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Umgebung für das Modell: die eigene Anmeldung oder ein Endpunkt.
fn model_env(harness: HarnessKind, model: Option<&String>) -> Result<HarnessEnv, Box<dyn Error>> {
    let Some(base_url) = setting("PROBELAUF_ADRESSE") else {
        return Ok(HarnessEnv {
            args: model
                .map(|m| vec!["--model".into(), m.clone()])
                .unwrap_or_default(),
            ..HarnessEnv::default()
        });
    };
    let api = match setting("PROBELAUF_API").as_deref() {
        Some("anthropic") => ApiKind::Anthropic,
        Some("openai") | None => ApiKind::OpenAi,
        Some(other) => return Err(format!("Unbekannte API: {other}").into()),
    };
    let profile = NewProfile {
        id: None,
        name: "Probelauf".into(),
        api,
        base_url,
        model: model.ok_or("Zur Adresse fehlt das Modell.")?.clone(),
        subscription: false,
    }
    .validate()?;
    let key = setting("PROBELAUF_SCHLUESSEL").unwrap_or_else(|| "lokal".into());
    Ok(harness_env(harness, &profile, &key)?)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, limit, rest @ ..] = args.as_slice() else {
        return Err("Aufruf: probelauf <ordner> <grenze-usd> [modell] < idee.txt".into());
    };
    let limits = Limits {
        usd: limit.parse()?,
        minutes: setting("PROBELAUF_MINUTEN")
            .map(|m| m.parse())
            .transpose()?,
    };
    let harness: HarnessKind = match setting("PROBELAUF_AGENT") {
        Some(name) => serde_json::from_value(Value::String(name))?,
        None => HarnessKind::Claude,
    };
    let env = model_env(harness, rest.first())?;
    let bill = match (harness, setting("PROBELAUF_PREISE")) {
        (HarnessKind::Gemini, Some(prices)) => {
            if rest.is_empty() {
                return Err("Zu den Preisen fehlt das Modell.".into());
            }
            Some(Rc::new(gemini::Bill::new(
                gemini::records()?,
                prices.parse()?,
            )))
        }
        (HarnessKind::Gemini, None) => {
            return Err(
                "Gemini CLI meldet keine Kosten. Ohne PROBELAUF_PREISE gälte die \
                        Grenze nicht."
                    .into(),
            );
        }
        _ => None,
    };
    std::fs::create_dir_all(root)?;
    let root = Path::new(root).canonicalize()?;

    // Nur nachsehen: Ein Probelauf richtet auf fremden Rechnern nichts ein.
    let runner = SystemRunner;
    let setup = Setup::new(&runner);
    let ready = setup.check_harness(harness, None);
    println!("Einrichtung: {ready:?}");
    if !matches!(ready, Readiness::Ready | Readiness::PerProject) {
        return Err(not_ready(harness));
    }

    // Derselbe Schutz wie in der App (ADR-0043).
    sandbox::configure(Sandbox {
        home: std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .ok_or("Der Benutzerordner ist unbekannt.")?,
        settings: root.join("sandbox.json"),
        cache: root.join("agenten-cache"),
    });
    println!("Schutz: {:?}", sandbox::detect());

    let store = JourneyStore::new(&root.join("journeys.json"));
    let project = match store.list()?.first() {
        Some(journey) => journey.project.clone(),
        None => begin(&root, &store, harness)?,
    };
    if ready == Readiness::PerProject {
        furnish(&setup, harness, &project)?;
    }
    let log = Rc::new(Log::open(root.join("ereignisse.jsonl")));
    if let Some(bill) = &bill {
        log.catch_up(bill)?;
    }
    let books = Books::new(&root.join("budget.json"), &root.join("usage.jsonl"));
    let cancel = Arc::new(AtomicBool::new(false));
    let agent = |autonomy: Autonomy| -> Box<dyn Agent> {
        Box::new(Metered {
            inner: HarnessAgent::new(
                harness,
                autonomy,
                project.clone(),
                Arc::clone(&cancel),
                books.meter(&project, harness, None, "product", BudgetRule::Strict),
            )
            .with_env(env.clone()),
            log: Rc::clone(&log),
            limits,
            cancel: Arc::clone(&cancel),
            bill: bill.clone(),
        })
    };
    let http = UreqClient::default();
    let vulnerabilities = |packages: &[LockedPackage]| {
        find_vulnerabilities(packages, &http).map_err(|e| e.to_string())
    };
    let budget = || {
        if log.exhausted(limits) {
            Err("Grenze des Probelaufs erreicht.".to_string())
        } else {
            Ok(())
        }
    };
    let builder = Builder {
        harness,
        model: env.model.clone(),
        billing: Billing::Unknown,
        thrift: Default::default(),
    };
    let mut journey = store.get(&project)?.ok_or("Der Stand fehlt.")?;
    if journey.stage != Stage::Confirm {
        journey.resume();
    }
    let forecast = |journey: &Journey| Some(journey.estimate(&builder, &[]));
    let spent = |journey: &Journey| {
        let cost = books.cost_of(&project, "product", journey.created)?;
        Some((cost * 100.0).round() as u64)
    };
    loop {
        let show = |look: &Look<'_>| visit(look, None, &cancel);
        let mut emit = |event| log.write(json!({ "ereignis": event }));
        let mut crew = Workshop::new(
            &project,
            PatientRunner::new(Arc::clone(&cancel), Duration::from_secs(15 * 60)),
            Supplies {
                agent: &agent,
                helper: &|_, _| Err("Im Probelauf gibt es keinen zweiten Agenten.".into()),
                light: &|_, _, _| None,
                knowledge: None,
                vulnerabilities: &vulnerabilities,
                packages: PackageRules {
                    http: &http,
                    cooldown: Cooldown::default(),
                },
                budget: &budget,
                forecast: &forecast,
                spent: &spent,
                today: &|| chrono::Local::now().date_naive(),
                vault: Vault::new(&root.join("produktdaten"), &project),
                draft: root.join("angefangen.json"),
                show: Some(&show),
                keys: None,
                annex: None,
                cancel: &cancel,
            },
            &mut emit,
        );
        drive(&mut journey, &mut crew, &cancel, &now, &mut |j| {
            if let Err(err) = store.sync(j) {
                eprintln!("Nicht gespeichert: {err}");
            }
            println!(
                "{} {:?} {:?} | {:?} | {:.2} $",
                now(),
                j.stage,
                j.status,
                j.log.first().map(|e| (e.kind, &e.detail)),
                log.spent.borrow()
            );
        });
        if journey.needs() == Some(&Need::Confirm) {
            let picture = journey.picture.clone().ok_or("Das Bild fehlt.")?;
            log.write(json!({ "bild": picture }));
            journey.confirm(picture, now());
            continue;
        }
        if let Status::Waiting { until, reason } = &journey.status {
            println!("Wartet bis {until} ({reason:?}). Später erneut aufrufen.");
        }
        break;
    }
    println!("Ende: {:?}, {:.2} $", journey.status, log.spent.borrow());
    Ok(())
}
