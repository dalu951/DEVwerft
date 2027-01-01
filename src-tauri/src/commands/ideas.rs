//! Ideen und nächste Schritte (ADR-0031). Ein Wächter im Hintergrund merkt,
//! wenn ein Agent fertig ist, auf dem Hauptbranch etwas ankommt oder der
//! regelmäßige Blick fällig ist, und lässt dann einen Agenten nur lesend nach
//! Vorschlägen suchen. Übernommene Ideen werden Roadmap-Aufgaben und wie jede
//! Nutzer-Änderung im Hintergrund eingeplant.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use devwerft_core::diagnostics;
use devwerft_core::ecc::SystemRunner;
use devwerft_core::flow::{Agent, AgentStep, HarnessAgent, Phase};
use devwerft_core::harness::{self, Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::ideas::{
    self, Idea, IdeaBook, IdeaError, IdeaSettings, IdeaStatus, Trigger, branch_signature, due,
};
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use devwerft_core::project::belongs_to;
use devwerft_core::roadmap::{apply_agent_changes, ripple_brief};
use devwerft_core::trust;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::history::{meter, now, rule, within_budget};
use super::projects::Agents;
use super::sessions::{already_ready, ensure_ready};

/// So oft schaut der Wächter nach.
const TICK: Duration = Duration::from_secs(20);

/// Projekte, die länger nicht geöffnet wurden, bekommen keinen regelmäßigen Blick.
const RECENT: i64 = 14 * 24 * 3600;

/// Agenten-Arten, die selbst keinen Ideen-Lauf auslösen.
const QUIET_KINDS: [&str; 4] = ["automation", "explain", "ideas", "roadmap"];

/// Welche Projekte gerade nach Ideen suchen.
#[derive(Default)]
pub struct Ideas {
    running: Mutex<HashSet<PathBuf>>,
    /// Sperrt die Ideenliste eines Projekts beim Lesen-Ändern-Schreiben.
    lock: Mutex<()>,
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("ideas"))
        .map_err(|e| e.to_string())
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("ideen.json"))
        .map_err(|e| e.to_string())
}

fn load_settings(file: &Path) -> IdeaSettings {
    devwerft_core::damaged::read(file).unwrap_or_default()
}

fn book_file(app: &AppHandle, repo: &Path) -> Result<PathBuf, String> {
    Ok(ideas::book_path(&data_dir(app)?, repo))
}

/// Liest, ändert und speichert die Ideenliste unter der Sperre.
fn update_book<T>(
    app: &AppHandle,
    repo: &Path,
    change: impl FnOnce(&mut IdeaBook) -> Result<T, IdeaError>,
) -> Result<T, String> {
    let file = book_file(app, repo)?;
    let state = app.state::<Ideas>();
    let _guard = state.lock.lock().map_err(|e| e.to_string())?;
    let mut book = ideas::load(&file).map_err(|e| e.to_string())?;
    let out = change(&mut book).map_err(|e| e.to_string())?;
    ideas::save(&file, &book).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Der Agent für die Suche: der eingestellte oder der erste installierte, der
/// nur lesend arbeiten kann, am liebsten einer, der gerade starten darf (`free`).
fn pick_harness(
    settings: &IdeaSettings,
    free: impl Fn(HarnessKind) -> bool,
) -> Result<HarnessKind, String> {
    let installed: Vec<_> = harness::detect(&SystemRunner)
        .into_iter()
        .filter(|h| h.installed && h.autonomy.contains(&Autonomy::ReadOnly))
        .map(|h| h.kind)
        .collect();
    settings
        .harness
        .filter(|k| installed.contains(k))
        .or_else(|| installed.iter().copied().find(|kind| free(*kind)))
        .or_else(|| installed.first().copied())
        .ok_or_else(|| "Es ist kein Agent installiert, der nur lesend arbeiten kann.".to_string())
}

/// Lässt einen Agenten im Hintergrund `prompt` im Projekt erledigen und
/// liefert seine Schlussantwort. Meldet ihn solange als laufend an.
#[allow(clippy::too_many_arguments)]
fn run_agent(
    app: &AppHandle,
    repo: &Path,
    harness: HarnessKind,
    autonomy: Autonomy,
    kind: &'static str,
    label: &str,
    prompt: String,
    rule: BudgetRule,
    watch: Watch,
) -> Result<String, String> {
    let meter = meter(app, repo, harness, "ideas", rule);
    meter.allow().map_err(|stop| stop.to_string())?;
    let env = super::models::session_env(app, harness, repo, watch)?;
    let agents = app.state::<Arc<Agents>>().inner().clone();
    let key = format!("{kind}-{}-{}", now(), repo.display());
    let claim = agents.claim(key, kind, repo, label, Use::of_session(autonomy))?;
    let mut agent = HarnessAgent::new(
        harness,
        autonomy,
        repo.to_path_buf(),
        Arc::new(AtomicBool::new(false)),
        meter,
    )
    .with_env(env);
    let step = AgentStep {
        phase: Phase::Plan,
        prompt,
        read_only: autonomy == Autonomy::ReadOnly,
    };
    let reply = agent.run(&step, &mut |_, _| {});
    drop(claim);
    drop(agent);
    let reply = reply.map_err(|e| e.to_string())?;
    if !reply.success {
        return Err(if reply.summary.trim().is_empty() {
            "Der Agent hat abgebrochen.".into()
        } else {
            reply.summary
        });
    }
    Ok(reply.summary)
}

/// Entfernt ein Projekt wieder aus `Ideas.running`, auch bei einem Absturz.
struct RunningGuard {
    app: AppHandle,
    repo: PathBuf,
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        let state = self.app.state::<Ideas>();
        let mut running = state.running.lock().unwrap_or_else(|e| e.into_inner());
        running.remove(&self.repo);
    }
}

/// Startet eine Suche im Hintergrund, falls für das Projekt keine läuft.
/// `false`, wenn schon eine läuft.
fn start_search(app: &AppHandle, repo: PathBuf, trigger: Trigger, rule: BudgetRule) -> bool {
    {
        let state = app.state::<Ideas>();
        let Ok(mut running) = state.running.lock() else {
            return false;
        };
        if !running.insert(repo.clone()) {
            return false;
        }
    }
    let guard = RunningGuard {
        app: app.clone(),
        repo: repo.clone(),
    };
    let app = app.clone();
    std::thread::Builder::new()
        .spawn(move || {
            let _guard = guard;
            let result = search(&app, &repo, trigger, rule);
            let error = result.err();
            if let Some(err) = &error {
                diagnostics::private_fault("Ideen-Suche fehlgeschlagen", err);
            }
            let _ = update_book(&app, &repo, |book| {
                book.finish_run(trigger, now(), error);
                Ok(())
            });
        })
        .is_ok()
}

fn search(app: &AppHandle, repo: &Path, trigger: Trigger, rule: BudgetRule) -> Result<(), String> {
    let settings = load_settings(&settings_file(app)?);
    let watch = if trigger == Trigger::Manual {
        Watch::Present
    } else {
        Watch::Alone
    };
    let harness = match watch {
        Watch::Present => pick_harness(&settings, |_| true)?,
        Watch::Alone => pick_alone(app, &settings, repo)?,
    };
    if watch == Watch::Present {
        ensure_ready(harness, repo, false, || {})?;
    } else {
        super::logins::permit(app, harness, repo)?;
        already_ready(harness, repo)?;
    }
    let file = book_file(app, repo)?;
    let book = ideas::load(&file).map_err(|e| e.to_string())?;
    let prompt = ideas::brief(&ideas::context(repo, &book, trigger));
    let reply = run_agent(
        app,
        repo,
        harness,
        Autonomy::ReadOnly,
        "ideas",
        "Sucht nächste Schritte und Ideen",
        prompt,
        rule,
        watch,
    )?;
    let proposals = ideas::parse_reply(&reply).map_err(|e| e.to_string())?;
    update_book(app, repo, |book| Ok(book.add(proposals, trigger, now())))?;
    Ok(())
}

fn pick_alone(
    app: &AppHandle,
    settings: &IdeaSettings,
    repo: &Path,
) -> Result<HarnessKind, String> {
    pick_harness(settings, |kind| {
        super::logins::barred(app, kind, repo).is_ok_and(|no| no.is_none())
    })
}

fn searching(app: &AppHandle) -> bool {
    app.state::<Ideas>()
        .running
        .lock()
        .map(|r| !r.is_empty())
        .unwrap_or(true)
}

/// Der Wächter: läuft für die ganze App-Laufzeit.
pub fn start_watcher(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut seen: HashMap<String, (&'static str, PathBuf)> = HashMap::new();
        loop {
            watch_once(&app, &mut seen);
            std::thread::sleep(TICK);
        }
    });
}

fn watch_once(app: &AppHandle, seen: &mut HashMap<String, (&'static str, PathBuf)>) {
    let Ok(settings_path) = settings_file(app) else {
        return;
    };
    let settings = load_settings(&settings_path);
    let running = app.state::<Arc<Agents>>().list();
    let now_keys: HashMap<_, _> = running
        .iter()
        .map(|a| (a.key.clone(), (a.kind, a.workdir.clone())))
        .collect();
    // Fertig gewordene Agenten: ihr Projekt bekommt einen Blick danach.
    let mut finished: HashSet<PathBuf> = seen
        .iter()
        .filter(|(key, (kind, _))| !now_keys.contains_key(*key) && !QUIET_KINDS.contains(kind))
        .map(|(_, (_, dir))| dir.clone())
        .collect();
    *seen = now_keys;

    let Ok(reg) = super::projects::registry(app) else {
        return;
    };
    let Ok(list) = reg.load() else { return };
    let stamp = now();
    for project in list.projects.iter().filter(|p| p.path.is_dir()) {
        let path = &project.path;
        let busy = running.iter().any(|a| belongs_to(path, &a.workdir));
        let after_step = finished.iter().any(|dir| belongs_to(path, dir));
        finished.retain(|dir| !belongs_to(path, dir));
        // Fingerabdruck des Hauptbranchs immer nachführen, auch wenn nichts läuft.
        let signature = branch_signature(path);
        let Ok(file) = book_file(app, path) else {
            continue;
        };
        let Ok(book) = ideas::load(&file) else {
            continue;
        };
        let merged = book.branch_signature.is_some()
            && signature.is_some()
            && book.branch_signature != signature;
        if book.branch_signature != signature {
            let _ = update_book(app, path, |b| {
                b.branch_signature = signature.clone();
                Ok(())
            });
        }
        // Der nächste Schritt kommt ohnehin, wenn der Agent fertig ist. Und
        // automatisch sucht immer nur ein Projekt zur Zeit.
        if busy || searching(app) || !super::journey::open_for_ideas(app, path) {
            continue;
        }
        let trigger = if after_step {
            Some(Trigger::AfterStep)
        } else if merged {
            Some(Trigger::Merge)
        } else if stamp - project.opened <= RECENT {
            Some(Trigger::Interval)
        } else {
            None
        };
        if let Some(trigger) = trigger
            && due(&settings, &book, trigger, stamp)
        {
            if within_budget(app, path).is_ok() && trust::check(path).is_ok() {
                start_search(app, path.clone(), trigger, BudgetRule::Strict);
            } else {
                super::inbox::held(app, path);
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub struct IdeasOut {
    pub ideas: Vec<Idea>,
    pub last_run: Option<i64>,
    pub last_trigger: Option<Trigger>,
    pub last_error: Option<String>,
    /// Sucht gerade ein Agent?
    pub searching: bool,
}

/// Ideenliste eines Projekts.
#[tauri::command]
pub async fn ideas_list(
    app: AppHandle,
    repo: String,
    state: State<'_, Ideas>,
) -> Result<IdeasOut, String> {
    let root = PathBuf::from(&repo);
    let searching = state
        .running
        .lock()
        .map(|r| r.contains(&root))
        .unwrap_or(false);
    let file = book_file(&app, &root)?;
    let book = blocking(move || ideas::load(&file)).await?;
    Ok(IdeasOut {
        ideas: book.ideas,
        last_run: book.last_run,
        last_trigger: book.last_trigger,
        last_error: book.last_error,
        searching,
    })
}

/// Jetzt nach Ideen suchen. `false`, wenn schon gesucht wird.
#[tauri::command]
pub fn ideas_search(
    app: AppHandle,
    repo: String,
    over_budget: Option<bool>,
) -> Result<bool, String> {
    let root = PathBuf::from(repo);
    if !root.is_dir() {
        return Err("Der Projektordner existiert nicht.".into());
    }
    let rule = rule(over_budget);
    if rule == BudgetRule::Strict {
        within_budget(&app, &root)?;
    }
    Ok(start_search(&app, root, Trigger::Manual, rule))
}

/// Verwerfen, zurückstellen oder wieder öffnen.
#[tauri::command]
pub async fn ideas_set_status(
    app: AppHandle,
    repo: String,
    id: String,
    status: IdeaStatus,
) -> Result<(), String> {
    if status == IdeaStatus::Adopted {
        return Err("Übernehmen geht über die Roadmap.".into());
    }
    blocking(move || {
        update_book(&app, &PathBuf::from(repo), |b| {
            b.set_status(&id, status, now())
        })
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct AdoptedOut {
    pub task: String,
    pub lines: Vec<String>,
    /// Plant ein Agent die Nachbarn im Hintergrund ein? Nicht, wenn das Budget
    /// aufgebraucht ist oder im Projekt gerade gebaut wird.
    pub planning: bool,
}

/// Macht aus der Idee eine Roadmap-Aufgabe und lässt die Nachbarn davor und
/// danach im Hintergrund einplanen.
#[tauri::command]
pub async fn ideas_adopt(app: AppHandle, repo: String, id: String) -> Result<AdoptedOut, String> {
    let root = PathBuf::from(&repo);
    let handle = app.clone();
    let (roadmap, applied, task) = blocking(move || {
        update_book(&handle, &root, |book| {
            ideas::adopt(&root, book, &id, Local::now().date_naive(), now())
        })
    })
    .await?;
    let root = Path::new(&repo);
    let free = app
        .state::<Arc<Agents>>()
        .obstacle(root, Use::Writes)
        .is_none();
    let planning = applied.needs_ripple && free && within_budget(&app, root).is_ok();
    if planning {
        let brief = ripple_brief(&roadmap, &applied.lines, &applied.phases);
        let root = PathBuf::from(repo);
        std::thread::spawn(move || {
            if let Err(err) = plan_in(&app, &root, brief) {
                diagnostics::private_fault("Einplanen der übernommenen Idee fehlgeschlagen", err);
            }
        });
    }
    Ok(AdoptedOut {
        task,
        lines: applied.lines,
        planning,
    })
}

/// Lässt den Agenten die Nachbarn einplanen und übernimmt seine Änderungsliste;
/// bei Ablehnung einmal mit Begründung nachbessern.
fn plan_in(app: &AppHandle, repo: &Path, brief: String) -> Result<(), String> {
    let settings = load_settings(&settings_file(app)?);
    let harness = pick_harness(&settings, |_| true)?;
    ensure_ready(harness, repo, false, || {})?;
    let mut prompt = brief.clone();
    for attempt in 0..2 {
        run_agent(
            app,
            repo,
            harness,
            Autonomy::Careful,
            "roadmap",
            "Plant eine übernommene Idee ein",
            prompt,
            BudgetRule::Strict,
            // Der Mensch hat die Idee gerade übernommen.
            Watch::Present,
        )?;
        match apply_agent_changes(repo, Local::now().date_naive()) {
            Ok(_) => return Ok(()),
            Err(err) if attempt == 0 => {
                prompt = format!(
                    "{brief}\n\nDeine letzte Änderungsliste wurde abgelehnt: {err}\nSchreibe sie korrigiert neu."
                );
            }
            Err(err) => return Err(err.to_string()),
        }
    }
    Ok(())
}

#[tauri::command]
pub fn ideas_settings(app: AppHandle) -> Result<IdeaSettings, String> {
    Ok(load_settings(&settings_file(&app)?))
}

#[tauri::command]
pub async fn ideas_save_settings(app: AppHandle, settings: IdeaSettings) -> Result<(), String> {
    let file = settings_file(&app)?;
    blocking(move || {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(&settings)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        std::fs::write(&file, text)
    })
    .await
}
