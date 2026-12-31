//! Vom leeren Rechner zum angemeldeten Agenten (ADR-0104). Das Installieren
//! dauert Minuten und läuft weiter, wenn man den Bereich verlässt; die
//! Oberfläche fragt den Stand ab.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use devwerft_core::browse;
use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::harness::{self, HarnessKind};
use devwerft_core::models::ModelStore;
#[cfg(debug_assertions)]
use devwerft_core::toolbox::Bundle;
use devwerft_core::toolbox::{
    AGENTS, Event, Held, Login, LoginStatus, Part, Phase, Places, Signed, Tool, Toolbox,
    ToolboxError, agent_page, places, signed_in,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tokio::sync::Notify;

use super::blocking;
use super::forge::Keyring;
use super::journey::fits;
use super::models::models_file;
use super::projects::Agents;

#[derive(Default)]
pub struct Tools {
    run: Mutex<Option<Run>>,
    login: Mutex<Option<Login>>,
    renewal: Mutex<Renewal>,
    /// Jemand will nicht bis zum nächsten Versuch warten.
    nudge: Notify,
    /// So oft lief beim Erneuern gerade etwas anderes.
    busy: AtomicU32,
}

/// Wie es um das Erneuern der eigenen Werkzeuge steht (ADR-0118).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Renewal {
    running: bool,
    /// Sobald kein Agent mehr arbeitet, geht es von selbst weiter.
    waiting: bool,
    error: Option<String>,
}

struct Run {
    status: Status,
    stop: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    agent: HarnessKind,
    running: bool,
    phase: Option<Phase>,
    /// Leer, wenn es um den Agenten geht.
    tool: Option<Tool>,
    done: u64,
    total: u64,
    error: Option<String>,
    /// Vom Nutzer angehalten, kein Fehler.
    stopped: bool,
}

impl Status {
    fn new(agent: HarnessKind) -> Self {
        Self {
            agent,
            running: true,
            phase: None,
            tool: None,
            done: 0,
            total: 0,
            error: None,
            stopped: false,
        }
    }

    fn note(&mut self, event: Event) {
        match event {
            Event::Phase(phase, tool) => {
                (self.phase, self.tool) = (Some(phase), tool);
                (self.done, self.total) = (0, 0);
            }
            Event::Bytes(done, total) => (self.done, self.total) = (done, total),
        }
    }

    fn finish(&mut self, result: Result<(), Failure>) {
        self.running = false;
        match result {
            Ok(()) => {}
            Err(Failure::Tool(ToolboxError::Stopped)) => self.stopped = true,
            Err(Failure::Tool(err)) => self.error = Some(err.to_string()),
            Err(Failure::Setup(text)) => self.error = Some(text),
        }
    }
}

enum Failure {
    Tool(ToolboxError),
    Setup(String),
}

impl Tools {
    fn runs(&self) -> MutexGuard<'_, Option<Run>> {
        self.run.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn login(&self) -> MutexGuard<'_, Option<Login>> {
        self.login.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn renewal(&self) -> MutexGuard<'_, Renewal> {
        self.renewal.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Installieren und Erneuern schreiben in denselben Ordner.
    fn begin_renewal(&self) -> Result<(), ToolboxError> {
        let run = self.runs();
        if run.as_ref().is_some_and(|run| run.status.running) {
            return Err(ToolboxError::InUse);
        }
        self.renewal().running = true;
        Ok(())
    }

    /// Hält das Ergebnis fest und sagt, wann der nächste Versuch lohnt. `None`:
    /// erst, wenn jemand darum bittet, oder nach dem nächsten Start.
    fn end_renewal(&self, result: Result<(), ToolboxError>) -> Option<Duration> {
        let mut renewal = self.renewal();
        *renewal = Renewal::default();
        if !matches!(result, Err(ToolboxError::InUse)) {
            self.busy.store(0, Ordering::Relaxed);
        }
        match result {
            Ok(()) | Err(ToolboxError::Stopped) => None,
            Err(ToolboxError::InUse) => {
                renewal.waiting = true;
                let tries = self.busy.fetch_add(1, Ordering::Relaxed);
                Some(busy_pause(tries))
            }
            Err(err) => {
                renewal.error = Some(err.to_string());
                (!matches!(err, ToolboxError::Kept(_))).then_some(TROUBLE_PAUSE)
            }
        }
    }

    fn begin(&self, agent: HarnessKind) -> Result<Arc<AtomicBool>, ToolboxError> {
        let mut run = self.runs();
        if self.renewal().running || run.as_ref().is_some_and(|run| run.status.running) {
            return Err(ToolboxError::Busy);
        }
        let stop = Arc::new(AtomicBool::new(false));
        *run = Some(Run {
            status: Status::new(agent),
            stop: Arc::clone(&stop),
        });
        Ok(stop)
    }

    fn update(&self, change: impl FnOnce(&mut Status)) {
        if let Some(run) = self.runs().as_mut() {
            change(&mut run.status);
        }
    }
}

/// Zum Ausprobieren in Entwicklungsständen: Archive von einem eigenen Server.
/// Was in der Datei fehlt, kommt weiter vom Hersteller.
#[cfg(debug_assertions)]
fn rehearse(toolbox: &mut Toolbox<'_, SystemRunner>) {
    let Some(file) = std::env::var_os("DEVWERFT_TOOLBOX_REHEARSAL") else {
        return;
    };
    let read = std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str::<Vec<Bundle>>(&text).map_err(|e| e.to_string()));
    match read {
        Ok(bundles) => {
            toolbox
                .bundles
                .retain(|own| bundles.iter().all(|b| b.tool != own.tool));
            toolbox.bundles.extend(bundles);
        }
        Err(err) => {
            devwerft_core::diagnostics::fault("Probe-Einstellungen für Werkzeuge unlesbar", err)
        }
    }
}

fn toolbox(places: &Places) -> Toolbox<'static, SystemRunner> {
    #[allow(unused_mut)]
    let mut toolbox = Toolbox::new(places.clone(), &SystemRunner);
    #[cfg(debug_assertions)]
    rehearse(&mut toolbox);
    toolbox
}

fn here() -> Result<&'static Places, ToolboxError> {
    places().ok_or(ToolboxError::Other)
}

#[derive(Debug, Clone, Serialize)]
pub struct Agent {
    kind: HarnessKind,
    label: &'static str,
    installed: bool,
    /// DEVwerft kann ihn installieren und anmelden.
    guided: bool,
    signed: Signed,
    /// Taugt für „Mein Produkt“.
    builds: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    parts: Vec<Part>,
    agents: Vec<Agent>,
}

/// Wer mit eigenem Modell arbeitet, braucht keine Anmeldung beim Anbieter.
fn own_model(file: &Path, agent: HarnessKind) -> bool {
    ModelStore::new(file, &Keyring)
        .load()
        .is_ok_and(|settings| settings.use_for.contains_key(&agent))
}

fn agents(models: &Path) -> Vec<Agent> {
    harness::detect(&SystemRunner)
        .into_iter()
        .map(|info| {
            let guided = AGENTS.contains(&info.kind);
            let signed = if !info.installed || !guided {
                Signed::Unknown
            } else if own_model(models, info.kind) {
                Signed::In
            } else {
                signed_in(&SystemRunner, info.kind)
            };
            Agent {
                kind: info.kind,
                label: info.label,
                installed: info.installed,
                guided,
                signed,
                builds: fits(info.autonomy),
            }
        })
        .collect()
}

/// Mit wem ein Produkt vom Handy beginnt, nach denselben Regeln wie `standing`
/// in `toolbox.ts`. Wer abgemeldet ist, kommt nicht infrage: Unterwegs kann
/// ihn niemand anmelden.
fn choose(agents: &[Agent], preferred: Option<HarnessKind>) -> Option<HarnessKind> {
    let able = || {
        agents
            .iter()
            .filter(|a| a.installed && a.builds && a.signed != Signed::Out)
            .map(|a| a.kind)
    };
    able()
        .find(|kind| Some(*kind) == preferred)
        .or_else(|| able().next())
}

pub fn builder(app: &AppHandle, preferred: Option<HarnessKind>) -> Option<HarnessKind> {
    choose(&agents(&models_file(app).ok()?), preferred)
}

#[tauri::command]
pub async fn toolbox_overview(app: AppHandle) -> Result<Overview, String> {
    let file = models_file(&app)?;
    blocking(move || {
        let parts = toolbox(here()?).parts();
        Ok::<_, ToolboxError>(Overview {
            parts,
            agents: agents(&file),
        })
    })
    .await
}

fn install(
    agent: HarnessKind,
    hooks: bool,
    stop: &Arc<AtomicBool>,
    on: &mut dyn FnMut(Event),
) -> Result<(), Failure> {
    let toolbox = toolbox(here().map_err(Failure::Tool)?);
    if AGENTS.contains(&agent) {
        toolbox.install(agent, stop, on)
    } else {
        // Diesen Agenten hat der Nutzer schon, ihm fehlt nur Git oder Node.js.
        toolbox.install_tools(stop, on)
    }
    .map_err(Failure::Tool)?;
    if stop.load(Ordering::Relaxed) {
        return Err(Failure::Tool(ToolboxError::Stopped));
    }
    on(Event::Phase(Phase::Setup, None));
    match Setup::new(&SystemRunner).prepare_harness(agent, None, hooks) {
        Ok(Readiness::Blocked { reason }) => Err(Failure::Setup(reason)),
        Ok(_) => Ok(()),
        Err(err) => Err(Failure::Setup(err.to_string())),
    }
}

/// Der Start der App hat Vorrang.
const FIRST_PAUSE: Duration = Duration::from_secs(60);
const BUSY_PAUSE: Duration = Duration::from_secs(5 * 60);
/// Oft fragt die App nur kurz nach einer Version, etwa beim Öffnen von „Einrichtung“.
const SHORT_PAUSE: Duration = Duration::from_secs(5);
/// Kein Netz oder kein Platz.
const TROUBLE_PAUSE: Duration = Duration::from_secs(60 * 60);

/// Erst bald wieder, dann immer seltener: Ein Agent arbeitet länger als eine
/// kurze Nachfrage.
fn busy_pause(tries: u32) -> Duration {
    SHORT_PAUSE
        .saturating_mul(2_u32.saturating_pow(tries))
        .min(BUSY_PAUSE)
}

/// Erneuert im Hintergrund, was DEVwerft selbst installiert hat, sobald diese
/// App neuere Fassungen kennt (ADR-0118).
pub fn start_renewal(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut pause = Some(FIRST_PAUSE);
        // Worum jemand gebeten hat, gilt auch noch nach dem Warten.
        let mut again = false;
        loop {
            let nudged = {
                let nudge = &app.state::<Tools>().nudge;
                match pause {
                    Some(pause) => tokio::time::timeout(pause, nudge.notified()).await.is_ok(),
                    None => {
                        nudge.notified().await;
                        true
                    }
                }
            };
            again |= nudged;
            let handle = app.clone();
            let done = tauri::async_runtime::spawn_blocking(move || renew(&handle, again)).await;
            // Nach einem Absturz darf der nächste Versuch beginnen.
            pause =
                done.unwrap_or_else(|_| app.state::<Tools>().end_renewal(Err(ToolboxError::Other)));
            again &= app.state::<Tools>().renewal().waiting;
        }
    });
}

fn renew(app: &AppHandle, again: bool) -> Option<Duration> {
    let tools = app.state::<Tools>();
    let result = tools.begin_renewal().and_then(|()| {
        let agents = app.state::<Arc<Agents>>();
        toolbox(here()?).renew(
            again,
            &|| agents.list().is_empty(),
            &Arc::default(),
            &mut |_| {},
        )
    });
    tools.end_renewal(result)
}

/// Was DEVwerft selbst installiert hat. Leer, wenn alles vom Nutzer kommt.
#[tauri::command]
pub async fn toolbox_held() -> Result<Vec<Held>, String> {
    blocking(|| Ok::<_, ToolboxError>(toolbox(here()?).held())).await
}

#[tauri::command]
pub fn toolbox_renewal(tools: State<'_, Tools>) -> Renewal {
    tools.renewal().clone()
}

/// Erneuert sofort, auch was hier schon einmal nicht lief.
#[tauri::command]
pub fn toolbox_renew(tools: State<'_, Tools>) {
    let mut renewal = tools.renewal();
    if !renewal.running {
        // Die Oberfläche soll nicht kurz „fertig“ zeigen, bevor es beginnt.
        *renewal = Renewal {
            running: true,
            ..Renewal::default()
        };
        tools.busy.store(0, Ordering::Relaxed);
        tools.nudge.notify_one();
    }
}

/// Beginnt mit dem Installieren und kehrt sofort zurück.
#[tauri::command]
pub fn toolbox_install(
    app: AppHandle,
    agent: HarnessKind,
    hooks: bool,
    tools: State<'_, Tools>,
) -> Result<(), String> {
    let stop = tools.begin(agent).map_err(|err| err.to_string())?;
    std::thread::spawn(move || {
        /// Auch nach einem Absturz darf der nächste Versuch beginnen.
        struct Guard(AppHandle);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0
                    .state::<Tools>()
                    .update(|status| status.running = false);
            }
        }
        let guard = Guard(app);
        let tools = guard.0.state::<Tools>();
        let result = install(agent, hooks, &stop, &mut |event| {
            tools.update(|status| status.note(event));
        });
        tools.update(|status| status.finish(result));
    });
    Ok(())
}

#[tauri::command]
pub fn toolbox_status(tools: State<'_, Tools>) -> Option<Status> {
    tools.runs().as_ref().map(|run| run.status.clone())
}

#[tauri::command]
pub fn toolbox_stop(tools: State<'_, Tools>) {
    if let Some(run) = tools.runs().as_ref() {
        run.stop.store(true, Ordering::Relaxed);
    }
}

/// Startet die Anmeldung des Agenten, eine laufende endet dabei.
#[tauri::command]
pub async fn toolbox_login(app: AppHandle, agent: HarnessKind, usage: bool) -> Result<(), String> {
    blocking(move || {
        let tools = app.state::<Tools>();
        // Erst beenden: Codex wartet auf einem festen Anschluss.
        *tools.login() = None;
        let login = Login::start(agent, usage)?;
        *tools.login() = Some(login);
        Ok::<_, ToolboxError>(())
    })
    .await
}

#[tauri::command]
pub fn toolbox_login_status(tools: State<'_, Tools>) -> Option<LoginStatus> {
    tools.login().as_ref().map(Login::status)
}

#[tauri::command]
pub fn toolbox_login_code(code: String, tools: State<'_, Tools>) -> Result<(), String> {
    tools
        .login()
        .as_ref()
        .ok_or(ToolboxError::Login)
        .and_then(|login| login.code(&code))
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn toolbox_login_stop(tools: State<'_, Tools>) {
    *tools.login() = None;
}

/// Was sich im Browser öffnen lässt. Adressen kommen nie aus der Oberfläche.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "page")]
pub enum Page {
    Tool { tool: Tool },
    Agent { agent: HarnessKind },
    Login,
}

#[tauri::command]
pub async fn toolbox_open(page: Page, tools: State<'_, Tools>) -> Result<(), String> {
    let url = match page {
        Page::Tool { tool } => Some(tool.page().to_string()),
        Page::Agent { agent } => agent_page(agent).map(str::to_string),
        Page::Login => tools.login().as_ref().and_then(|login| login.status().link),
    };
    let url = url.ok_or("Dazu gibt es keine Seite.")?;
    blocking(move || browse::link(&url)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vom_handy_baut_nur_wer_angemeldet_ist() {
        let agent = |kind, signed| Agent {
            kind,
            label: "",
            installed: true,
            guided: true,
            signed,
            builds: true,
        };
        let (claude, codex) = (HarnessKind::Claude, HarnessKind::Codex);
        let mut all = [agent(claude, Signed::Out), agent(codex, Signed::Unknown)];
        assert_eq!(choose(&all, Some(claude)), Some(codex));
        all[0].signed = Signed::In;
        assert_eq!(choose(&all, None), Some(claude));
        assert_eq!(choose(&all, Some(codex)), Some(codex));
        all[0].installed = false;
        all[1].builds = false;
        assert_eq!(choose(&all, Some(codex)), None);
    }

    #[test]
    fn nur_ein_durchgang_zur_zeit() {
        let tools = Tools::default();
        tools.begin(HarnessKind::Claude).unwrap();
        assert!(tools.begin(HarnessKind::Codex).is_err());
        tools.update(|status| {
            status.note(Event::Phase(Phase::Download, Some(Tool::Git)));
            status.note(Event::Bytes(1, 2));
        });
        let seen = tools.runs().as_ref().unwrap().status.clone();
        assert_eq!((seen.tool, seen.done, seen.total), (Some(Tool::Git), 1, 2));

        // Anhalten ist kein Fehler, alles andere schon.
        tools.update(|status| status.finish(Err(Failure::Tool(ToolboxError::Stopped))));
        let seen = tools.runs().as_ref().unwrap().status.clone();
        assert!(seen.stopped && !seen.running && seen.error.is_none());
        tools.begin(HarnessKind::Codex).unwrap();
        tools.update(|status| status.finish(Err(Failure::Tool(ToolboxError::Offline))));
        let seen = tools.runs().as_ref().unwrap().status.clone();
        assert!(seen.error.unwrap().contains("Internet"));
    }

    #[test]
    fn erneuern_und_installieren_kommen_sich_nicht_in_die_quere() {
        let tools = Tools::default();
        tools.begin_renewal().unwrap();
        assert_eq!(
            tools.begin(HarnessKind::Claude).unwrap_err(),
            ToolboxError::Busy
        );
        // Läuft gerade ein Agent, wartet es, ohne einen Fehler zu zeigen.
        let next = tools.end_renewal(Err(ToolboxError::InUse));
        assert_eq!(next, Some(SHORT_PAUSE));
        assert!(tools.renewal().waiting && tools.renewal().error.is_none());
        // Erst bald wieder, dann immer seltener.
        let mut pauses = (0..40).map(|_| tools.end_renewal(Err(ToolboxError::InUse)).unwrap());
        assert_eq!(pauses.next(), Some(SHORT_PAUSE * 2));
        assert_eq!(pauses.last(), Some(BUSY_PAUSE));
        tools.end_renewal(Ok(()));
        assert_eq!(
            tools.end_renewal(Err(ToolboxError::InUse)),
            Some(SHORT_PAUSE)
        );

        tools.begin(HarnessKind::Claude).unwrap();
        assert_eq!(tools.begin_renewal(), Err(ToolboxError::InUse));
        tools.update(|status| status.finish(Ok(())));
        tools.begin_renewal().unwrap();
        assert_eq!(
            tools.end_renewal(Err(ToolboxError::Offline)),
            Some(TROUBLE_PAUSE)
        );
        // Eine Fassung, die hier nicht läuft, käme sonst jede Stunde neu.
        assert_eq!(tools.end_renewal(Err(ToolboxError::Kept("Git"))), None);
        assert!(tools.renewal().error.is_some());
        assert_eq!(tools.end_renewal(Ok(())), None);
        assert_eq!(*tools.renewal(), Renewal::default());
    }

    #[test]
    fn seiten_kommen_als_namen() {
        let page = |text: &str| serde_json::from_str::<Page>(text);
        assert!(matches!(
            page(r#"{"page":"tool","tool":"node"}"#),
            Ok(Page::Tool { tool: Tool::Node })
        ));
        assert!(matches!(page(r#"{"page":"login"}"#), Ok(Page::Login)));
        assert!(page(r#"{"page":"https://example.org"}"#).is_err());
    }
}
