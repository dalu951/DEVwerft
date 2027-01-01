//! Autopilot der Repo-Pflege (ADR-0028): Zeitplan im Hintergrund, Tray-Menü,
//! Benachrichtigungen und Vorschlags-PRs für Abhängigkeits-Updates.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use chrono::{Local, TimeZone};
use devwerft_core::care::autopilot::{
    AutopilotState, AutopilotStore, Built, Event, Finding, Latest, MOST_RUNS, Merged, Order,
    Outcome, OwnProposal, OwnVersion, PROPOSAL_PREFIX, Proposal, REVERT_PREFIX, RunReport,
    Settings, Shelved, Shop, Why, Yard, branch_findings, dependency_findings, discard_branch,
    guide_findings, is_due, leak_findings, local_time, mend, next_run, notice_for, open_proposal,
    prepare_revert, prepare_update_proposal, prepare_version, rebuild_proposal, tend,
    triage_findings, unchecked_findings, vulnerability_findings, without_shelved,
};
use devwerft_core::care::{
    Cooldown, DepsError, GitPush, Inspector, LeakStore, Outdated, Scope, SystemDirRunner,
    SystemGit, check_guides, check_outdated, detect_projects, find_vulnerabilities,
    latest_release_tag, scan_packages, triage,
};
use devwerft_core::diagnostics::fault;
use devwerft_core::forge::{NewPullRequest, PoliteClient, PrState, UreqClient, client_for};
use devwerft_core::git::Repo;
use devwerft_core::harness::HarnessKind;
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

use super::blocking;
use super::care::{https_auth, now, remote_account, today};
use super::forge::accounts_file;
use super::git_sync::auth_for;
use super::packages::inspector;
use super::projects::registry;

/// Ereignis an die Oberfläche, wenn sich Einstellungen oder Verlauf ändern.
pub const CHANGED: &str = "autopilot-changed";
/// Wie oft der Zeitplan geprüft wird.
const TICK: Duration = Duration::from_secs(60);
/// So viele Minuten liegen zwischen zwei Blicken auf eigene Vorschläge (ADR-0124).
const LOOK: u32 = 10;
/// So lange darf das Holen vor einer Rücknahme höchstens dauern.
const FETCH: Duration = Duration::from_secs(3 * 60);
/// Ab so vielen Tagen ohne Commit gilt ein Branch als alt (wie in der Repo-Pflege).
const STALE_BRANCH_DAYS: u32 = 90;
const STALE_ISSUE_DAYS: u32 = 60;

/// Projekte, die gerade laufen, damit kein Projekt doppelt geprüft wird.
#[derive(Default)]
pub struct Autopilot {
    running: Mutex<HashSet<String>>,
    /// Hinweis „läuft im Hintergrund weiter“ nur einmal je Start zeigen.
    hidden_notice_shown: Mutex<bool>,
}

impl Autopilot {
    fn begin(&self, path: &str) -> bool {
        self.running
            .lock()
            .map(|mut set| set.insert(path.to_string()))
            .unwrap_or(false)
    }

    fn end(&self, path: &str) {
        if let Ok(mut set) = self.running.lock() {
            set.remove(path);
        }
    }

    fn is_running(&self, path: &str) -> bool {
        self.running.lock().is_ok_and(|set| set.contains(path))
    }
}

fn store(app: &AppHandle) -> Result<AutopilotStore, String> {
    app.path()
        .app_config_dir()
        .map(|dir| AutopilotStore::new(&dir.join("autopilot.json")))
        .map_err(|err| err.to_string())
}

/// Einstellungen und Läufe aller Projekte.
pub fn load(app: &AppHandle) -> Result<AutopilotState, String> {
    store(app)?.load().map_err(|e| e.to_string())
}

/// Wer in diesem Projekt von selbst aufräumt.
pub fn tidies(app: &AppHandle, path: &Path) -> Option<HarnessKind> {
    let state = load(app).ok()?;
    let entry = state.projects.get(path.to_str()?)?;
    entry.settings.tidies()
}

/// Hat der Mensch die selbstständige Pflege insgesamt angehalten?
pub fn paused(app: &AppHandle) -> bool {
    load(app).is_ok_and(|state| state.paused)
}

/// Angehalten, und läuft die App bei geschlossenem Fenster weiter?
pub fn standing(app: &AppHandle) -> (bool, bool) {
    load(app).map_or((false, true), |state| (state.paused, state.background))
}

/// Bisherige Prüfungen eines Projekts, die jüngste zuerst.
pub fn history(app: &AppHandle, project: &Path) -> Result<Vec<RunReport>, String> {
    let mut state = load(app)?;
    let entry = state.projects.remove(&*project.to_string_lossy());
    Ok(entry.map(|p| p.history).unwrap_or_default())
}

/// Anzeigename aus der Projektliste, sonst der Ordnername.
fn project_name(app: &AppHandle, path: &str) -> String {
    registry(app)
        .ok()
        .and_then(|reg| reg.view().ok())
        .and_then(|list| {
            list.projects
                .into_iter()
                .find(|p| p.path == Path::new(path))
                .map(|p| p.name)
        })
        .unwrap_or_else(|| {
            Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string())
        })
}

pub fn unix(time: chrono::NaiveDateTime) -> Option<i64> {
    Local
        .from_local_datetime(&time)
        .earliest()
        .map(|t| t.timestamp())
}

#[derive(Debug, Serialize)]
pub struct ProjectStatus {
    pub settings: Settings,
    pub history: Vec<RunReport>,
    /// Eigener Vorschlag, der noch offen ist, mit dem Grund fürs Warten.
    pub pending: Option<OwnProposal>,
    /// Selbst Zusammengeführtes, Neuestes zuerst.
    pub merged: Vec<Merged>,
    /// Zurückgelegte Pakete, Neuestes zuerst.
    pub shelved: Vec<Shelved>,
    /// Vorbereitete Version, die auf den Menschen wartet (ADR-0160).
    pub version: Option<OwnVersion>,
    /// So viele CI-Läufe darf die Suche je Vorschlag auslösen.
    pub most_runs: u8,
    /// Nächster Lauf, Sekunden seit 1970-01-01 UTC.
    pub next_run: Option<i64>,
    pub running: bool,
    pub paused: bool,
}

#[derive(Debug, Serialize)]
pub struct GlobalStatus {
    pub paused: bool,
    pub background: bool,
    pub autostart: bool,
    pub enabled_projects: usize,
}

fn project_status(app: &AppHandle, path: &str) -> Result<ProjectStatus, String> {
    let state = load(app)?;
    let entry = state.projects.get(path).cloned().unwrap_or_default();
    let next = next_run(&entry.settings, Local::now().naive_local()).and_then(unix);
    Ok(ProjectStatus {
        settings: entry.settings,
        history: entry.history,
        pending: entry.pending,
        merged: entry.merged,
        shelved: entry.shelved,
        version: entry.versions.own,
        most_runs: MOST_RUNS,
        next_run: next,
        running: app.state::<Autopilot>().is_running(path),
        paused: state.paused,
    })
}

fn global_status(app: &AppHandle) -> Result<GlobalStatus, String> {
    let state = load(app)?;
    Ok(GlobalStatus {
        paused: state.paused,
        background: state.background,
        autostart: super::system::autostart(app),
        enabled_projects: state
            .projects
            .values()
            .filter(|p| p.settings.enabled)
            .count(),
    })
}

#[tauri::command]
pub async fn autopilot_status(app: AppHandle, path: String) -> Result<ProjectStatus, String> {
    project_status(&app, &path)
}

#[tauri::command]
pub async fn autopilot_save(
    app: AppHandle,
    path: String,
    settings: Settings,
) -> Result<ProjectStatus, String> {
    store(&app)?
        .set_settings(&path, settings, now())
        .map_err(|e| e.to_string())?;
    let _ = app.emit(CHANGED, &path);
    project_status(&app, &path)
}

/// Gibt ein zurückgelegtes Paket für das nächste Sammel-Update frei.
#[tauri::command]
pub async fn autopilot_unshelve(
    app: AppHandle,
    path: String,
    ecosystem: String,
    name: String,
) -> Result<ProjectStatus, String> {
    store(&app)?
        .unshelve(&path, &ecosystem, &name)
        .map_err(|e| e.to_string())?;
    project_status(&app, &path)
}

#[tauri::command]
pub async fn autopilot_global(app: AppHandle) -> Result<GlobalStatus, String> {
    global_status(&app)
}

#[tauri::command]
pub async fn autopilot_set_global(
    app: AppHandle,
    paused: bool,
    background: bool,
    autostart: bool,
) -> Result<GlobalStatus, String> {
    store(&app)?
        .update(|state| {
            state.paused = paused;
            state.background = background;
        })
        .map_err(|e| e.to_string())?;
    if autostart != super::system::autostart(&app) {
        super::system::set_autostart(&app, autostart)?;
    }
    sync_tray(&app);
    let _ = app.emit(CHANGED, "");
    global_status(&app)
}

/// „Jetzt prüfen“ aus der Oberfläche.
#[tauri::command]
pub async fn autopilot_run_now(app: AppHandle, path: String) -> Result<RunReport, String> {
    run_guarded(app, path, false)
        .await?
        .ok_or_else(|| "Für dieses Projekt läuft gerade schon eine Prüfung.".to_string())
}

/// Führt einen Lauf aus, wenn für das Projekt nicht schon einer läuft.
async fn run_guarded(
    app: AppHandle,
    path: String,
    scheduled: bool,
) -> Result<Option<RunReport>, String> {
    if !app.state::<Autopilot>().begin(&path) {
        return Ok(None);
    }
    let _ = app.emit(CHANGED, &path);
    // Vorher, damit ein neuer Vorschlag keinen eben zusammengeführten verdrängt.
    look_after(&app, &path).await;
    let result = run_and_record(&app, &path, scheduled).await;
    look_after(&app, &path).await;
    app.state::<Autopilot>().end(&path);
    let _ = app.emit(CHANGED, &path);
    result.map(Some)
}

async fn run_and_record(app: &AppHandle, path: &str, scheduled: bool) -> Result<RunReport, String> {
    let state = load(app)?;
    let (settings, shelved) = state
        .projects
        .get(path)
        .map(|p| (p.settings.clone(), without_shelved(&p.shelved)))
        .unwrap_or_default();
    let file = accounts_file(app)?;
    let leaks = super::leaks::store(app)?;
    let cooldown = super::packages::cooldown(app);
    let repo = path.to_string();
    let (report, own) = blocking(move || {
        let checked = run_checks(
            &file, &leaks, cooldown, &repo, &settings, &shelved, scheduled,
        );
        Ok::<_, String>(checked)
    })
    .await?;
    if let Some(own) = own {
        store(app)?.proposed(path, own).map_err(|e| e.to_string())?;
    }
    let previous = store(app)?
        .record(path, report.clone())
        .map_err(|e| e.to_string())?;
    if state.projects.get(path).is_some_and(|p| p.settings.notify)
        && let Some(notice) = notice_for(&project_name(app, path), previous.as_ref(), &report)
    {
        super::system::notify(app, &notice.title, &notice.body);
    }
    Ok(report)
}

/// Alle eingeschalteten Prüfungen eines Projekts. Fehler einzelner Bereiche
/// werden zu Befunden, damit der Rest trotzdem läuft.
fn run_checks(
    accounts: &Path,
    leaks: &LeakStore,
    cooldown: Cooldown,
    path: &str,
    settings: &Settings,
    shelved: &Scope,
    scheduled: bool,
) -> (RunReport, Option<OwnProposal>) {
    let mut own = None;
    let mut report = RunReport {
        started: now(),
        scheduled,
        ..RunReport::default()
    };
    let repo = match Repo::open(&PathBuf::from(path)) {
        Ok(repo) => repo,
        Err(err) => {
            report.findings.push(Finding::error(
                "git",
                format!("Repository nicht lesbar: {err}"),
            ));
            report.finished = now();
            return (report, own);
        }
    };
    let root = repo
        .info()
        .map(|i| i.root)
        .unwrap_or_else(|_| PathBuf::from(path));
    let base = repo.default_branch();
    let (_stand_dir, stand_path) = match scratch("stand") {
        Ok(pair) => pair,
        Err(err) => {
            report.findings.push(Finding::error("git", err));
            report.finished = now();
            return (report, own);
        }
    };
    let latest = Latest::fetch(
        &repo,
        &root,
        base.as_deref(),
        auth_for(accounts, &repo, "origin").as_ref(),
        &stand_path,
    );
    report.findings.extend(latest.finding.clone());
    // Ordner mit dem neuesten Stand, der Arbeitsordner oder eine Kopie.
    let current = latest.root();
    let projects = detect_projects(current);

    if settings.branches
        && let Some(base) = &base
    {
        match repo.cleanup_candidates(base, STALE_BRANCH_DAYS, now()) {
            Ok(list) => report.findings.extend(branch_findings(&list)),
            Err(err) => report
                .findings
                .push(Finding::error("branches", err.to_string())),
        }
    }

    let http = UreqClient::default();
    let inspector = inspector(cooldown, &http, &root);
    let mut compatible = false;
    if settings.dependencies {
        for project in &projects {
            match check_outdated(current, project, &SystemDirRunner, &inspector) {
                Ok(list) => {
                    compatible |= list.iter().any(Outdated::ready);
                    report.findings.extend(dependency_findings(&list));
                }
                Err(err) => report
                    .findings
                    .push(Finding::project_error(project, &err.to_string())),
            }
        }
    }

    if settings.security {
        let scan = scan_packages(current);
        report.findings.extend(unchecked_findings(&scan.unchecked));
        match find_vulnerabilities(&scan.packages, &UreqClient::default()) {
            Ok(list) => report.findings.extend(vulnerability_findings(&list)),
            Err(err) => report.findings.push(Finding::error(
                "security",
                format!("Schwachstellen-Datenbank nicht erreichbar: {err}"),
            )),
        }
        // Im Projekt selbst, nicht in der Kopie: Was der Dienst Neues hat, ist schon geholt.
        match leaks.scan(&root) {
            Ok(leaks) => report.findings.extend(leak_findings(leaks.open())),
            Err(err) => report
                .findings
                .push(Finding::error("security", err.to_string())),
        }
    }

    if settings.guide {
        match Repo::open(current).and_then(|repo| check_guides(&repo)) {
            Ok(list) => report.findings.extend(guide_findings(&list)),
            Err(err) => report
                .findings
                .push(Finding::error("guide", err.to_string())),
        }
    }

    // Dienst-Teil nur, wenn ein Konto zum Remote passt; sonst still überspringen.
    let needs_forge = settings.triage || (settings.propose_updates && compatible);
    if needs_forge && let Ok((account, token, forge_repo)) = remote_account(accounts, path) {
        let http = PoliteClient::default();
        match client_for(&account, &token, &http) {
            Ok(forge) => {
                if settings.triage {
                    match forge.list_open_issues(&forge_repo) {
                        Ok(issues) => report.findings.extend(triage_findings(&triage(
                            issues,
                            STALE_ISSUE_DAYS,
                            now(),
                        ))),
                        Err(devwerft_core::forge::ForgeError::Unsupported(_)) => {}
                        Err(err) => report
                            .findings
                            .push(Finding::error("triage", err.to_string())),
                    }
                }
                if settings.propose_updates
                    && compatible
                    && let Some(base) = &base
                {
                    match propose(
                        &repo,
                        &root,
                        base,
                        forge.as_ref(),
                        &forge_repo,
                        (&account, &token),
                        &inspector,
                        shelved,
                        settings,
                    ) {
                        Ok(found) => (report.proposal, own) = found,
                        Err(err) => report.findings.push(Finding::error(
                            "dependencies",
                            format!("Vorschlag nicht möglich: {err}"),
                        )),
                    }
                }
            }
            Err(err) => report
                .findings
                .push(Finding::error("triage", err.to_string())),
        }
    }

    report.finished = now();
    (report.without_repeats(), own)
}

/// Ein noch freier Ordner für eine Arbeitskopie in einem eigenen Temp-Verzeichnis.
fn scratch(purpose: &str) -> Result<(tempfile::TempDir, PathBuf), String> {
    let dir = tempfile::Builder::new()
        .prefix(&format!("devwerft-autopilot-{purpose}-"))
        .tempdir()
        .map_err(|e| format!("Temporärer Ordner konnte nicht angelegt werden: {e}"))?;
    let name = dir
        .path()
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("work"));
    let path = dir.path().join(name);
    Ok((dir, path))
}

/// Abhängigkeits-Update als Pull Request vorschlagen, wenn nicht schon einer offen ist.
#[allow(clippy::too_many_arguments)]
fn propose(
    repo: &Repo,
    root: &Path,
    base: &str,
    forge: &dyn devwerft_core::forge::Forge,
    forge_repo: &str,
    (account, token): (&devwerft_core::forge::Account, &str),
    inspector: &Inspector<'_>,
    shelved: &Scope,
    settings: &Settings,
) -> Result<(Option<Proposal>, Option<OwnProposal>), String> {
    let open = forge
        .list_pull_requests(forge_repo, PrState::Open)
        .map_err(|e| e.to_string())?;
    if let Some(pr) = open_proposal(&open) {
        let existing = Proposal {
            title: pr.title.clone(),
            branch: pr.head.clone(),
            url: pr.html_url.clone(),
            existing: true,
        };
        return Ok((Some(existing), None));
    }
    let url = repo
        .remote_url("origin")
        .ok_or_else(|| "Kein Remote „origin“.".to_string())?;
    let stamp = Local::now().format("%H%M");
    let branch = format!("{PROPOSAL_PREFIX}{}-{stamp}", today());
    let (_scratch_dir, scratch) = scratch("vorschlag")?;
    let prepared = match prepare_update_proposal(
        root,
        base,
        &branch,
        &scratch,
        &SystemDirRunner,
        inspector,
        shelved,
    ) {
        Ok(prepared) => prepared,
        Err(DepsError::NothingToUpdate | DepsError::Waiting(_)) => return Ok((None, None)),
        Err(err) => return Err(err.to_string()),
    };
    let outcome = prepared.update;
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    let pushed = SystemGit.push(
        root,
        "origin",
        &[refspec],
        https_auth(account, token, &url).as_ref(),
    );
    // Der lokale Branch wird nicht mehr gebraucht, der Vorschlag lebt beim Dienst.
    let _ = discard_branch(root, &branch);
    pushed?;
    let title = format!("chore(deps): Abhängigkeiten aktualisieren ({})", today());
    let files = outcome
        .files
        .iter()
        .map(|f| format!("- `{f}`"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut skipped = String::new();
    if !outcome.skipped.is_empty() {
        skipped.push_str("Nicht aktualisiert:\n");
        for part in &outcome.skipped {
            skipped.push_str(&format!("- `/{}`: {}\n", part.project.dir, part.reason));
        }
        skipped.push('\n');
    }
    let next = if settings.merges() {
        "DEVwerft führt diesen Vorschlag selbst zusammen, sobald die CI grün ist und nichts dagegen spricht. \
         Eigene Commits auf diesem Zweig halten das auf."
    } else {
        "Bitte die CI abwarten und dann zusammenführen oder schließen."
    };
    let mended = if settings.mends() {
        "\n\nWird die CI rot, sucht DEVwerft das Paket, an dem es liegt, legt es zurück und lässt den Rest hier \
         stehen. Veraltet der Vorschlag, baut DEVwerft ihn neu. Eigene Commits auf diesem Zweig beenden beides."
    } else {
        ""
    };
    let body = format!(
        "Vom DEVwerft-Autopiloten vorgeschlagen.\n\n\
         Nur Updates innerhalb der erlaubten Versionsbereiche, neue Hauptversionen bleiben unverändert. \
         Versionen innerhalb der Wartefrist fehlen, außer sie schließen eine bekannte Lücke.\n\n\
         Geänderte Dateien:\n{files}\n\n{skipped}{next}{mended}"
    );
    let pr = forge
        .create_pull_request(
            forge_repo,
            &NewPullRequest {
                title: title.clone(),
                head: branch.clone(),
                base: base.to_string(),
                body,
            },
        )
        .map_err(|e| e.to_string())?;
    let own = OwnProposal {
        number: pr.number,
        title: title.clone(),
        url: pr.html_url.clone(),
        branch: branch.clone(),
        base: base.to_string(),
        sha: outcome.commit,
        size: prepared.size,
        opened: now(),
        hold: None,
        asked: None,
        made: prepared.made,
        search: None,
        runs: 0,
        rerun: None,
        stuck: false,
        refreshed: None,
        refreshes: 0,
        rest_until: 0,
        next: None,
    };
    let proposal = Proposal {
        title,
        branch,
        url: pr.html_url,
        existing: false,
    };
    Ok((Some(proposal), Some(own)))
}

/// Sieht nach eigenen Vorschlägen und nach dem Hauptzweig (ADR-0124) und ob
/// sich eine neue Version (ADR-0160) oder Aufräumen (ADR-0161) lohnt.
async fn look_after(app: &AppHandle, path: &str) {
    let (due, prepares) = load(app)
        .ok()
        .and_then(|state| {
            let entry = state.projects.get(path)?;
            Some((entry.needs_look(), entry.settings.prepares()))
        })
        .unwrap_or_default();
    if due {
        look_after_updates(app, path).await;
    }
    if prepares {
        look_after_version(app, path).await;
    }
    super::health::look(app, Path::new(path));
}

async fn look_after_updates(app: &AppHandle, path: &str) {
    let (Ok(store), Ok(accounts)) = (store(app), accounts_file(app)) else {
        return;
    };
    let project = path.to_string();
    let cooldown = super::packages::cooldown(app);
    match blocking(move || tend_project(&store, &accounts, &project, cooldown)).await {
        Ok(Some(event)) => tell(app, path, &event),
        Ok(None) => {}
        Err(err) => fault("Eigene Updates nicht nachgesehen", err),
    }
    let _ = app.emit(CHANGED, path);
}

async fn look_after_version(app: &AppHandle, path: &str) {
    let (Ok(store), Ok(accounts)) = (store(app), accounts_file(app)) else {
        return;
    };
    let project = path.to_string();
    match blocking(move || version_for(&store, &accounts, &project)).await {
        Ok(Some(own)) => tell_version(app, path, &own),
        Ok(None) => {}
        Err(err) => fault("Neue Version nicht vorbereitet", err),
    }
    let _ = app.emit(CHANGED, path);
}

fn version_for(
    store: &AutopilotStore,
    accounts: &Path,
    path: &str,
) -> Result<Option<OwnVersion>, String> {
    let repo = Repo::open(Path::new(path)).map_err(|e| e.to_string())?;
    let (Some(base), Some(url)) = (repo.default_branch(), repo.remote_url("origin")) else {
        return Ok(None);
    };
    // Ohne Versionen oder ohne Konto gibt es hier nichts zu tun.
    if latest_release_tag(&repo)
        .map_err(|e| e.to_string())?
        .is_none()
    {
        return Ok(None);
    }
    let Ok((account, token, forge_repo)) = remote_account(accounts, path) else {
        return Ok(None);
    };
    let http = PoliteClient::default();
    let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
    let root = repo.info().map_err(|e| e.to_string())?.root;
    let (_version_dir, version_scratch) = scratch("version")?;
    let shop = Shop {
        root: &root,
        base: &base,
        fetch: auth_for(accounts, &repo, "origin"),
        push: https_auth(&account, &token, &url),
        http: &UreqClient::default(),
        scratch: version_scratch,
        date: today(),
    };
    prepare_version(
        store,
        path,
        &(forge.as_ref(), forge_repo.as_str()),
        &shop,
        now(),
    )
}

fn tend_project(
    store: &AutopilotStore,
    accounts: &Path,
    path: &str,
    cooldown: Cooldown,
) -> Result<Option<Event>, String> {
    let (account, token, forge_repo) = remote_account(accounts, path)?;
    let http = PoliteClient::default();
    let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
    let service = (forge.as_ref(), forge_repo.as_str());
    let event = tend(store, path, &service, now(), |merged| {
        take_back(
            path,
            accounts,
            forge.as_ref(),
            &forge_repo,
            (&account, &token),
            merged,
        )
    })?;
    let yard = HomeYard {
        path,
        accounts,
        account: &account,
        token: &token,
        cooldown,
    };
    // Ein Fehler hier darf die Mitteilung über den Hauptzweig nicht verschlucken.
    if let Err(err) = mend(store, path, &service, &yard, now()) {
        fault("Eigenen Vorschlag nicht umgebaut", err);
    }
    Ok(event)
}

/// Baut Vorschläge in einer Arbeitskopie auf diesem Rechner (ADR-0156).
struct HomeYard<'a> {
    path: &'a str,
    accounts: &'a Path,
    account: &'a devwerft_core::forge::Account,
    token: &'a str,
    cooldown: Cooldown,
}

impl HomeYard<'_> {
    fn repo(&self) -> Result<(Repo, PathBuf), String> {
        let repo = Repo::open(Path::new(self.path)).map_err(|e| e.to_string())?;
        let root = repo.info().map_err(|e| e.to_string())?.root;
        Ok((repo, root))
    }
}

impl Yard for HomeYard<'_> {
    fn build(&self, order: &Order) -> Result<Option<Built>, String> {
        let (repo, root) = self.repo()?;
        let auth = auth_for(self.accounts, &repo, "origin");
        repo.fetch_unattended("origin", auth.as_ref(), FETCH)
            .map_err(|e| e.to_string())?;
        let as_of = chrono::DateTime::from_timestamp(order.as_of, 0).unwrap_or_default();
        let http = UreqClient::default();
        let (_build_dir, build_scratch) = scratch("neubau")?;
        rebuild_proposal(
            &root,
            order,
            &build_scratch,
            &SystemDirRunner,
            &inspector(self.cooldown, &http, &root).as_of(as_of),
        )
        .map_err(|e| e.to_string())
    }

    fn replace(&self, branch: &str, expected: &str, sha: &str) -> Result<(), String> {
        let (repo, _) = self.repo()?;
        let url = repo
            .remote_url("origin")
            .ok_or_else(|| "Kein Remote „origin“.".to_string())?;
        let auth = https_auth(self.account, self.token, &url);
        repo.replace_remote_branch("origin", branch, expected, sha, auth.as_ref())
            .map_err(|e| e.to_string())
    }
}

/// Legt die Rücknahme eines eigenen Updates als Pull Request an.
fn take_back(
    path: &str,
    accounts: &Path,
    forge: &dyn devwerft_core::forge::Forge,
    forge_repo: &str,
    (account, token): (&devwerft_core::forge::Account, &str),
    merged: &Merged,
) -> Result<String, String> {
    let commit = merged
        .commit
        .as_deref()
        .ok_or_else(|| "Der Commit auf dem Hauptzweig ist unbekannt.".to_string())?;
    let repo = Repo::open(Path::new(path)).map_err(|e| e.to_string())?;
    let root = repo.info().map_err(|e| e.to_string())?.root;
    let url = repo
        .remote_url("origin")
        .ok_or_else(|| "Kein Remote „origin“.".to_string())?;
    repo.fetch_unattended(
        "origin",
        auth_for(accounts, &repo, "origin").as_ref(),
        FETCH,
    )
    .map_err(|e| e.to_string())?;
    let stamp = Local::now().format("%H%M");
    let branch = format!("{REVERT_PREFIX}{}-{stamp}", today());
    let title = format!("revert: {}", merged.title);
    let (_revert_dir, revert_scratch) = scratch("ruecknahme")?;
    prepare_revert(
        &root,
        &merged.base,
        &branch,
        &revert_scratch,
        commit,
        &title,
    )
    .map_err(|e| e.to_string())?;
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    let auth = https_auth(account, token, &url);
    let pushed = SystemGit.push(&root, "origin", &[refspec], auth.as_ref());
    let _ = discard_branch(&root, &branch);
    pushed?;
    let body = format!(
        "Vom DEVwerft-Autopiloten vorgeschlagen.\n\n\
         Er hat {} selbst zusammengeführt, danach wurde die CI auf `{}` rot. \
         Dieser Vorschlag nimmt genau dieses Update zurück (Commit {commit}).\n\n\
         Ob das Update wirklich der Grund ist, zeigt die CI hier. Bis du es wieder einschaltest, \
         führt der Autopilot in diesem Projekt nichts mehr selbst zusammen.",
        merged.url, merged.base
    );
    let pr = forge
        .create_pull_request(
            forge_repo,
            &NewPullRequest {
                title,
                head: branch,
                base: merged.base.clone(),
                body,
            },
        )
        .map_err(|e| e.to_string())?;
    Ok(pr.html_url)
}

fn may_notify(app: &AppHandle, path: &str) -> bool {
    load(app)
        .ok()
        .and_then(|state| state.projects.get(path).map(|p| p.settings.notify))
        .unwrap_or(false)
}

fn tell_version(app: &AppHandle, path: &str, own: &OwnVersion) {
    if !may_notify(app, path) {
        return;
    }
    let why = match own.why {
        Why::Security => "Darin steckt eine Sicherheitskorrektur.",
        Why::Many { .. } | Why::Waiting { .. } => {
            "Es lohnt sich, die Verbesserungen herauszugeben."
        }
    };
    super::system::notify(
        app,
        &format!("{}: {} ist vorbereitet", project_name(app, path), own.tag),
        &format!("{why} Der Vorschlag wartet auf dich."),
    );
}

fn tell(app: &AppHandle, path: &str, event: &Event) {
    if !may_notify(app, path) {
        return;
    }
    let next = match event.merged.outcome {
        Outcome::TakenBack { .. } => "Die Rücknahme liegt als Vorschlag bereit.",
        _ => "Die Rücknahme ließ sich nicht anlegen, bitte sieh selbst nach.",
    };
    super::system::notify(
        app,
        &format!("{}: bitte ansehen", project_name(app, path)),
        &format!(
            "Nach einem selbst zusammengeführten Update ist die CI auf {} rot. {next}",
            event.merged.base
        ),
    );
}

/// Prüft jede Minute, welche Projekte fällig sind.
pub fn start_scheduler(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Erst nach dem Start der Oberfläche loslegen.
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut round = 0;
        loop {
            run_due(&app, round % LOOK == 0).await;
            round += 1;
            tokio::time::sleep(TICK).await;
        }
    });
}

async fn run_due(app: &AppHandle, look: bool) {
    let Ok(state) = load(app) else { return };
    if state.paused {
        return;
    }
    let now_local = Local::now().naive_local();
    // Aus der Projektliste entfernte Projekte laufen nicht weiter.
    let known: Option<Vec<PathBuf>> = registry(app)
        .ok()
        .and_then(|reg| reg.view().ok())
        .map(|list| list.projects.into_iter().map(|p| p.path).collect());
    for (path, entry) in state.projects {
        let listed = known
            .as_ref()
            .is_none_or(|paths| paths.iter().any(|p| p == Path::new(&path)));
        if listed && is_due(&entry.settings, local_time(entry.last_mark()), now_local) {
            let _ = run_guarded(app.clone(), path, true).await;
        } else if listed
            && look
            && (entry.needs_look()
                || entry.settings.prepares()
                || entry.settings.tidies().is_some())
            && app.state::<Autopilot>().begin(&path)
        {
            look_after(app, &path).await;
            app.state::<Autopilot>().end(&path);
        }
    }
}

/// Alle eingeschalteten Projekte sofort prüfen (Tray-Menü).
fn run_all_now(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(state) = load(&app) else { return };
        for (path, entry) in state.projects {
            if entry.settings.enabled {
                let _ = run_guarded(app.clone(), path, false).await;
            }
        }
    });
}

const TRAY_ID: &str = "devwerft";
const MENU_PAUSE: &str = "autopilot-pause";

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Symbol im Infobereich mit Menü: öffnen, alles prüfen, anhalten, beenden.
pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let paused = load(app).map(|s| s.paused).unwrap_or(false);
    let open = MenuItem::with_id(app, "open", "DEVwerft öffnen", true, None::<&str>)?;
    let run = MenuItem::with_id(
        app,
        "run-all",
        "Jetzt alle Projekte prüfen",
        true,
        None::<&str>,
    )?;
    let pause = CheckMenuItem::with_id(
        app,
        MENU_PAUSE,
        "Autopilot anhalten",
        true,
        paused,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &run,
            &pause,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("DEVwerft")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "run-all" => run_all_now(app),
            MENU_PAUSE => {
                let paused = store(app)
                    .and_then(|s| {
                        s.update(|state| {
                            state.paused = !state.paused;
                            state.paused
                        })
                        .map_err(|e| e.to_string())
                    })
                    .unwrap_or(false);
                set_pause_check(app, paused);
                let _ = app.emit(CHANGED, "");
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    let tray = builder.build(app)?;
    app.manage(TrayMenu { pause, _tray: tray });
    Ok(())
}

/// Hält das Häkchen im Tray-Menü passend zum gespeicherten Zustand.
struct TrayMenu {
    pause: CheckMenuItem<tauri::Wry>,
    _tray: tauri::tray::TrayIcon<tauri::Wry>,
}

fn set_pause_check(app: &AppHandle, paused: bool) {
    if let Some(menu) = app.try_state::<TrayMenu>() {
        let _ = menu.pause.set_checked(paused);
    }
}

fn sync_tray(app: &AppHandle) {
    set_pause_check(app, load(app).map(|s| s.paused).unwrap_or(false));
}

/// Schließen des Fensters: bei aktivem Autopiloten in den Infobereich statt beenden.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle();
    // Mit dem Fenster verschwindet auch der Hinweis, dass das Mikrofon offen ist.
    app.state::<super::speech::Speech>().silence();
    let Ok(state) = load(app) else { return };
    let busy = state.any_enabled()
        || super::automation::cares(app)
        || super::journey::cares(app)
        || super::lead::cares(app)
        || app.state::<super::publish::Publishing>().busy()
        || app.state::<super::share::Shares>().busy();
    if !(state.background && busy) || app.try_state::<TrayMenu>().is_none() {
        return;
    }
    api.prevent_close();
    let _ = window.hide();
    let autopilot = app.state::<Autopilot>();
    let first = autopilot
        .hidden_notice_shown
        .lock()
        .map(|mut shown| !std::mem::replace(&mut *shown, true))
        .unwrap_or(false);
    if first {
        super::system::notify(
            app,
            "DEVwerft läuft im Hintergrund weiter",
            "Deine Projekte werden weiter gebaut und gepflegt. Beenden über das Symbol im Infobereich.",
        );
    }
}

/// Start mit `--hidden` (Autostart): gleich in den Infobereich.
pub fn started_hidden() -> bool {
    std::env::args().any(|a| a == "--hidden")
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::care::autopilot::Level;

    #[test]
    fn befunde_ohne_repo_werden_gemeldet() {
        let dir = std::env::temp_dir().join("devwerft-autopilot-test-kein-repo");
        let (report, own) = run_checks(
            Path::new("/nicht/da/accounts.json"),
            &LeakStore::new(Path::new("/nicht/da/leaks.json")),
            Cooldown::default(),
            &dir.to_string_lossy(),
            &Settings::default(),
            &Scope::default(),
            true,
        );
        assert!(report.scheduled && own.is_none());
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].level, Level::Warning);
        assert!(report.finished >= report.started);
    }

    #[test]
    fn scratch_legt_eindeutige_temporaere_ordner_an() {
        let (dir_a, path_a) = scratch("stand").unwrap();
        let (dir_b, path_b) = scratch("stand").unwrap();
        let root_a = dir_a.path().to_path_buf();
        assert_ne!(root_a, dir_b.path());
        assert_ne!(path_a, path_b);
        assert!(path_a.starts_with(&root_a));
        assert!(!path_a.exists());
        drop(dir_a);
        assert!(!root_a.exists());
    }
}
