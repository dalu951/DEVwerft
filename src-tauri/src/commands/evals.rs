//! Modelle vergleichen (ADR-0020): gleiche Übungsaufgaben für mehrere Paare
//! aus Agent und Modell-Backend. Ergebnisse liegen in `<app_data_dir>/evals/`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_core::evals::{
    EvalEvent, EvalPlan, EvalReport, EvalStore, HarnessEvalAgent, NodeTests, ReportInfo, TaskInfo,
    export_markdown, run, task_infos,
};
use devwerft_core::history::{Books, BudgetRule};
use devwerft_core::logins;
use devwerft_core::models::{HarnessEnv, ModelStore};
use devwerft_core::process::HeldOutput;
use devwerft_core::project::Use;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::forge::Keyring;
use super::projects::Agents;

/// Höchstens ein Vergleich gleichzeitig.
#[derive(Default)]
pub struct Evals {
    running: Mutex<Option<Arc<AtomicBool>>>,
}

/// Zeit je Durchgang, danach wird der Agent angehalten.
const RUN_TIMEOUT: Duration = Duration::from_secs(15 * 60);

fn store(app: &AppHandle) -> Result<EvalStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| EvalStore::new(&dir.join("evals")))
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn evals_tasks() -> Vec<TaskInfo> {
    task_infos()
}

#[tauri::command]
pub async fn evals_history(app: AppHandle) -> Result<Vec<ReportInfo>, String> {
    let store = store(&app)?;
    blocking(move || store.list()).await
}

#[tauri::command]
pub async fn evals_load(app: AppHandle, id: String) -> Result<EvalReport, String> {
    let store = store(&app)?;
    blocking(move || store.load(&id)).await
}

#[tauri::command]
pub async fn evals_remove(app: AppHandle, id: String) -> Result<(), String> {
    let store = store(&app)?;
    blocking(move || store.remove(&id)).await
}

#[tauri::command]
pub async fn evals_export_markdown(app: AppHandle, id: String) -> Result<String, String> {
    let store = store(&app)?;
    blocking(move || {
        let report = store.load(&id).map_err(|e| e.to_string())?;
        Ok::<_, String>(export_markdown(&report))
    })
    .await
}

#[tauri::command]
pub async fn evals_save_markdown(app: AppHandle, id: String, path: String) -> Result<(), String> {
    let store = store(&app)?;
    blocking(move || {
        let report = store.load(&id).map_err(|e| e.to_string())?;
        let md = export_markdown(&report);
        let dest = PathBuf::from(&path);
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&dest, md).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub fn evals_running(evals: State<'_, Evals>) -> bool {
    evals.running.lock().map(|r| r.is_some()).unwrap_or(false)
}

#[tauri::command]
pub fn evals_stop(evals: State<'_, Evals>) -> Result<(), String> {
    if let Some(cancel) = evals.running.lock().map_err(|e| e.to_string())?.as_ref() {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Startet einen Vergleich im Hintergrund und gibt seine Kennung zurück.
/// Fortschritt und Ergebnis kommen über `on_event`.
#[tauri::command]
pub async fn evals_start(
    app: AppHandle,
    plan: EvalPlan,
    on_event: Channel<EvalEvent>,
    over_budget: Option<bool>,
    evals: State<'_, Evals>,
) -> Result<String, String> {
    plan.validate().map_err(|e| e.to_string())?;
    let rule = super::history::rule(over_budget);
    if rule == BudgetRule::Strict {
        // Übungsprojekte gehören zu keinem Projekt, es zählt das Budget für alles.
        super::history::within_budget(&app, &PathBuf::new())?;
    }
    let models = super::models::models_file(&app)?;
    let checked = plan.clone();
    let handle = app.clone();
    let envs = blocking(move || -> Result<Vec<HarnessEnv>, String> {
        node_available()?;
        let store = ModelStore::new(&models, &Keyring);
        let settings = store.load().map_err(|e| e.to_string())?;
        super::logins::look(&handle, None, |look| {
            checked.contenders.iter().try_for_each(|c| {
                let profile = c.profile.as_ref();
                logins::batch(&settings, c.harness, profile, look)
                    .map_err(|no| format!("{}: {no}", c.label))
            })
        })??;
        checked
            .contenders
            .iter()
            .map(|c| match &c.profile {
                None => Ok(HarnessEnv::default()),
                Some(id) => super::models::wake(&handle, &store, id)
                    .and_then(|()| store.profile_env(c.harness, id).map_err(|e| e.to_string()))
                    .map_err(|e| format!("{}: {e}", c.label)),
            })
            .collect()
    })
    .await?;

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut running = evals.running.lock().map_err(|e| e.to_string())?;
        if running.is_some() {
            return Err("Es läuft bereits ein Vergleich.".into());
        }
        *running = Some(Arc::clone(&cancel));
    }

    static EVAL_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let now = chrono::Local::now();
    let seq = EVAL_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let id = format!(
        "{}-{:03}-{seq}",
        now.format("%Y%m%d-%H%M%S"),
        now.timestamp_subsec_millis()
    );
    let report = EvalReport::new(id.clone(), now.to_rfc3339(), &plan);
    let store = store(&app)?;
    let scratch = scratch_dir(&id);
    let handle = app.clone();
    let labels: Vec<_> = plan.contenders.iter().map(|c| c.label.clone()).collect();
    let books = app.state::<Arc<Books>>().inner().clone();
    std::thread::spawn(move || {
        struct RunGuard {
            app: AppHandle,
            scratch: PathBuf,
        }
        impl Drop for RunGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.scratch);
                if let Ok(mut running) = self.app.state::<Evals>().running.lock() {
                    *running = None;
                }
            }
        }
        // Auch ohne Eintrag in der Seitenleiste bleibt der Rechner wach (ADR-0116).
        let _busy = handle.state::<Arc<Agents>>().hold(&scratch, Use::Reads);
        let _guard = RunGuard {
            app: handle,
            scratch: scratch.clone(),
        };
        let agent = HarnessEvalAgent {
            envs,
            prepare: |harness, workdir: &std::path::Path| {
                super::sessions::ensure_ready(harness, workdir, false, || {})
            },
            timeout: RUN_TIMEOUT,
            meter: Box::new(move |i, harness| {
                books.meter(
                    &PathBuf::new(),
                    harness,
                    labels.get(i).cloned(),
                    "eval",
                    rule,
                )
            }),
            budget_stop: Mutex::default(),
        };
        let outcome = run(
            &plan,
            report,
            &agent,
            &NodeTests::default(),
            &scratch,
            &cancel,
            &mut |event| {
                let _ = on_event.send(event);
            },
        )
        .map_err(|e| e.to_string())
        .and_then(|report| {
            if !report.results.is_empty() {
                store.save(&report).map_err(|e| e.to_string())?;
            }
            match agent
                .budget_stop
                .lock()
                .ok()
                .and_then(|mut stop| stop.take())
            {
                Some(message) => Err(message),
                None => Ok(report),
            }
        });
        let _ = on_event.send(match outcome {
            Ok(report) => EvalEvent::Done { report },
            Err(message) => EvalEvent::Failed { message },
        });
    });
    Ok(id)
}

fn scratch_dir(id: &str) -> PathBuf {
    std::env::temp_dir().join(format!("devwerft-evals-{}-{id}", std::process::id()))
}

/// Die Übungsprojekte prüfen ihre Tests mit Node.js.
fn node_available() -> Result<(), String> {
    let program = if cfg!(windows) { "node.exe" } else { "node" };
    match devwerft_core::process::command(program)
        .arg("--version")
        .held_output()
    {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err(
            "Für den Vergleich wird Node.js gebraucht. Unter „Einrichtung“ installiert DEVwerft es für dich."
                .into(),
        ),
    }
}
