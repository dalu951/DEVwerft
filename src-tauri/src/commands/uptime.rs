//! Wächter für veröffentlichte Produkte (ADR-0073): sieht im Hintergrund nach,
//! solange DEVwerft läuft. Störungen gehen in den Posteingang. Die Regeln stehen
//! in `devwerft_core::uptime`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use devwerft_core::diagnostics::fault;
use devwerft_core::forge::SecretStore;
use devwerft_core::inbox::{Item, sources};
use devwerft_core::journey::MendReport;
use devwerft_core::uptime::{
    Certificate, Fault, Registration, Subject, Trouble, Turn, UptimeStore, Verdict, Watch, Web,
    host, label_package, look, new_key,
};
use devwerft_core::url::validate_http_url;
use devwerft_link::OnlineBrief;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::forge::Keyring;
use super::history::now;

const CHANGED: &str = "uptime-changed";
/// Erst die Oberfläche hochkommen lassen.
const DELAY: Duration = Duration::from_secs(20);
const TICK: Duration = Duration::from_secs(30);

fn store(app: &AppHandle) -> Result<UptimeStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| UptimeStore::new(&dir.join("uptime.json")))
        .map_err(|e| e.to_string())
}

fn key_name(project: &Path) -> String {
    format!("uptime:faults:{}", project.display())
}

/// Was zu beobachten ist. Eine über DEVwerft veröffentlichte Seite geht vor,
/// sonst gilt die eingetragene Adresse.
fn subject(app: &AppHandle, project: &Path, watch: &Watch) -> Result<Option<Subject>, String> {
    let published = super::publish::online(app, project)?;
    let server = published.is_none();
    let own = watch.address.clone().map(|url| (url, None));
    Ok(published.or(own).map(|(url, title)| Subject {
        server,
        project: project.to_path_buf(),
        url,
        title,
        key: None,
    }))
}

/// Projekte, die „Mein Produkt“ begleitet. Nur dort lässt sich etwas tun.
fn projects(app: &AppHandle) -> Result<Vec<PathBuf>, String> {
    Ok(super::projects::registry(app)?
        .load()
        .map_err(|e| e.to_string())?
        .projects
        .into_iter()
        .map(|p| p.path)
        .filter(|path| super::journey::exists(app, path))
        .collect())
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(DELAY);
        loop {
            if let Err(err) = run_due(&app) {
                fault("Wächter für Produkte", err);
            }
            std::thread::sleep(TICK);
        }
    });
}

fn run_due(app: &AppHandle) -> Result<(), String> {
    let store = store(app)?;
    for project in projects(app)? {
        let watch = store.get(&project)?;
        if let Some(subject) = subject(app, &project, &watch)?
            && watch.is_due(&subject.url, now())
        {
            check(app, &store, &watch, subject, false)?;
        }
    }
    Ok(())
}

/// Sieht nach und merkt sich das Ergebnis. Das Netz wird ohne Sperre gefragt.
fn check(
    app: &AppHandle,
    store: &UptimeStore,
    watch: &Watch,
    mut subject: Subject,
    all: bool,
) -> Result<(), String> {
    let project = subject.project.clone();
    if app
        .state::<super::publish::Publishing>()
        .busy_with(&project)
    {
        // Während der Übertragung ist die Seite womöglich halb da.
        return Ok(());
    }
    if watch.address.as_deref() == Some(subject.url.as_str()) {
        subject.key = Keyring.get(&key_name(&project)).ok().flatten();
    }
    let found = look(watch, &subject, &Web::default(), now(), all);
    let offline = found.offline();
    store.update(&project, |watch| watch.learn(found, now()))?;
    changed(app, &project);
    if all && offline {
        return Err("Dieser Rechner hat gerade keine Verbindung ins Internet.".into());
    }
    Ok(())
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
    super::inbox::poke(app);
}

/// Es steht etwas anderes online als zuvor: neu beginnen.
pub fn restart(app: &AppHandle, project: &Path) {
    let done = store(app).and_then(|s| s.update(project, |watch| watch.restart(now())));
    if let Err(err) = done {
        fault("Wächter für Produkte", err);
    }
    changed(app, project);
}

/// Störungen aller begleiteten Produkte, für den Posteingang.
pub fn waiting(app: &AppHandle) -> Result<Vec<Item>, String> {
    let store = store(app)?;
    let mut items = Vec::new();
    for project in projects(app)? {
        let watch = store.get(&project)?;
        if let Some(subject) = subject(app, &project, &watch)? {
            let host = host(&subject.url);
            let faults = watch.fresh_faults(&subject.url, now());
            let report = super::journey::mending(app, &project, &faults).and_then(|m| m.report);
            let troubles = watch.troubles(&subject.url, now());
            items.extend(
                troubles
                    .iter()
                    .filter_map(|t| sources::repaired(&project, &host, t, report.as_ref(), now())),
            );
        }
    }
    Ok(items)
}

/// Fehler, die das Produkt gerade meldet.
pub(super) fn faults(app: &AppHandle, project: &Path) -> Result<Vec<Fault>, String> {
    let watch = store(app)?.get(project)?;
    let subject = subject(app, project, &watch)?;
    Ok(subject.map_or_else(Vec::new, |s| watch.fresh_faults(&s.url, now())))
}

/// Lässt die gemeldeten Fehler reparieren, weil der Mensch darum bittet.
pub(super) fn repair(app: &AppHandle, project: &Path) -> Result<(), String> {
    let faults = faults(app, project)?;
    if faults.is_empty() {
        return Err("Dein Produkt meldet gerade keine Fehler mehr.".into());
    }
    super::journey::mend(app, project, faults)
}

/// Störungen und Entwarnungen, auf die eine Automation wartet (ADR-0139).
pub fn turns(app: &AppHandle, project: &Path) -> Result<Vec<Turn>, String> {
    let watch = store(app)?.get(project)?;
    let watched = watch.enabled
        && super::journey::exists(app, project)
        && subject(app, project, &watch)?.is_some();
    if !watched {
        return Err(
            "Für dieses Projekt beobachtet DEVwerft keine Seite. Veröffentliche sie oder trage ihre Adresse unter „Mein Produkt“ ein.".into(),
        );
    }
    Ok(watch.turns)
}

/// Ob die begleiteten Produkte laufen, für die Übersicht am Handy (ADR-0144).
pub(super) fn briefs(app: &AppHandle) -> Result<HashMap<PathBuf, OnlineBrief>, String> {
    let store = store(app)?;
    let mut briefs = HashMap::new();
    for project in projects(app)? {
        let watch = store.get(&project)?;
        if let Some(subject) = subject(app, &project, &watch)?
            && let Some(verdict) = watch.verdict(&subject.url, now())
        {
            let brief = OnlineBrief {
                state: verdict.name().into(),
                checked_at: watch.checked_at.filter(|_| verdict != Verdict::Soon),
            };
            briefs.insert(project, brief);
        }
    }
    Ok(briefs)
}

/// Lässt ein Paket für den eigenen Server seine Fehler herausgeben. Ohne
/// Schlüsselbund geht das Paket trotzdem hinaus, nur eben ohne.
pub fn label(project: &Path, package: &Path, commit: &str) {
    let name = key_name(project);
    let key = || {
        if let Some(key) = Keyring.get(&name).map_err(|e| e.to_string())? {
            return Ok(key);
        }
        let key = new_key()?;
        Keyring.set(&name, &key).map_err(|e| e.to_string())?;
        Ok(key)
    };
    if let Err(err) = label_package(package, commit, key) {
        fault("Paket ohne Zähler für Fehler", err);
    }
}

/// Alles, was die Oberfläche zeigt.
#[derive(Debug, Clone, Serialize)]
pub struct UptimeView {
    /// Was beobachtet wird. `None`, solange DEVwerft keine Adresse kennt.
    url: Option<String>,
    /// Vom Menschen eingetragen, nicht über DEVwerft veröffentlicht.
    own_address: bool,
    enabled: bool,
    domain: bool,
    /// Die Adresse hat eine eigene Domain, nach der sich fragen lässt.
    can_ask_domain: bool,
    checked_at: Option<i64>,
    /// Zuletzt klappte es nicht, der nächste Blick entscheidet.
    unsure: bool,
    certificate: Option<Certificate>,
    registration: Option<Registration>,
    tells_faults: bool,
    troubles: Vec<Trouble>,
    /// Wie es um die Reparatur steht (ADR-0150).
    repair: Option<RepairView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepairView {
    /// Fehler ohne Nachfrage reparieren.
    pub alone: bool,
    /// `None`, wenn sich noch niemand um die gemeldeten Fehler kümmert.
    pub report: Option<MendReport>,
}

pub(super) fn view(app: &AppHandle, project: &Path) -> Result<UptimeView, String> {
    let watch = store(app)?.get(project)?;
    let url = subject(app, project, &watch)?.map(|s| s.url);
    let shown = url.as_deref().unwrap_or_default();
    let faults = watch.fresh_faults(shown, now());
    Ok(UptimeView {
        own_address: url.is_some() && url == watch.address,
        enabled: watch.enabled,
        domain: watch.domain,
        can_ask_domain: Watch::can_ask_domain(shown),
        troubles: watch.troubles(shown, now()),
        repair: super::journey::mending(app, project, &faults),
        checked_at: watch.checked_at,
        unsure: watch.unsure(),
        certificate: watch.certificate,
        registration: watch.registration,
        tells_faults: watch.tells_faults,
        url,
    })
}

#[tauri::command]
pub async fn uptime_get(app: AppHandle, project: PathBuf) -> Result<UptimeView, String> {
    blocking(move || view(&app, &project)).await
}

/// Sieht sofort nach allem.
#[tauri::command]
pub async fn uptime_check(app: AppHandle, project: PathBuf) -> Result<UptimeView, String> {
    blocking(move || {
        let store = store(&app)?;
        let watch = store.get(&project)?;
        if let Some(subject) = subject(&app, &project, &watch)? {
            check(&app, &store, &watch, subject, true)?;
        }
        view(&app, &project)
    })
    .await
}

/// Lässt Fehler im Programm reparieren (ADR-0150).
#[tauri::command]
pub async fn uptime_repair(app: AppHandle, project: PathBuf) -> Result<UptimeView, String> {
    blocking(move || {
        repair(&app, &project)?;
        view(&app, &project)
    })
    .await
}

/// Ob DEVwerft gemeldete Fehler ohne Nachfrage repariert.
#[tauri::command]
pub async fn uptime_repair_alone(
    app: AppHandle,
    project: PathBuf,
    alone: bool,
) -> Result<UptimeView, String> {
    blocking(move || {
        super::journey::mend_alone(&app, &project, alone)?;
        view(&app, &project)
    })
    .await
}

/// Speichert die Wahl des Menschen. Eine leere Adresse entfernt sie.
#[tauri::command]
pub async fn uptime_save(
    app: AppHandle,
    project: PathBuf,
    enabled: bool,
    domain: bool,
    address: Option<String>,
) -> Result<UptimeView, String> {
    blocking(move || {
        let address = match address.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(address) => {
                Some(validate_http_url(address, true, false).map_err(|e| e.to_string())?)
            }
        };
        store(&app)?.update(&project, |watch| {
            watch.enabled = enabled;
            watch.domain = domain;
            watch.address = address;
        })?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}
