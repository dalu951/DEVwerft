//! Kopplung mit dem Mobile-Begleiter (ADR-0015). Der Geräteschlüssel des
//! Desktops liegt im Schlüsselbund, die Liste gekoppelter Geräte (nur
//! öffentliche Schlüssel und Namen) als JSON im App-Ordner.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_core::diagnostics;
use devwerft_core::ecc::SystemRunner;
use devwerft_core::explain::Choice;
use devwerft_core::flow::{FlowEvent, FlowRequest};
use devwerft_core::forge::SecretStore;
use devwerft_core::git::Repo;
use devwerft_core::harness::{Answer, Autonomy, HarnessKind, SessionEvent, SessionProcess, detect};
use devwerft_core::inbox::sources::Job;
use devwerft_core::inbox::{Item, Place};
use devwerft_core::project::belongs_to;
use devwerft_link::{
    Ability, Ask, DesktopLink, DesktopState, Network, News, OnlineBrief, PairedDevice, PausedWork,
    PinsBrief, ProjectBrief, RemoteStartKind, SecretKey, SessionSummary, new_secret_key,
    validate_relay_url,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tokio::sync::{broadcast, watch};

use super::forge::Keyring;
use super::journey::Accompanied;

const SECRET_KEY: &str = "link-secret-key";
const PAIRING_VALID: Duration = Duration::from_secs(300);

/// Laufende Agenten-Prozesse, geteilt zwischen Oberfläche und Handy.
pub type SessionMap = Arc<Mutex<HashMap<u64, SessionProcess>>>;

/// Einstellungen der Mobile-Kopplung (`link-settings.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkSettings {
    /// Opt-in: Erst wenn `true`, darf das Handy Sitzungen/Abläufe starten oder stoppen.
    #[serde(default)]
    pub remote_control: bool,
    /// Frühere Sitzungen und ganze Unterhaltungen am Handy zeigen (ADR-0078).
    #[serde(default)]
    pub history: bool,
    /// Nachrichten in bestehende Sitzungen annehmen. Braucht beides darüber.
    #[serde(default)]
    pub follow_up: bool,
    /// „Mein Produkt“ mit Bildern am Handy zeigen.
    #[serde(default)]
    pub product: bool,
    /// Dort Fragen beantworten und Wünsche annehmen. Braucht auch die Fernsteuerung.
    #[serde(default)]
    pub decide: bool,
    /// Neue Produkte vom Handy annehmen (ADR-0126). Braucht alles, was auch eine
    /// Antwort auf das Produktbild braucht.
    #[serde(default)]
    pub begin: bool,
    /// Hier entstehen sie. Ohne Angabe am üblichen Ort für neue Projekte.
    #[serde(default)]
    pub folder: Option<PathBuf>,
    /// Geänderte Dateien, Pull Requests und CI am Handy zeigen.
    #[serde(default)]
    pub changes: bool,
    /// Die Pins der Projektleitung am Handy zeigen (ADR-0144).
    #[serde(default)]
    pub pins: bool,
    /// Ihnen antworten, sie anhalten und fortsetzen. Braucht auch die Fernsteuerung.
    #[serde(default)]
    pub steer: bool,
    /// Optionales eigenes Relay (`https://…` oder lokal).
    #[serde(default)]
    pub relay_url: Option<String>,
}

impl LinkSettings {
    fn allows(&self, ability: Ability) -> bool {
        match ability {
            Ability::History => self.history,
            // Ohne Verlauf sähe man nicht, worauf man antwortet.
            Ability::FollowUp => self.remote_control && self.history && self.follow_up,
            Ability::Product => self.product,
            Ability::Changes => self.changes,
            Ability::Decide => self.remote_control && self.product && self.decide,
            // Ohne Antworten bliebe es beim Bild.
            Ability::Begin => self.allows(Ability::Decide) && self.begin,
            // Wer Aufträge starten darf, darf sich auch eine Frage erklären lassen.
            Ability::Explain => self.remote_control,
            Ability::Pins => self.pins,
            Ability::Steer => self.remote_control && self.pins && self.steer,
        }
    }
}

/// Was das Handy über eine Sitzung oder einen Ablauf weiß.
struct FeedEntry {
    task: String,
    running: bool,
    job: FeedJob,
    /// Der Mensch hat selbst angehalten.
    stopped: bool,
    /// Der Agent steht an einer Nutzungsgrenze.
    limited: bool,
    /// Offene Freigaben und Fragen (Anfrage-ID → Ereignis und seit wann).
    open: BTreeMap<String, (SessionEvent, i64)>,
    /// Wie weit ein Ablauf ist, siehe [`remember`].
    progress: Vec<FlowEvent>,
}

/// Merkt sich je Schritt eines Ablaufs den letzten Stand. Mehr braucht ein Handy
/// nicht, das zwischendurch weg war, und die Nachricht bleibt klein.
fn remember(progress: &mut Vec<FlowEvent>, event: &FlowEvent) {
    let cut = |text: &str, max| text.chars().take(max).collect::<String>();
    let mut event = event.clone();
    match &mut event {
        FlowEvent::Phase { detail, .. } => *detail = cut(detail, 200),
        FlowEvent::Retry { reason, .. } => *reason = cut(reason, 200),
        FlowEvent::Finished { summary, .. } => *summary = cut(summary, 1_000),
        FlowEvent::Resumed { .. } => {}
        _ => return,
    }
    progress.retain(|old| match (old, &event) {
        (FlowEvent::Phase { phase: a, .. }, FlowEvent::Phase { phase: b, .. })
        | (FlowEvent::Retry { phase: a, .. }, FlowEvent::Retry { phase: b, .. }) => a != b,
        (FlowEvent::Resumed { .. }, FlowEvent::Resumed { .. }) => false,
        _ => true,
    });
    progress.push(event);
}

/// Woher ein Auftrag kommt, für Handy und Posteingang.
pub struct FeedJob {
    /// Der Projektordner, auch wenn in einer Arbeitskopie gearbeitet wird.
    pub project: PathBuf,
    pub place: Place,
    /// Verlaufs-ID, falls es einen Verlauf gibt.
    pub record: Option<String>,
    /// Ein Schritt eines größeren Wegs, der sein Ende selbst meldet.
    pub part: bool,
}

impl FeedEntry {
    fn job(&self, id: u64) -> Job<'_> {
        Job {
            id,
            project: &self.job.project,
            task: &self.task,
            place: self.job.place,
            record: self.job.record.as_deref(),
        }
    }
}

/// Sitzungen und Feature-Abläufe, wie das Handy sie sieht. Wird von
/// `session_start` und `flow_start` gefüttert (ADR-0015, ADR-0026).
pub struct SessionFeed {
    next: AtomicU64,
    tasks: Mutex<BTreeMap<u64, FeedEntry>>,
    events: broadcast::Sender<(u64, serde_json::Value)>,
    processes: SessionMap,
    settings: Mutex<LinkSettings>,
    app: Mutex<Option<AppHandle>>,
    news: watch::Sender<News>,
    told: Mutex<Told>,
}

/// Was ein verbundenes Handy von selbst erfährt, wie es zuletzt war (ADR-0103).
#[derive(Default)]
struct Told {
    paused: Vec<PausedWork>,
    products: HashMap<PathBuf, Accompanied>,
    online: HashMap<PathBuf, OnlineBrief>,
    pins: HashMap<PathBuf, PinsBrief>,
}

impl SessionFeed {
    pub fn new(processes: SessionMap) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs().saturating_mul(1000))
            .unwrap_or(0);
        Self {
            next: AtomicU64::new(seed),
            tasks: Mutex::new(BTreeMap::new()),
            events: broadcast::channel(256).0,
            processes,
            settings: Mutex::default(),
            app: Mutex::new(None),
            news: watch::channel(News::default()).0,
            told: Mutex::default(),
        }
    }

    /// Verbindet den Feed mit dem `AppHandle`, damit er Projekte auflisten und
    /// Fernstarts an die Befehlsmodule übergeben kann. Lädt dabei auch die
    /// gespeicherte Opt-in-Einstellung.
    pub fn attach_app(&self, app: AppHandle) {
        if let Ok(settings) = load_settings(&app) {
            self.set_settings(settings);
        }
        *self.app.lock().unwrap_or_else(|e| e.into_inner()) = Some(app);
    }

    fn set_settings(&self, settings: LinkSettings) {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = settings;
    }

    fn settings(&self) -> std::sync::MutexGuard<'_, LinkSettings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn app_handle(&self) -> Option<AppHandle> {
        self.app.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Gemeinsame Nummern für Sitzungen und Abläufe, damit das Handy sie
    /// auseinanderhalten kann.
    pub fn next_id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, FeedEntry>> {
        self.tasks.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn started(&self, id: u64, task: &str, job: FeedJob) {
        let mut tasks = self.lock();
        let entry = FeedEntry {
            task: task.chars().take(200).collect(),
            running: true,
            job,
            stopped: false,
            limited: false,
            open: BTreeMap::new(),
            progress: Vec::new(),
        };
        // Geht eine Sitzung weiter, ist ihr letztes Ergebnis überholt.
        let old = entry.job.record.is_some().then(|| entry.job(id).done_id());
        tasks.insert(id, entry);
        // Nur die letzten 20 merken. Was läuft, bleibt, sonst ginge eine
        // offene Frage verloren.
        while tasks.len() > 20 {
            let Some(first) = tasks.iter().find(|(_, e)| !e.running).map(|(id, _)| *id) else {
                break;
            };
            tasks.remove(&first);
        }
        drop(tasks);
        if let (Some(app), Some(old)) = (self.app_handle(), old) {
            super::inbox::forget(&app, &old);
        }
    }

    /// Der Mensch hält selbst an. Das Ende ist dann keine Neuigkeit.
    pub fn stopped(&self, id: u64) {
        if let Some(entry) = self.lock().get_mut(&id) {
            entry.stopped = true;
        }
    }

    pub fn was_stopped(&self, id: u64) -> bool {
        self.lock().get(&id).is_some_and(|entry| entry.stopped)
    }

    /// Nach diesem Auftrag folgt gleich der nächste (ADR-0070). Erst dessen
    /// Ende ist eine Neuigkeit.
    pub fn goes_on(&self, id: u64) {
        if let Some(entry) = self.lock().get_mut(&id) {
            entry.job.part = true;
        }
    }

    fn limited(&self, id: u64) {
        if let Some(entry) = self.lock().get_mut(&id) {
            entry.limited = true;
        }
    }

    /// Offene Fragen und Freigaben für den Posteingang.
    pub fn waiting(&self) -> Vec<Item> {
        self.lock()
            .iter()
            .flat_map(|(id, entry)| {
                entry
                    .open
                    .values()
                    .filter_map(|(event, at)| entry.job(*id).asks(event, *at))
            })
            .collect()
    }

    /// Sitzungen, deren Agent gerade auf eine Antwort des Menschen wartet.
    pub fn asking(&self) -> Vec<String> {
        self.lock()
            .iter()
            .filter(|(_, entry)| !entry.open.is_empty())
            .map(|(id, _)| super::sessions::agent_key(*id))
            .collect()
    }

    /// Eine offene Auswahlfrage: Projekt, Unterhaltung und die Frage selbst.
    pub fn question(
        &self,
        id: u64,
        request: &str,
        nr: usize,
    ) -> Result<(PathBuf, Option<String>, Choice), String> {
        let tasks = self.lock();
        let entry = tasks.get(&id);
        let asked = entry.and_then(|entry| match entry.open.get(request) {
            Some((SessionEvent::Question { questions, .. }, _)) => {
                Some((entry, questions.get(nr)?))
            }
            _ => None,
        });
        let (entry, question) =
            asked.ok_or("Diese Anfrage ist schon beantwortet oder nicht mehr offen.")?;
        Ok((
            entry.job.project.clone(),
            entry.job.record.clone(),
            Choice::asked(question, &entry.task),
        ))
    }

    /// Schließt einen Auftrag ab und meldet das Ergebnis dem Posteingang.
    fn finish(&self, id: u64, success: bool, summary: &str) {
        let done = {
            let mut tasks = self.lock();
            let Some(entry) = tasks.get_mut(&id) else {
                return;
            };
            entry.running = false;
            entry.open.clear();
            let now = super::history::now();
            (!entry.stopped && !entry.job.part).then(|| {
                if entry.limited {
                    entry.job(id).limited(summary, now)
                } else {
                    entry.job(id).done(success, summary, now)
                }
            })
        };
        if let Some(app) = self.app_handle() {
            match done {
                Some(item) => super::inbox::finished(&app, item),
                None => super::inbox::poke(&app),
            }
        }
    }

    /// Schließt einen Auftrag nur ab, falls er noch als laufend gilt.
    pub(super) fn finish_if_running(&self, id: u64, success: bool, summary: &str) {
        let running = self.lock().get(&id).is_some_and(|e| e.running);
        if running {
            self.finish(id, success, summary);
        }
    }

    pub fn publish(&self, id: u64, event: &SessionEvent) {
        let Ok(value) = serde_json::to_value(event) else {
            return;
        };
        match event {
            SessionEvent::Approval { request_id, .. }
            | SessionEvent::Question { request_id, .. } => {
                if let Some(entry) = self.lock().get_mut(&id) {
                    let since = super::history::now();
                    entry
                        .open
                        .insert(request_id.clone(), (event.clone(), since));
                }
                self.poke();
            }
            SessionEvent::Answered { request_id, .. } => {
                if let Some(entry) = self.lock().get_mut(&id) {
                    entry.open.remove(request_id);
                }
                self.poke();
            }
            SessionEvent::Limit { .. } => self.limited(id),
            SessionEvent::Finished {
                success, summary, ..
            } => self.finish(id, *success, summary),
            _ => {}
        }
        // Kein Empfänger verbunden ist kein Fehler.
        let _ = self.events.send((id, value));
    }

    /// Sieht nach, ob ein verbundenes Handy etwas Neues wissen muss. Der
    /// Posteingang ruft das bei jedem Anstoß auf.
    pub fn look_again(&self, app: &AppHandle) {
        let now = Told {
            paused: self.paused_work(app),
            products: self.products(app),
            online: self.online(app),
            pins: self.pins(app),
        };
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        let same =
            told.products == now.products && told.online == now.online && told.pins == now.pins;
        let news = News {
            status: u64::from(told.paused != now.paused),
            projects: u64::from(!same),
        };
        *told = now;
        self.tell(news);
    }

    fn tell(&self, more: News) {
        self.news.send_if_modified(|news| {
            news.status += more.status;
            news.projects += more.projects;
            more != News::default()
        });
    }

    fn products(&self, app: &AppHandle) -> HashMap<PathBuf, Accompanied> {
        if self.settings().allows(Ability::Product) {
            super::journey::accompanied(app)
        } else {
            HashMap::new()
        }
    }

    /// Ob veröffentlichte Produkte laufen. Gehört zu „Mein Produkt“.
    fn online(&self, app: &AppHandle) -> HashMap<PathBuf, OnlineBrief> {
        if !self.settings().allows(Ability::Product) {
            return HashMap::new();
        }
        super::uptime::briefs(app).unwrap_or_else(|err| {
            diagnostics::fault("Wächter fürs Handy nicht lesbar", err);
            HashMap::new()
        })
    }

    fn pins(&self, app: &AppHandle) -> HashMap<PathBuf, PinsBrief> {
        if !self.settings().allows(Ability::Pins) {
            return HashMap::new();
        }
        super::lead::briefs(app).unwrap_or_else(|err| {
            diagnostics::fault("Pins fürs Handy nicht lesbar", err);
            HashMap::new()
        })
    }

    /// Was an einer Nutzungsgrenze steht, aus den bekannten Projekten.
    fn paused_work(&self, app: &AppHandle) -> Vec<PausedWork> {
        let found = super::resume::paused(app).unwrap_or_else(|err| {
            diagnostics::fault("Pausierte Arbeit nicht lesbar", err);
            Vec::new()
        });
        // Meist ruht nichts, dann braucht es auch die Projektliste nicht.
        if found.is_empty() {
            return Vec::new();
        }
        let known = super::projects::registry(app)
            .ok()
            .and_then(|r| r.load().ok())
            .map(|list| list.projects)
            .unwrap_or_default();
        let tasks = self.lock();
        found
            .into_iter()
            .filter_map(|work| {
                let folder = super::history::project_of(&work.workdir);
                let project = known.iter().find(|p| p.path == folder)?;
                Some(PausedWork {
                    session: tasks
                        .iter()
                        .rev()
                        .find(|(_, e)| e.job.record.as_deref() == Some(&work.id))
                        .map(|(id, _)| *id),
                    task: work.title,
                    project: project.name.clone(),
                    agent: work.harness.label().into(),
                    until: work.until,
                    at: work.at,
                    id: work.id,
                })
            })
            .collect()
    }

    fn poke(&self) {
        if let Some(app) = self.app_handle() {
            app.state::<Arc<super::projects::Agents>>().stir();
            super::inbox::poke(&app);
        }
    }

    /// Meldungen des geführten Ablaufs (ADR-0012) als `{"kind":"flow", …}`.
    pub fn publish_flow(&self, id: u64, event: &FlowEvent) {
        if let Some(entry) = self.lock().get_mut(&id) {
            remember(&mut entry.progress, event);
        }
        match event {
            FlowEvent::Limit { .. } => self.limited(id),
            FlowEvent::Finished {
                success, summary, ..
            } => self.finish(id, *success, summary),
            _ => {}
        }
        if let Ok(event) = serde_json::to_value(event) {
            let _ = self
                .events
                .send((id, serde_json::json!({ "kind": "flow", "event": event })));
        }
    }

    /// Beantwortet eine Anfrage, egal ob vom Desktop oder vom Handy.
    pub fn answer(&self, id: u64, request: &str, answer: &Answer) -> Result<(), String> {
        let handle = self
            .processes
            .lock()
            .map_err(|e| e.to_string())?
            .get(&id)
            .ok_or("Diese Sitzung läuft nicht mehr.")?
            .handle();
        handle.answer(request, answer).map_err(|e| e.to_string())
    }
}

fn pick_harness(requested: Option<&str>) -> Result<HarnessKind, String> {
    if let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        return HarnessKind::ALL
            .into_iter()
            .find(|k| k.program() == raw)
            .ok_or_else(|| format!("Unbekannter Agent: {raw}"));
    }
    detect(&SystemRunner)
        .into_iter()
        .find(|info| info.installed && info.autonomy.contains(&Autonomy::Careful))
        .map(|info| info.kind)
        .ok_or_else(|| "Kein unterstützter Agent ist auf dem Desktop installiert.".into())
}

impl DesktopState for SessionFeed {
    fn sessions(&self) -> Vec<SessionSummary> {
        self.lock()
            .iter()
            .rev()
            .map(|(id, entry)| SessionSummary {
                id: *id,
                task: entry.task.clone(),
                running: entry.running,
                flow: entry.job.place == Place::Flow,
                conversation: match entry.job.place {
                    Place::Session | Place::Parallel => entry.job.record.clone(),
                    _ => None,
                },
                open: entry
                    .open
                    .values()
                    .filter_map(|(event, _)| serde_json::to_value(event).ok())
                    .collect(),
                progress: entry
                    .progress
                    .iter()
                    .filter_map(|event| serde_json::to_value(event).ok())
                    .collect(),
            })
            .collect()
    }

    fn paused(&self) -> Vec<PausedWork> {
        self.app_handle()
            .map(|app| self.paused_work(&app))
            .unwrap_or_default()
    }

    fn news(&self) -> watch::Receiver<News> {
        self.news.subscribe()
    }

    fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)> {
        self.events.subscribe()
    }

    fn answer(&self, session: u64, request: &str, answer: serde_json::Value) -> Result<(), String> {
        if !self.remote_control_enabled() {
            return Err("Fernsteuerung ist am Desktop deaktiviert.".into());
        }
        let answer: Answer =
            serde_json::from_value(answer).map_err(|_| "Unbekannte Antwort.".to_string())?;
        SessionFeed::answer(self, session, request, &answer)
    }

    fn projects(&self) -> Vec<ProjectBrief> {
        let Some(app) = self.app_handle() else {
            return Vec::new();
        };
        let Ok(reg) = super::projects::registry(&app) else {
            return Vec::new();
        };
        let Ok(list) = reg.load() else {
            return Vec::new();
        };
        let products = self.products(&app);
        let (mut online, mut pins) = (self.online(&app), self.pins(&app));
        let running_agents = app.state::<Arc<super::projects::Agents>>().list();
        list.projects
            .into_iter()
            .map(|entry| {
                let (branch, dirty) = match Repo::open(&entry.path) {
                    Ok(repo) => {
                        let branch = repo.info().ok().and_then(|i| i.head_branch);
                        let dirty = repo.status().map(|s| s.len()).unwrap_or(0);
                        (branch, dirty)
                    }
                    Err(_) => (None, 0),
                };
                let running = running_agents
                    .iter()
                    .filter(|a| belongs_to(&entry.path, &a.workdir))
                    .count();
                let product = products.get(&entry.path);
                ProjectBrief {
                    product: product.is_some(),
                    product_waits: product.is_some_and(|p| p.waits),
                    product_resumes: product.and_then(|p| p.resumes),
                    online: online.remove(&entry.path),
                    pins: pins.remove(&entry.path),
                    id: entry.id,
                    name: entry.name,
                    branch,
                    dirty,
                    running,
                }
            })
            .collect()
    }

    fn remote_control_enabled(&self) -> bool {
        self.settings().remote_control
    }

    fn start_remote(
        &self,
        project_id: &str,
        kind: RemoteStartKind,
        task: &str,
        harness: Option<&str>,
    ) -> Result<u64, String> {
        if !self.remote_control_enabled() {
            return Err("Fernsteuerung ist am Desktop deaktiviert.".into());
        }
        let task = task.trim();
        if task.is_empty() {
            return Err("Die Aufgabe darf nicht leer sein.".into());
        }
        let app = self
            .app_handle()
            .ok_or_else(|| "Desktop ist noch nicht bereit.".to_string())?;
        let reg = super::projects::registry(&app)?;
        let list = reg.load().map_err(|e| e.to_string())?;
        let project = list
            .projects
            .into_iter()
            .find(|p| p.id == project_id)
            .ok_or_else(|| "Dieses Projekt ist auf dem Desktop nicht bekannt.".to_string())?;
        if !project.path.is_dir() {
            return Err("Der Projektordner existiert nicht mehr.".into());
        }
        let harness = pick_harness(harness)?;
        match kind {
            RemoteStartKind::Session => {
                super::sessions::start_from_phone(&app, harness, &project.path, task)
            }
            RemoteStartKind::Flow => super::flow::start_headless(
                app,
                FlowRequest {
                    harness,
                    workdir: project.path,
                    goal: task.to_string(),
                    autonomy: Autonomy::Careful,
                    publish: false,
                    task: None,
                    research: None,
                    issue: None,
                    attachments: None,
                    prove: false,
                },
            ),
        }
    }

    fn stop_session(&self, session: u64) -> Result<(), String> {
        if !self.remote_control_enabled() {
            return Err("Fernsteuerung ist am Desktop deaktiviert.".into());
        }
        self.stopped(session);
        if let Ok(processes) = self.processes.lock()
            && let Some(process) = processes.get(&session)
        {
            process.stop();
            return Ok(());
        }
        if let Some(app) = self.app_handle()
            && app.state::<super::flow::Flows>().stop_by_id(session)
        {
            return Ok(());
        }
        // Wird noch vorbereitet: Der Start sieht nach, ob angehalten wurde.
        if self.lock().get(&session).is_some_and(|e| e.running) {
            return Ok(());
        }
        Err("Diese Sitzung läuft nicht mehr.".into())
    }

    fn allows(&self, ability: Ability) -> Option<bool> {
        Some(self.settings().allows(ability))
    }

    fn ask(&self, ask: Ask) -> Result<serde_json::Value, String> {
        let app = self
            .app_handle()
            .ok_or_else(|| "Desktop ist noch nicht bereit.".to_string())?;
        super::remote::answer(&app, ask)
    }
}

struct LinkState {
    desktop: Option<Arc<DesktopLink>>,
    relay_url: Option<String>,
}

/// Der laufende iroh-Endpunkt, sobald er gebraucht wird.
pub struct Link(tokio::sync::Mutex<LinkState>);

impl Default for Link {
    fn default() -> Self {
        Self(tokio::sync::Mutex::new(LinkState {
            desktop: None,
            relay_url: None,
        }))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PairingInfo {
    /// Text für den QR-Code und zum Abtippen/Einfügen.
    pub ticket: String,
    /// QR-Code als SVG.
    pub qr_svg: String,
    pub code: String,
    pub valid_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinkStatus {
    pub running: bool,
    pub pairing: bool,
    pub desktop: String,
    pub devices: Vec<PairedDevice>,
    pub settings: LinkSettings,
}

fn config_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join(name))
        .map_err(|e| e.to_string())
}

fn devices_file(app: &AppHandle) -> Result<PathBuf, String> {
    config_file(app, "devices.json")
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    config_file(app, "link-settings.json")
}

fn normalize_relay(raw: Option<String>) -> Result<Option<String>, String> {
    let Some(trimmed) = raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    validate_relay_url(&trimmed).map_err(|e| e.to_string())?;
    Ok(Some(trimmed))
}

fn load_settings(app: &AppHandle) -> Result<LinkSettings, String> {
    devwerft_core::damaged::read(&settings_file(app)?).map_err(|e| e.to_string())
}

/// Ordner für Produkte, die am Handy beginnen.
pub fn new_products(app: &AppHandle) -> Result<PathBuf, String> {
    load_settings(app)?
        .folder
        .or_else(|| super::project::project_default_parent().map(PathBuf::from))
        .ok_or_else(|| {
            "Der Ordner für neue Produkte fehlt am Rechner. Wähle dort unter „Handy“ einen anderen."
                .into()
        })
}

fn save_settings(app: &AppHandle, settings: &LinkSettings) -> Result<(), String> {
    let file = settings_file(app)?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    devwerft_core::storage::write_atomic(&file, (text + "\n").as_bytes()).map_err(|e| e.to_string())
}

fn load_devices(app: &AppHandle) -> Result<Vec<PairedDevice>, String> {
    devwerft_core::damaged::read(&devices_file(app)?).map_err(|e| e.to_string())
}

fn save_devices(file: &std::path::Path, devices: &[PairedDevice]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(devices).map_err(|e| e.to_string())?;
    devwerft_core::storage::write_atomic(file, text.as_bytes()).map_err(|e| e.to_string())
}

fn network_for(relay_url: Option<&str>) -> Network {
    match relay_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(url) => Network::CustomRelay(url.to_string()),
        None => Network::Internet,
    }
}

fn desktop_key() -> Result<SecretKey, String> {
    let to_hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if let Some(hex) = Keyring.get(SECRET_KEY).map_err(|e| e.to_string())? {
        let trimmed = hex.trim();
        if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Gespeicherter Desktop-Schlüssel ist beschädigt.".into());
        }
        let mut arr = [0u8; 32];
        for (i, slot) in arr.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&trimmed[i * 2..i * 2 + 2], 16)
                .map_err(|_| "Gespeicherter Desktop-Schlüssel ist beschädigt.".to_string())?;
        }
        return Ok(SecretKey::from_bytes(&arr));
    }
    let key = new_secret_key();
    Keyring
        .set(SECRET_KEY, &to_hex(&key.to_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(key)
}

fn desktop_name() -> String {
    let name: String = gethostname::gethostname()
        .to_string_lossy()
        .trim()
        .chars()
        .take(60)
        .collect();
    if name.is_empty() {
        "Desktop".into()
    } else {
        name
    }
}

async fn ensure_running<'a>(
    app: &AppHandle,
    link: &'a Link,
) -> Result<tokio::sync::MutexGuard<'a, LinkState>, String> {
    let mut guard = link.0.lock().await;
    if guard.desktop.is_none() {
        let devices = load_devices(app)?;
        let file = devices_file(app)?;
        let settings = load_settings(app)?;
        let key = tauri::async_runtime::spawn_blocking(desktop_key)
            .await
            .map_err(|e| e.to_string())??;
        let feed: Arc<SessionFeed> = app.state::<Arc<SessionFeed>>().inner().clone();
        feed.attach_app(app.clone());
        feed.set_settings(settings.clone());
        let started = DesktopLink::start(
            key,
            desktop_name(),
            devices,
            move |d| {
                if let Err(err) = save_devices(&file, d) {
                    diagnostics::fault("Geräteliste konnte nicht gespeichert werden", err);
                }
            },
            feed,
            network_for(settings.relay_url.as_deref()),
        )
        .await
        .map_err(|e| e.to_string())?;
        guard.desktop = Some(Arc::new(started));
        guard.relay_url = settings.relay_url;
    }
    Ok(guard)
}

/// Trennt das Handy beim Beenden. Sonst hielte es die Verbindung noch eine halbe
/// Minute für lebendig. Das Beenden wartet darauf höchstens eine Sekunde.
pub fn hang_up(app: &AppHandle) {
    let link = app.state::<Link>();
    tauri::async_runtime::block_on(async {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            if let Some(desktop) = link.0.lock().await.desktop.take() {
                desktop.shutdown_ref().await;
            }
        })
        .await;
    });
}

/// Startet die Verbindungsbereitschaft beim App-Start, wenn schon ein Handy
/// gekoppelt ist.
pub fn start_if_paired(app: &AppHandle) {
    match load_devices(app) {
        Ok(d) if d.is_empty() => return,
        Ok(_) => {}
        Err(err) => {
            diagnostics::fault("Geräteliste konnte nicht geladen werden", err);
            return;
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let link = app.state::<Link>();
        if let Err(err) = ensure_running(&app, &link).await {
            diagnostics::fault("Mobile-Kopplung konnte nicht gestartet werden", err);
        }
    });
}

fn build_status(
    app: &AppHandle,
    guard: &LinkState,
    settings: &LinkSettings,
) -> Result<LinkStatus, String> {
    Ok(match guard.desktop.as_ref() {
        Some(l) => LinkStatus {
            running: true,
            pairing: l.pairing_active(),
            desktop: desktop_name(),
            devices: l.devices(),
            settings: settings.clone(),
        },
        None => LinkStatus {
            running: false,
            pairing: false,
            desktop: desktop_name(),
            devices: load_devices(app)?,
            settings: settings.clone(),
        },
    })
}

#[tauri::command]
pub async fn link_status(app: AppHandle, link: State<'_, Link>) -> Result<LinkStatus, String> {
    let settings = load_settings(&app)?;
    let guard = link.0.lock().await;
    build_status(&app, &guard, &settings)
}

#[tauri::command]
pub async fn link_pair(app: AppHandle, link: State<'_, Link>) -> Result<PairingInfo, String> {
    // Sperre vor `begin_pairing` freigeben, da `endpoint.online()` bis zu 5 s warten kann.
    let desktop = {
        let guard = ensure_running(&app, &link).await?;
        Arc::clone(guard.desktop.as_ref().expect("läuft"))
    };
    let ticket = desktop.begin_pairing(PAIRING_VALID).await;
    let text = ticket.encode();
    let qr_svg = super::share::qr(&text)?;
    Ok(PairingInfo {
        ticket: text,
        qr_svg,
        code: ticket.code,
        valid_seconds: PAIRING_VALID.as_secs(),
    })
}

#[tauri::command]
pub async fn link_cancel_pairing(link: State<'_, Link>) -> Result<(), String> {
    if let Some(l) = link.0.lock().await.desktop.as_ref() {
        l.cancel_pairing();
    }
    Ok(())
}

#[tauri::command]
pub async fn link_remove_device(
    app: AppHandle,
    link: State<'_, Link>,
    id: String,
) -> Result<(), String> {
    match link.0.lock().await.desktop.as_ref() {
        Some(l) => l.revoke(&id),
        None => {
            let mut devices = load_devices(&app)?;
            devices.retain(|d| d.id != id);
            save_devices(&devices_file(&app)?, &devices)?;
        }
    }
    Ok(())
}

/// Speichert, was das Handy darf, und ein eigenes Relay. Ändert sich
/// das Relay bei laufendem Endpunkt, wird dieser sauber neu gestartet.
#[tauri::command]
pub async fn link_settings_save(
    app: AppHandle,
    link: State<'_, Link>,
    mut settings: LinkSettings,
) -> Result<LinkStatus, String> {
    let relay_url = normalize_relay(settings.relay_url.take())?;
    settings.relay_url.clone_from(&relay_url);
    save_settings(&app, &settings)?;
    let feed = app.state::<Arc<SessionFeed>>();
    feed.set_settings(settings.clone());
    // Ein verbundenes Handy zeigt gleich, was es jetzt darf.
    feed.tell(News {
        status: 0,
        projects: 1,
    });

    let need_restart = {
        let mut guard = link.0.lock().await;
        if guard.desktop.is_some() && guard.relay_url != relay_url {
            if let Some(old) = guard.desktop.take() {
                old.shutdown_ref().await;
            }
            true
        } else {
            false
        }
    };
    if need_restart {
        let guard = ensure_running(&app, &link).await?;
        return build_status(&app, &guard, &settings);
    }
    let guard = link.0.lock().await;
    build_status(&app, &guard, &settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::flow::{Phase, PhaseState};

    #[test]
    fn vom_ablauf_bleibt_je_schritt_der_letzte_stand() {
        let mut progress = Vec::new();
        let phase = |phase, state| FlowEvent::Phase {
            phase,
            state,
            detail: "x".repeat(5_000),
        };
        for round in 1..50 {
            remember(&mut progress, &phase(Phase::Plan, PhaseState::Running));
            remember(&mut progress, &phase(Phase::Plan, PhaseState::Done));
            remember(
                &mut progress,
                &FlowEvent::Retry {
                    phase: Phase::Implement,
                    round,
                    reason: "Tests rot".into(),
                },
            );
            remember(
                &mut progress,
                &FlowEvent::Activity {
                    phase: Phase::Implement,
                    tool: "Edit".into(),
                    detail: String::new(),
                },
            );
        }
        remember(&mut progress, &phase(Phase::Implement, PhaseState::Running));
        assert_eq!(progress.len(), 3);
        assert!(
            matches!(&progress[0], FlowEvent::Phase { state: PhaseState::Done, detail, .. } if detail.len() == 200)
        );
        assert!(matches!(progress[1], FlowEvent::Retry { round: 49, .. }));
        assert!(matches!(
            progress[2],
            FlowEvent::Phase {
                phase: Phase::Implement,
                ..
            }
        ));
    }

    #[test]
    fn erklaeren_laesst_sich_nur_eine_offene_frage() {
        let feed = SessionFeed::new(SessionMap::default());
        let job = FeedJob {
            project: "/p".into(),
            place: Place::Session,
            record: Some("a-1".into()),
            part: false,
        };
        feed.started(7, "Richte die Datenbank ein", job);
        let asked = serde_json::json!({
            "kind": "question",
            "request_id": "r1",
            "questions": [{ "question": "Welche?", "options": [{ "label": "SQLite" }] }],
        });
        feed.publish(7, &serde_json::from_value(asked).unwrap());

        let (project, record, choice) = feed.question(7, "r1", 0).unwrap();
        assert_eq!(project, PathBuf::from("/p"));
        assert_eq!(record.as_deref(), Some("a-1"));
        assert_eq!(choice.question, "Welche?");
        assert_eq!(choice.options[0].label, "SQLite");
        assert_eq!(choice.topic, "Richte die Datenbank ein");
        for (id, request, nr) in [(8, "r1", 0), (7, "r2", 0), (7, "r1", 1)] {
            assert!(feed.question(id, request, nr).is_err());
        }

        let answered = serde_json::json!({
            "kind": "answered", "request_id": "r1", "summary": "SQLite",
        });
        feed.publish(7, &serde_json::from_value(answered).unwrap());
        assert!(feed.question(7, "r1", 0).is_err());
    }

    #[test]
    fn neues_ist_nach_einem_update_erst_einmal_aus() {
        let old: LinkSettings = serde_json::from_str(r#"{"remote_control": true}"#).unwrap();
        assert!(old.remote_control);
        // Erklären lassen ist nichts Neues: Die Fernsteuerung startet Agenten schon.
        for ability in Ability::ALL {
            let known = ability == Ability::Explain;
            assert_eq!(old.allows(ability), known, "{}", ability.name());
        }
        assert!(!LinkSettings::default().allows(Ability::Explain));
    }

    #[test]
    fn schreiben_braucht_auch_lesen_und_fernsteuerung() {
        let all = LinkSettings {
            remote_control: true,
            history: true,
            follow_up: true,
            product: true,
            decide: true,
            begin: true,
            folder: None,
            changes: true,
            pins: true,
            steer: true,
            relay_url: None,
        };
        assert!(Ability::ALL.into_iter().all(|a| all.allows(a)));
        let left = |change: fn(&mut LinkSettings)| {
            let mut settings = all.clone();
            change(&mut settings);
            Ability::ALL.map(|a| settings.allows(a))
        };
        // Verlauf, Nachrichten, Produkt, Entscheiden, Änderungen, Erklären, Beginnen,
        // Pins, Lenken.
        assert_eq!(
            left(|s| s.remote_control = false),
            [true, false, true, false, true, false, false, true, false]
        );
        assert_eq!(
            left(|s| s.history = false),
            [false, false, true, true, true, true, true, true, true]
        );
        assert_eq!(
            left(|s| s.follow_up = false),
            [true, false, true, true, true, true, true, true, true]
        );
        assert_eq!(
            left(|s| s.product = false),
            [true, true, false, false, true, true, false, true, true]
        );
        assert_eq!(
            left(|s| s.decide = false),
            [true, true, true, false, true, true, false, true, true]
        );
        assert_eq!(
            left(|s| s.begin = false),
            [true, true, true, true, true, true, false, true, true]
        );
        assert_eq!(
            left(|s| s.changes = false),
            [true, true, true, true, false, true, true, true, true]
        );
        assert_eq!(
            left(|s| s.pins = false),
            [true, true, true, true, true, true, true, false, false]
        );
        assert_eq!(
            left(|s| s.steer = false),
            [true, true, true, true, true, true, true, true, false]
        );
    }

    #[test]
    fn desktop_state_antwort_braucht_fernsteuerung() {
        let feed = SessionFeed::new(SessionMap::default());
        let err =
            DesktopState::answer(&feed, 7, "r1", serde_json::json!({"kind": "allow"})).unwrap_err();
        assert_eq!(err, "Fernsteuerung ist am Desktop deaktiviert.");

        feed.set_settings(LinkSettings {
            remote_control: true,
            ..LinkSettings::default()
        });
        let err =
            DesktopState::answer(&feed, 7, "r1", serde_json::json!({"kind": "allow"})).unwrap_err();
        assert_eq!(err, "Diese Sitzung läuft nicht mehr.");
    }
}
