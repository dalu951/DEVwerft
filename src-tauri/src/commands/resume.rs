//! Unterbrochene Arbeit fortsetzen (ADR-0079): sofort oder auf Wunsch von
//! selbst, sobald eine Nutzungsgrenze vorbei ist. Von selbst geht es nur einmal
//! weiter und nur im Budget.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use devwerft_core::diagnostics::fault;
use devwerft_core::flow::FlowEvent;
use devwerft_core::harness::Autonomy;
use devwerft_core::history::{
    self, BudgetRule, CutOff, FlowStore, Halted, HistoryStore, Paused, Planned, PlannedStore,
    QueueError, SessionRecord, SessionStatus, Work,
};
use devwerft_core::inbox::{Item, Place, sources::Job};
use devwerft_core::journey::draft_file;
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::flow::{Flows, flows_dir};
use super::history::{history_dir, now, project_of, rule};
use super::projects::Agents;
use super::sessions::{Sessions, TurnSetup, Update, copies_store, go_on, load};

/// Arbeit geht gerade von selbst weiter. Wer sie zeigt, hängt sich an.
const RESUMED: &str = "work-resumed";
const TICK: Duration = Duration::from_secs(15);
/// So viel später geht es weiter, wenn im Projekt gerade kein Platz ist.
const AGAIN: i64 = 60;

pub(super) fn store(app: &AppHandle) -> Result<PlannedStore, String> {
    Ok(PlannedStore::new(&dir(app)?.join("geplant.json")))
}

/// Dieser Ordner ist für Agenten gesperrt.
fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("fortsetzen"))
        .map_err(|e| e.to_string())
}

/// Die angefangene Aufgabe von „Mein Produkt“.
pub(super) fn product_draft(app: &AppHandle, project: &Path) -> Result<PathBuf, String> {
    Ok(draft_file(&dir(app)?.join("produkte"), project))
}

/// Was vorgemerkt war, gilt nicht mehr: Der Mensch macht selbst weiter.
pub(super) fn cancel(app: &AppHandle, id: &str) {
    if let Err(err) = store(app).and_then(|s| s.cancel(id).map_err(|e| e.to_string())) {
        fault("Vormerkung nicht gelöscht", err);
    }
}

/// Einstellungen, mit denen es weitergeht.
#[derive(Deserialize)]
pub struct Setup {
    autonomy: Autonomy,
    ask: bool,
    hooks: bool,
}

impl From<Setup> for TurnSetup {
    fn from(setup: Setup) -> Self {
        Self {
            autonomy: setup.autonomy,
            ask: setup.ask,
            hooks: setup.hooks,
            watch: Watch::Present,
        }
    }
}

/// Setzt eine Sitzung sofort fort. `text` sagt dem Agenten, dass er
/// weitermachen soll.
#[tauri::command]
pub async fn resume_now(
    app: AppHandle,
    history_id: String,
    setup: Setup,
    text: String,
    on_event: Channel<Update>,
    over_budget: Option<bool>,
) -> Result<(), String> {
    let rule = rule(over_budget);
    go_on(app, &history_id, setup.into(), Some(&text), on_event, rule).await
}

/// Setzt einen geführten Ablauf sofort fort und nennt die ID zum Anhalten.
#[tauri::command]
pub async fn resume_flow(
    app: AppHandle,
    history_id: String,
    hooks: bool,
    on_event: Channel<FlowEvent>,
    over_budget: Option<bool>,
) -> Result<u64, String> {
    let rule = rule(over_budget);
    blocking(move || {
        super::flow::resume(
            &app,
            &history_id,
            None,
            hooks,
            on_event,
            rule,
            Watch::Present,
        )
    })
    .await
}

/// Merkt vor, dass die Arbeit um `at` (Unix-Sekunden) von selbst weitergeht.
#[tauri::command]
pub async fn resume_plan(
    app: AppHandle,
    work: Work,
    id: String,
    at: i64,
    setup: Setup,
    text: String,
) -> Result<Vec<Planned>, String> {
    blocking(move || {
        let (workdir, harness) = match work {
            Work::Session | Work::Parallel => {
                let record = load(&app, &id).map_err(|e| e.to_string())?;
                (record.project, record.harness)
            }
            Work::Flow => {
                let record = FlowStore::new(&flows_dir(&app)?)
                    .load(&id)
                    .map_err(|e| e.to_string())?;
                (record.project, record.harness)
            }
        };
        // Lieber jetzt sagen als zur vereinbarten Zeit nicht weitermachen.
        if let Some(no) = super::logins::barred(&app, harness, &workdir)? {
            return Err(no.to_string());
        }
        let store = store(&app)?;
        store
            .set(
                Planned {
                    work,
                    id: id.clone(),
                    workdir,
                    harness,
                    at,
                    autonomy: setup.autonomy,
                    ask: setup.ask,
                    hooks: setup.hooks,
                    text,
                },
                now(),
            )
            .map_err(|e| e.to_string())?;
        // Darum hat sich der Mensch jetzt gekümmert.
        super::inbox::forget(&app, &format!("done:{id}"));
        store.list().map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn resume_cancel(app: AppHandle, id: String) -> Result<Vec<Planned>, String> {
    blocking(move || {
        let store = store(&app)?;
        store.cancel(&id).map_err(|e| e.to_string())?;
        super::inbox::poke(&app);
        store.list().map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn resume_list(app: AppHandle) -> Result<Vec<Planned>, String> {
    blocking(move || store(&app)?.list().map_err(|e| e.to_string())).await
}

/// Der letzte Verlauf in jeder dieser Arbeitskopien. Verläufe, deren
/// Arbeitskopie es nicht mehr gibt, verschwinden dabei.
#[tauri::command]
pub async fn resume_copies(
    app: AppHandle,
    paths: Vec<PathBuf>,
    sessions: State<'_, Sessions>,
) -> Result<Vec<SessionRecord>, String> {
    let live = sessions.live_ids();
    blocking(move || {
        let store = copies_store(&app)?;
        let mut found = Vec::new();
        for mut record in store.all() {
            let running = live.contains(&record.id);
            if !running && !record.project.exists() {
                cancel(&app, &record.id);
                store.delete(&record.id).map_err(|e| e.to_string())?;
            } else if paths.contains(&record.project) {
                if record.status == SessionStatus::Running && !running {
                    record.status = SessionStatus::Interrupted;
                }
                found.push(record);
            }
        }
        Ok::<_, String>(found)
    })
    .await
}

/// Älteres meldet der Posteingang nicht mehr. Im Verlauf steht es weiterhin.
const RECENT: i64 = 30 * 24 * 60 * 60;

/// Beim Start der App, bevor irgendein Agent läuft: Was mit ihr abbrach, kommt in
/// den Posteingang (ADR-0099).
pub fn recover(app: &AppHandle) {
    let tell = |place: Place, cut: CutOff| {
        // Eine gelöschte Arbeitskopie nimmt ihren Verlauf mit.
        let gone = place == Place::Parallel && !cut.project.exists();
        if !gone && now() - cut.at <= RECENT {
            super::inbox::finished(app, cut_off(&project_of(&cut.project), place, &cut));
        }
    };
    let sessions = history_dir(app).and_then(|dir| {
        HistoryStore::new(&dir)
            .recover(|cut| tell(Place::Session, cut))
            .map_err(|e| e.to_string())
    });
    let copies = copies_store(app).and_then(|store| {
        store
            .recover(|cut| tell(Place::Parallel, cut))
            .map_err(|e| e.to_string())
    });
    let flows = flows_dir(app).and_then(|dir| {
        FlowStore::new(&dir)
            .recover(|cut| tell(Place::Flow, cut))
            .map_err(|e| e.to_string())
    });
    for err in [sessions, copies, flows]
        .into_iter()
        .filter_map(Result::err)
    {
        fault("Unterbrochene Arbeit nicht erkannt", err);
    }
}

fn cut_off(project: &Path, place: Place, cut: &CutOff) -> Item {
    Job {
        id: 0,
        project,
        task: &cut.title,
        place,
        record: Some(&cut.id),
    }
    .cut_off(cut.asked.as_ref(), cut.at)
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            match store(&app).and_then(|s| s.take_due(now()).map_err(|e| e.to_string())) {
                Ok(due) => {
                    for planned in due.ready {
                        begin(&app, planned);
                    }
                    for planned in due.missed {
                        remind(&app, &planned, "DEVwerft war zur vereinbarten Zeit aus.");
                    }
                }
                Err(err) => fault("Vormerkungen nicht lesbar", err),
            }
            super::lead::wake(&app);
            std::thread::sleep(TICK);
        }
    });
}

#[derive(Clone, Serialize)]
struct Resumed {
    work: Work,
    id: String,
}

/// Arbeitet im Projekt gerade jemand, neben dem es nicht geht? Oft enden dort
/// mehrere Wartezeiten zugleich, dann kommt eins nach dem anderen dran (ADR-0098).
fn occupied(app: &AppHandle, planned: &Planned) -> bool {
    let usage = match planned.work {
        Work::Flow => Use::Alone,
        Work::Session => Use::of_session(planned.autonomy),
        Work::Parallel => Use::Reads,
    };
    app.state::<Arc<Agents>>()
        .obstacle(&planned.workdir, usage)
        .is_some()
}

/// Startet Vorgemerktes. Niemand schaut zu, deshalb gilt das Budget streng.
fn begin(app: &AppHandle, planned: Planned) {
    // Der Mensch war schneller.
    let running = match planned.work {
        Work::Flow => app.state::<Flows>().live_ids(),
        Work::Session | Work::Parallel => app.state::<Sessions>().live_ids(),
    };
    if running.contains(&planned.id) {
        return;
    }
    if occupied(app, &planned) {
        let later = Planned {
            at: now() + AGAIN,
            ..planned
        };
        if let Err(err) = store(app).and_then(|s| s.set(later, now()).map_err(|e| e.to_string())) {
            fault("Vormerkung nicht verschoben", err);
        }
        super::inbox::poke(app);
        return;
    }
    let nobody = Resumed {
        work: planned.work,
        id: planned.id.clone(),
    };
    if planned.work == Work::Flow {
        let quiet = Channel::new(|_| Ok(()));
        let resumed = super::flow::resume(
            app,
            &planned.id,
            None,
            planned.hooks,
            quiet,
            BudgetRule::Strict,
            Watch::Alone,
        );
        match resumed {
            Ok(_) => {
                let _ = app.emit(RESUMED, nobody);
            }
            Err(reason) => remind(app, &planned, &reason),
        }
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let setup = TurnSetup {
            autonomy: planned.autonomy,
            ask: planned.ask,
            hooks: planned.hooks,
            watch: Watch::Alone,
        };
        let quiet = Channel::new(|_| Ok(()));
        let text = Some(planned.text.as_str());
        let work = go_on(
            app.clone(),
            &planned.id,
            setup,
            text,
            quiet,
            BudgetRule::Strict,
        );
        if let Err(reason) = work.await {
            remind(&app, &planned, &reason);
        }
        let _ = app.emit(RESUMED, nobody);
    });
}

/// Was gerade an einer Nutzungsgrenze steht, für das Handy (ADR-0103).
pub(super) fn paused(app: &AppHandle) -> Result<Vec<Paused>, String> {
    let planned = store(app)?.list().map_err(|e| e.to_string())?;
    let limited = super::inbox::limited(app)?;
    let mut running = app.state::<Sessions>().live_ids();
    running.extend(app.state::<Flows>().live_ids());
    let flows = FlowStore::new(&flows_dir(app)?);
    Ok(history::paused(
        planned,
        limited,
        &running,
        |work, id| match work {
            Work::Flow => Halted::of_flow(flows.load(id).ok()?),
            Work::Session | Work::Parallel => load(app, id).ok().map(Halted::from),
        },
    ))
}

/// „Jetzt weiter“ am Handy. Wie alles von dort läuft es vorsichtig und mit
/// Rückfragen, auch wenn für später mehr vorgemerkt war (ADR-0078). Was gleich
/// feststeht, ist die Antwort, und die Vormerkung bleibt dann bestehen.
pub(super) fn from_phone(app: &AppHandle, id: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(QueueError::Empty.to_string());
    }
    let work = paused(app)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("Das wartet nicht mehr. Vielleicht geht es schon weiter.")?;
    let usage = match work.work {
        Work::Flow => Use::Alone,
        Work::Session => Use::of_session(Autonomy::Careful),
        Work::Parallel => Use::Reads,
    };
    super::sessions::phone_may_start(app, work.harness, &work.workdir, usage)?;
    let resumed = Resumed {
        work: work.work,
        id: work.id,
    };
    if resumed.work == Work::Flow {
        super::flow::resume(
            app,
            &resumed.id,
            Some(Autonomy::Careful),
            false,
            Channel::new(|_| Ok(())),
            BudgetRule::Strict,
            Watch::Present,
        )?;
        let _ = app.emit(RESUMED, resumed);
        return Ok(());
    }
    let (app, text) = (app.clone(), text.trim().to_string());
    tauri::async_runtime::spawn(async move {
        let setup = TurnSetup {
            autonomy: Autonomy::Careful,
            ask: true,
            hooks: false,
            watch: Watch::Present,
        };
        let quiet = Channel::new(|_| Ok(()));
        let rule = BudgetRule::Strict;
        let work = go_on(app.clone(), &resumed.id, setup, Some(&text), quiet, rule);
        if let Err(err) = work.await {
            fault("Vom Handy nicht fortgesetzt", err);
        }
        let _ = app.emit(RESUMED, resumed);
    });
    Ok(())
}

/// Es ging nicht von selbst weiter. Jetzt ist wieder der Mensch dran.
fn remind(app: &AppHandle, planned: &Planned, reason: &str) {
    let Some(title) = title(app, planned) else {
        // Inzwischen gelöscht.
        return;
    };
    super::inbox::finished(app, waiting(planned, &title, reason));
}

fn title(app: &AppHandle, planned: &Planned) -> Option<String> {
    match planned.work {
        Work::Flow => FlowStore::new(&flows_dir(app).ok()?)
            .load(&planned.id)
            .ok()
            .map(|r| r.title),
        Work::Session | Work::Parallel => load(app, &planned.id).ok().map(|r| r.title),
    }
}

fn waiting(planned: &Planned, title: &str, reason: &str) -> Item {
    Job {
        id: 0,
        project: &project_of(&planned.workdir),
        task: title,
        place: match planned.work {
            Work::Session => Place::Session,
            Work::Parallel => Place::Parallel,
            Work::Flow => Place::Flow,
        },
        record: Some(&planned.id),
    }
    .limited(reason, now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::harness::HarnessKind;
    use devwerft_core::inbox::Reason;

    #[test]
    fn unterbrochenes_fuehrt_zu_seiner_sitzung() {
        let cut = CutOff {
            id: "s1".into(),
            project: "/kopien/suche".into(),
            title: "Suche".into(),
            asked: None,
            at: 7,
        };
        let item = cut_off(Path::new("/projekt"), Place::Parallel, &cut);
        assert_eq!(item.project.as_deref(), Some(Path::new("/projekt")));
        assert_eq!((item.id.as_str(), item.at), ("done:s1", 7));
        assert_eq!((item.reason, item.place), (Reason::CutOff, Place::Parallel));
        assert_eq!(item.record.as_deref(), Some("s1"));
    }

    #[test]
    fn der_posteingang_fuehrt_zur_liegen_gebliebenen_arbeit() {
        let planned = Planned {
            work: Work::Flow,
            id: "ablauf".into(),
            workdir: "/projekt".into(),
            harness: HarnessKind::Claude,
            at: 0,
            autonomy: Autonomy::Careful,
            ask: false,
            hooks: false,
            text: String::new(),
        };
        let item = waiting(&planned, "Suche", "Das Budget ist aufgebraucht.");
        assert_eq!(item.id, "done:ablauf");
        assert_eq!(
            (item.reason, item.place),
            (Reason::LimitReached, Place::Flow)
        );
        assert_eq!(item.subject, "Suche");
        assert_eq!(item.record.as_deref(), Some("ablauf"));
        assert_eq!(item.detail, "Das Budget ist aufgebraucht.");
    }
}
