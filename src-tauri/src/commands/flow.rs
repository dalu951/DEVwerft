//! Geführter Feature-Ablauf (ADR-0012). Läuft in einem eigenen Thread und
//! meldet Fortschritt über einen Kanal an die Oberfläche.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::care::SystemDirRunner;
use devwerft_core::flow::{
    Delivery, Flow, FlowEvent, FlowLimits, FlowRequest, ForgeDelivery, GitWorkspace, HarnessAgent,
    Phase, PhaseState, RoadmapTask, SystemChecker, TaskTracker,
};
use devwerft_core::forge::{AccountStore, UreqClient};
use devwerft_core::harness::Autonomy;
use devwerft_core::models::HarnessEnv;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::forge::{Keyring, accounts_file};
use super::sessions::ensure_ready;

/// Laufende Abläufe mit ihrem Anhalte-Schalter.
#[derive(Default)]
pub struct Flows {
    running: Mutex<HashMap<u64, Arc<AtomicBool>>>,
}

#[tauri::command]
pub fn flow_start(
    app: AppHandle,
    request: FlowRequest,
    hooks: bool,
    on_event: Channel<FlowEvent>,
    flows: State<'_, Flows>,
) -> Result<u64, String> {
    if request.goal.trim().is_empty() && request.task.is_none() {
        return Err("Beschreibe zuerst, was entstehen soll.".into());
    }
    if !request.workdir.is_dir() {
        return Err(format!(
            "Der Projektordner existiert nicht: {}",
            request.workdir.display()
        ));
    }
    // Die Planung läuft nur lesend (ADR-0012). Wer das nicht kann, arbeitet in
    // der freien Sitzung.
    if !request.harness.supports(Autonomy::ReadOnly) {
        return Err(format!(
            "{} kann im Hintergrund nicht nur lesend planen. Nutze ihn in der freien Sitzung oder wähle einen anderen Agenten.",
            request.harness.label()
        ));
    }
    if !request.harness.supports(request.autonomy) {
        return Err(format!(
            "{} unterstützt diese Freiheitsstufe nicht.",
            request.harness.label()
        ));
    }
    let accounts = accounts_file(&app)?;
    let ledger = super::history::usage_file(&app)?;
    let profile_model = super::models::model_name(&app, request.harness);
    // Eigenes Modell-Backend wie bei Sitzungen (ADR-0014).
    let env = super::models::session_env(&app, request.harness)?.unwrap_or_default();
    let cancel = Arc::new(AtomicBool::new(false));
    // Das gekoppelte Handy sieht Fortschritt und Ergebnis (ADR-0026).
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
    flows
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id, Arc::clone(&cancel));

    // Für Startseite und Seitenleiste: wer arbeitet gerade in welchem Projekt.
    let agents = app.state::<Arc<super::projects::Agents>>().inner().clone();
    let key = format!("flow-{id}");
    let task = request.task.clone().unwrap_or_else(|| request.goal.clone());
    agents.started(key.clone(), "flow", request.workdir.clone(), &task);
    feed.started_flow(id, &task);

    std::thread::spawn(move || {
        let usage = Usage {
            ledger,
            model: profile_model,
        };
        // Oberfläche und gekoppeltes Handy bekommen dieselben Meldungen.
        let emit = |event: FlowEvent| {
            feed.publish_flow(id, &event);
            let _ = on_event.send(event);
        };
        run(request, env, hooks, &accounts, &usage, &cancel, &emit);
        agents.finished(&key);
        if let Ok(mut running) = app.state::<Flows>().running.lock() {
            running.remove(&id);
        }
    });
    Ok(id)
}

#[tauri::command]
pub fn flow_stop(id: u64, flows: State<'_, Flows>) -> Result<(), String> {
    if let Some(cancel) = flows.running.lock().map_err(|e| e.to_string())?.get(&id) {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Wohin der Verbrauch des Ablaufs geht (ADR-0018).
struct Usage {
    ledger: std::path::PathBuf,
    /// Modell aus dem eigenen Profil, falls das Harness keins meldet.
    model: Option<String>,
}

fn run(
    request: FlowRequest,
    env: HarnessEnv,
    hooks: bool,
    accounts: &std::path::Path,
    usage: &Usage,
    cancel: &Arc<AtomicBool>,
    send: &dyn Fn(FlowEvent),
) {
    let fail = |message: String| {
        send(FlowEvent::Phase {
            phase: Phase::Prepare,
            state: PhaseState::Failed,
            detail: message.clone(),
        });
        send(FlowEvent::Finished {
            success: false,
            summary: message,
            branch: None,
            commit: None,
            pr_url: None,
        });
    };

    let ready = ensure_ready(request.harness, &request.workdir, hooks, || {
        send(FlowEvent::Phase {
            phase: Phase::Prepare,
            state: PhaseState::Running,
            detail: "Der Agent wird vorbereitet …".into(),
        });
    });
    if let Err(reason) = ready {
        return fail(reason);
    }
    let mut workspace = match GitWorkspace::open(&request.workdir) {
        Ok(ws) => ws,
        Err(err) => return fail(format!("{err} Der Ablauf braucht ein Git-Repository.")),
    };
    let root = workspace.root().to_path_buf();
    // Roadmap-Aufgabe: Ziel, Titel und Branch kommen aus der Roadmap (ADR-0013).
    let mut task = match &request.task {
        Some(id) => match RoadmapTask::load(&root, id, chrono::Local::now().date_naive()) {
            Ok(task) => Some(task),
            Err(err) => return fail(err.to_string()),
        },
        None => None,
    };
    let goal = match &task {
        Some(task) => task.brief().to_string(),
        None => request.goal.clone(),
    };
    // Ergebnis der Forschung geht als Kontext in jeden Schritt (ADR-0030).
    let goal = request.goal_with_research(&goal);
    let checker = SystemChecker::new(&root, SystemDirRunner);
    let mut agent = HarnessAgent::new(
        request.harness,
        request.autonomy,
        request.workdir.clone(),
        Arc::clone(cancel),
    )
    .with_env(env);
    let http = UreqClient::default();
    let keyring = Keyring;
    let mut delivery = ForgeDelivery {
        root,
        accounts: AccountStore::new(accounts, &keyring),
        http: &http,
        runner: SystemDirRunner,
    };
    Flow {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: request
            .publish
            .then_some(&mut delivery as &mut dyn Delivery),
        task: task.as_mut().map(|t| t as &mut dyn TaskTracker),
        cancel,
        limits: FlowLimits::default(),
    }
    .run(&goal, &mut |event| send(event));

    let spent = agent.spent();
    if spent.cost_usd.is_some() || spent.tokens.is_some() || spent.model.is_some() {
        super::history::record_usage(
            &usage.ledger,
            &request.workdir,
            request.harness,
            spent.model.clone().or_else(|| usage.model.clone()),
            spent.cost_usd,
            spent.tokens,
        );
    }
}
