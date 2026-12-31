//! Große Versionssprünge geführt umstellen (ADR-0091). Hier starten, anhalten,
//! fortsetzen (ADR-0157) und veröffentlichen, die Regeln stehen in `devwerft_core::upgrade`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use devwerft_core::care::PackageGate;
use devwerft_core::diagnostics;
use devwerft_core::flow::{Delivery, DeliveryReport, ForgeDelivery, HarnessAgent, SystemChecker};
use devwerft_core::forge::{AccountStore, PoliteClient, UreqClient};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::hunt::Answer;
use devwerft_core::inbox::sources;
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use devwerft_core::sandbox;
use devwerft_core::trust;
use devwerft_core::upgrade::{
    Checkpoint, Desk, Ending, Jump, State, Tools, Upgrade, UpgradeError, UpgradeStore,
    pull_request, upgrade,
};
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::forge::{Keyring, accounts_file};
use super::history::{meter, rule};
use super::packages::{cooldown, inspector};
use super::parallel::{Setups, copies};
use super::projects::Agents;
use super::sessions::ensure_ready;

/// An einer Umstellung hat sich etwas geändert.
const CHANGED: &str = "upgrades-changed";
/// Länger wartet niemand auf den neuesten Stand.
const FETCH: Duration = Duration::from_secs(60);

/// Laufende Umstellungen, zum Anhalten.
#[derive(Default)]
pub struct Upgrades(Mutex<HashMap<u64, Arc<AtomicBool>>>);

impl Upgrades {
    fn lock(&self) -> MutexGuard<'_, HashMap<u64, Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn store(app: &AppHandle) -> Result<UpgradeStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| {
            // Der Ordner „fortsetzen“ ist für Agenten gesperrt.
            let kept = dir.join("fortsetzen").join("umstellungen");
            UpgradeStore::new(dir.join("umstellungen.json"), kept)
        })
        .map_err(|e| e.to_string())
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
}

/// Beim Start der App: Was noch als laufend gilt, brach mit ihr ab.
pub fn recover(app: &AppHandle) {
    match store(app).and_then(|s| s.interrupted().map_err(|e| e.to_string())) {
        Ok(broken) => {
            for item in broken.iter().filter_map(sources::upgrade) {
                super::inbox::finished(app, item);
            }
        }
        Err(err) => diagnostics::fault("Umstellungen nicht lesbar", err),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Order {
    pub project: PathBuf,
    pub jump: Jump,
    pub harness: HarnessKind,
    pub autonomy: Autonomy,
}

#[tauri::command]
pub async fn upgrade_start(
    app: AppHandle,
    order: Order,
    answer: Answer,
    over_budget: Option<bool>,
) -> Result<u64, String> {
    blocking(move || {
        if order.autonomy == Autonomy::ReadOnly {
            return Err("Für eine Umstellung muss der Agent ändern dürfen.".to_string());
        }
        trust::check(&order.project).map_err(|e| e.to_string())?;
        let begun = store(&app)?
            .begin(&order.project, &order.jump, order.harness, order.autonomy)
            .map_err(|e| e.to_string())?;
        let id = begun.id;
        launch(app, begun, None, answer, rule(over_budget));
        Ok(id)
    })
    .await
}

/// Setzt eine unterbrochene Umstellung am letzten fertigen Schritt fort.
#[tauri::command]
pub async fn upgrade_resume(
    app: AppHandle,
    id: u64,
    answer: Answer,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        let store = store(&app)?;
        let found = store.get(id).map_err(|e| e.to_string())?;
        trust::check(&found.project).map_err(|e| e.to_string())?;
        // Angefangenes in der Kopie wird gleich verworfen. Arbeitet dort jemand,
        // verlöre er seine Änderungen.
        if let Some(copy) = &found.path
            && let Some(busy) = app.state::<Arc<Agents>>().obstacle(copy, Use::Alone)
        {
            return Err(busy.to_string());
        }
        let (upgrade, kept) = store.resume(id).map_err(|e| e.to_string())?;
        super::inbox::forget(&app, &sources::upgrade_id(id));
        launch(app, upgrade, Some(kept), answer, rule(over_budget));
        Ok(())
    })
    .await
}

fn launch(
    app: AppHandle,
    begun: Upgrade,
    kept: Option<Checkpoint>,
    answer: Answer,
    rule: BudgetRule,
) {
    let cancel = Arc::new(AtomicBool::new(false));
    app.state::<Upgrades>()
        .lock()
        .insert(begun.id, Arc::clone(&cancel));
    changed(&app, &begun.project);
    std::thread::spawn(move || {
        let mut shift = Shift {
            app,
            id: begun.id,
            state: begun.state,
            place: begun.path,
            order: Order {
                project: begun.project,
                jump: begun.jump,
                harness: begun.harness,
                autonomy: begun.autonomy,
            },
        };
        if let Err(reason) = shift.work(&cancel, answer, rule, kept) {
            shift.broke(if cancel.load(Ordering::Relaxed) {
                Ending::Cancelled
            } else {
                Ending::Stopped {
                    reason,
                    detail: String::new(),
                }
            });
        }
    });
}

/// Eine laufende Umstellung. Endet auf jeden Fall mit einem Ergebnis, auch wenn
/// etwas abstürzt.
struct Shift {
    app: AppHandle,
    id: u64,
    order: Order,
    state: State,
    /// Ordner der Kopie, wenn es sie schon gibt.
    place: Option<PathBuf>,
}

impl Drop for Shift {
    fn drop(&mut self) {
        let project = self.order.project.clone();
        self.app
            .state::<Arc<Agents>>()
            .finished(&agent_key(self.id));
        // Der nächste Start meldet sie als unterbrochen (ADR-0099).
        if sandbox::ending() {
            return;
        }
        if self.state.ending.is_none() {
            self.broke(Ending::Stopped {
                reason: "Die Umstellung brach unerwartet ab.".into(),
                detail: String::new(),
            });
        }
        self.state.stage = None;
        save(&self.app, self.id, |u| u.state.clone_from(&self.state));
        self.app.state::<Upgrades>().lock().remove(&self.id);
        if let Some(item) = store(&self.app)
            .ok()
            .and_then(|s| s.get(self.id).ok())
            .and_then(|u| sources::upgrade(&u))
        {
            super::inbox::finished(&self.app, item);
        }
        changed(&self.app, &project);
    }
}

fn agent_key(id: u64) -> String {
    format!("upgrade-{id}")
}

fn save(app: &AppHandle, id: u64, edit: impl FnOnce(&mut Upgrade)) {
    if let Err(err) = store(app).and_then(|s| s.update(id, edit).map_err(|e| e.to_string())) {
        diagnostics::fault("Stand einer Umstellung nicht gespeichert", err);
    }
}

/// Der Hauptbranch, wie ihn der Git-Dienst kennt, sonst der eigene.
pub(super) fn newest_main(app: &AppHandle, repo: &Repo) -> Option<String> {
    let main = repo.default_branch()?;
    if repo.remote_url("origin").is_some() {
        let auth = accounts_file(app)
            .ok()
            .and_then(|file| super::git_sync::auth_for(&file, repo, "origin"));
        // Ohne Netz genügt, was zuletzt geholt wurde.
        if let Err(err) = repo.fetch_unattended("origin", auth.as_ref(), FETCH) {
            diagnostics::fault("Vor einer Umstellung nicht geholt", err);
        }
    }
    Some(if repo.has_remote_branch("origin", &main) {
        format!("origin/{main}")
    } else {
        main
    })
}

impl Shift {
    /// Ein Ende außerhalb des Ablaufs. Was schon fertig war, lässt sich fortsetzen.
    fn broke(&mut self, ending: Ending) {
        self.state.resumable =
            store(&self.app).is_ok_and(|s| s.checkpoint(self.id).load().is_some());
        self.state.ending = Some(ending);
    }

    fn work(
        &mut self,
        cancel: &Arc<AtomicBool>,
        answer: Answer,
        rule: BudgetRule,
        kept: Option<Checkpoint>,
    ) -> Result<(), String> {
        let app = self.app.clone();
        let Order {
            project,
            jump,
            harness,
            autonomy,
        } = self.order.clone();
        let meter = meter(&app, &project, harness, "upgrade", rule);
        meter.allow().map_err(|stop| stop.to_string())?;
        ensure_ready(harness, &project, false, || {})?;

        let repo = Repo::open(&project).map_err(|e| e.to_string())?;
        let copies = copies(&app)?;
        let setup = copies.setup_commands(&repo).map_err(|e| e.to_string())?;
        let from = newest_main(&app, &repo);
        let setups = app.state::<Setups>();
        let hold = |place: &Path| {
            setups
                .begin_with(place, Arc::clone(cancel))
                .ok_or("Diese Arbeitskopie wird gerade eingerichtet.")
        };
        // Solange der Agent arbeitet, bleibt die Kopie für alles andere gesperrt.
        let held = (self.place.as_deref().filter(|_| kept.is_some()))
            .map(hold)
            .transpose()?;
        let saved = store(&app)?.checkpoint(self.id);
        let mut desk = match &kept {
            Some(kept) => Desk::reopen(&copies, &repo, kept, from.as_deref()).map_err(|err| {
                if matches!(err, UpgradeError::CopyGone) {
                    saved.clear();
                }
                err.to_string()
            })?,
            None => Desk::open(&copies, &repo, &jump, harness.program(), from.as_deref())
                .map_err(|e| e.to_string())?,
        };
        save(&app, self.id, |u| {
            u.copy = Some(desk.name.clone());
            u.path = Some(desk.root.clone());
            u.branch = Some(desk.branch.clone());
            u.base.clone_from(&desk.base);
        });
        changed(&app, &project);
        let _busy = match held {
            Some(held) => held,
            None => hold(&desk.root)?,
        };
        ensure_ready(harness, &desk.root, false, || {})?;
        desk.set_aside().map_err(|e| e.to_string())?;
        let mut env = super::models::session_env(&app, harness, &desk.root, Watch::Present)?;
        if let Some(port) = copies.port(&desk.root) {
            env.put("PORT", &port.to_string());
        }
        app.state::<Arc<Agents>>().started(
            agent_key(self.id),
            "upgrade",
            desk.root.clone(),
            &jump.title(),
        );
        let mut agent = HarnessAgent::new(
            harness,
            autonomy,
            desk.root.clone(),
            Arc::clone(cancel),
            meter,
        )
        .with_env(env);
        let http = UreqClient::default();
        let checker = SystemChecker::new(&desk.root, super::checks::runner(&app, cancel))
            .guarded(PackageGate::new(&desk.root, &http, cooldown(&app)));
        let runner = super::checks::runner(&app, cancel);
        let inspector = inspector(cooldown(&app), &http, &desk.root);
        let id = self.id;
        self.state = upgrade(
            &desk,
            &jump,
            Tools {
                agent: &mut agent,
                checker: &checker,
                runner: &runner,
                inspector: &inspector,
                http: &PoliteClient::default(),
                setup,
                answer,
                cancel,
                keep: &mut |checkpoint| saved.save(checkpoint),
            },
            kept,
            &mut |state| {
                // Das Ende speichert `drop`, wenn auch alles aufgeräumt ist.
                if state.ending.is_none() {
                    save(&app, id, |u| u.state.clone_from(state));
                    changed(&app, &project);
                }
            },
        );
        Ok(())
    }
}

/// Umstellungen eines Projekts, die neueste zuerst.
#[tauri::command]
pub async fn upgrade_list(app: AppHandle, project: PathBuf) -> Result<Vec<Upgrade>, String> {
    let store = store(&app)?;
    blocking(move || store.of(&project)).await
}

#[tauri::command]
pub fn upgrade_stop(app: AppHandle, id: u64) {
    if let Some(cancel) = app.state::<Upgrades>().lock().get(&id) {
        cancel.store(true, Ordering::Relaxed);
    }
}

fn settled(app: &AppHandle, id: u64) -> Result<Upgrade, String> {
    let found = store(app)?.get(id).map_err(|e| e.to_string())?;
    if found.running() {
        return Err("Die Umstellung läuft noch.".into());
    }
    Ok(found)
}

/// Überträgt den Branch und schlägt einen Pull Request vor. Danach ist die
/// Arbeitskopie überflüssig, der Branch bleibt.
#[tauri::command]
pub async fn upgrade_publish(app: AppHandle, id: u64) -> Result<DeliveryReport, String> {
    blocking(move || {
        let found = settled(&app, id)?;
        let (Some(copy), Some(branch), Some(Ending::Done)) =
            (&found.copy, &found.branch, &found.state.ending)
        else {
            return Err("Nur eine fertige Umstellung lässt sich veröffentlichen.".to_string());
        };
        let repo = Repo::open(&found.project).map_err(|e| e.to_string())?;
        let copies = copies(&app)?;
        let (title, body) = pull_request(&found);
        copies
            .purge(&repo, copy, &title)
            .map_err(|e| e.to_string())?;
        let http = PoliteClient::default();
        let accounts = accounts_file(&app)?;
        let report = ForgeDelivery {
            root: found.project.clone(),
            accounts: AccountStore::new(&accounts, &Keyring),
            http: &http,
            cancel: Arc::default(),
        }
        .publish(branch, found.base.as_deref(), &title, &body)
        .map_err(|e| e.to_string())?;
        // Der Branch ist gesichert. Bleibt der Ordner liegen, ist nichts verloren.
        if let Err(err) = copies.remove(&repo, copy, Some(&title)) {
            diagnostics::fault("Arbeitskopie einer Umstellung nicht entfernt", err);
        }
        save(&app, id, |u| {
            u.published = true;
            u.copy = None;
            u.path = None;
            u.pr_url.clone_from(&report.pr_url);
        });
        super::inbox::forget(&app, &sources::upgrade_id(id));
        changed(&app, &found.project);
        Ok(report)
    })
    .await
}

/// Vergisst eine Umstellung. Ihre Arbeitskopie geht mit, ein schon
/// übertragener Branch bleibt.
#[tauri::command]
pub async fn upgrade_discard(app: AppHandle, id: u64) -> Result<(), String> {
    blocking(move || {
        let found = settled(&app, id)?;
        if let Some(copy) = &found.copy {
            let repo = Repo::open(&found.project).map_err(|e| e.to_string())?;
            // Vielleicht hat der Mensch sie schon selbst entfernt.
            if repo.worktree(copy).is_ok() {
                copies(&app)?
                    .remove(&repo, copy, None)
                    .map_err(|e| e.to_string())?;
            }
        }
        store(&app)?.remove(id).map_err(|e| e.to_string())?;
        super::inbox::forget(&app, &sources::upgrade_id(id));
        changed(&app, &found.project);
        Ok::<_, String>(())
    })
    .await
}
