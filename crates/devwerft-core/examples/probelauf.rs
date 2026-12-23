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

use std::cell::RefCell;
use std::error::Error;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::care::{LockedPackage, SystemDirRunner, find_vulnerabilities};
use devwerft_core::design::DesignChoice;
use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError, HarnessAgent};
use devwerft_core::forge::UreqClient;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{Books, BudgetRule};
use devwerft_core::journey::{
    Journey, JourneyStore, Need, NewJourney, PatientRunner, Stage, Status, Supplies, Workshop,
    drive, prepare,
};
use devwerft_core::models::HarnessEnv;
use devwerft_core::project::{NewProject, ProjectKind, StarterTemplate, Template, create_project};
use devwerft_core::sandbox::{self, Sandbox};
use serde_json::{Value, json};

/// Schreibt mit, was geschieht, und zählt die Kosten.
struct Log {
    file: PathBuf,
    spent: RefCell<f64>,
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
        let spent = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v["eintrag"]["kosten_usd"].as_f64())
            .sum();
        Self {
            file,
            spent: RefCell::new(spent),
        }
    }
}

struct Metered {
    inner: HarnessAgent,
    log: Rc<Log>,
    limit: f64,
    cancel: Arc<AtomicBool>,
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
        let reply = self.inner.run(step, &mut |tool, detail| {
            tools.push(format!("{tool}: {detail}"));
            activity(tool, detail);
        });
        let cost = self.inner.spent().cost_usd.unwrap_or_default() - before;
        *self.log.spent.borrow_mut() += cost;
        self.log.write(json!({
            "phase": step.phase,
            "auftrag": step.prompt,
            "antwort": reply.as_ref().map(|r| &r.summary).map_err(ToString::to_string),
            "erfolg": reply.as_ref().is_ok_and(|r| r.success),
            "werkzeuge": tools,
            "sekunden": started.elapsed().as_secs(),
            "kosten_usd": cost,
            "modell": self.inner.spent().model,
        }));
        if *self.log.spent.borrow() >= self.limit {
            eprintln!("Kostengrenze erreicht, halte an.");
            self.cancel.store(true, Ordering::Relaxed);
        }
        reply
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Wie in der App: neues, leeres Projekt mit Standardaussehen.
fn begin(root: &Path, store: &JourneyStore) -> Result<PathBuf, Box<dyn Error>> {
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
        harness: HarnessKind::Claude,
        language: "de".into(),
        trust: false,
        hooks: false,
    };
    store.put(&Journey::new(request, &base, now()))?;
    Ok(created.path)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, limit, rest @ ..] = args.as_slice() else {
        return Err("Aufruf: probelauf <ordner> <grenze-usd> [modell] < idee.txt".into());
    };
    let limit: f64 = limit.parse()?;
    std::fs::create_dir_all(root)?;
    let root = Path::new(root).canonicalize()?;

    // Nur nachsehen: Ein Probelauf richtet auf fremden Rechnern nichts ein.
    let ready = Setup::new(&SystemRunner).check_harness(HarnessKind::Claude, None);
    println!("Einrichtung: {ready:?}");
    if ready != Readiness::Ready {
        return Err("Claude Code ist für DEVwerft noch nicht eingerichtet.".into());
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
        None => begin(&root, &store)?,
    };
    let log = Rc::new(Log::open(root.join("ereignisse.jsonl")));
    let books = Books::new(&root.join("budget.json"), &root.join("usage.jsonl"));
    let cancel = Arc::new(AtomicBool::new(false));
    let env = HarnessEnv {
        args: rest
            .first()
            .map(|m| vec!["--model".into(), m.clone()])
            .unwrap_or_default(),
        ..HarnessEnv::default()
    };
    let agent = |autonomy: Autonomy| -> Box<dyn Agent> {
        Box::new(Metered {
            inner: HarnessAgent::new(
                HarnessKind::Claude,
                autonomy,
                project.clone(),
                Arc::clone(&cancel),
                books.meter(
                    &project,
                    HarnessKind::Claude,
                    None,
                    "flow",
                    BudgetRule::Strict,
                ),
            )
            .with_env(env.clone()),
            log: Rc::clone(&log),
            limit,
            cancel: Arc::clone(&cancel),
        })
    };
    let http = UreqClient::default();
    let vulnerabilities = |packages: &[LockedPackage]| {
        find_vulnerabilities(packages, &http).map_err(|e| e.to_string())
    };
    let budget = || {
        if *log.spent.borrow() >= limit {
            Err(format!("Kostengrenze von {limit} $ erreicht."))
        } else {
            Ok(())
        }
    };
    let mut journey = store.get(&project)?.ok_or("Der Stand fehlt.")?;
    if journey.stage != Stage::Confirm {
        journey.resume();
    }
    loop {
        let mut emit = |event| log.write(json!({ "ereignis": event }));
        let mut crew = Workshop::new(
            &project,
            PatientRunner::new(Arc::clone(&cancel), Duration::from_secs(15 * 60)),
            Supplies {
                agent: &agent,
                knowledge: None,
                vulnerabilities: &vulnerabilities,
                budget: &budget,
                today: &|| chrono::Local::now().date_naive(),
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
