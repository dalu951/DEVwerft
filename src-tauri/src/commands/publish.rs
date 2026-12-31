//! Fertige Produkte veröffentlichen (ADR-0044). Vorbereiten und Übertragen
//! sind zwei Befehle: Online geht nur ein vorbereiteter Stand, den der Mensch
//! gesehen und mit seiner Kennung bestätigt hat.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use devwerft_core::browse;
use devwerft_core::care::Licenses;
use devwerft_core::forge::{SecretStore, UreqClient};
use devwerft_core::journey::PatientRunner;
use devwerft_core::project::{Block, package_slug};
use devwerft_core::publish::{
    Consent, Host, Netlify, Obstacle, Offline, Outcome, Publication, PublishStore, Release,
    Setback, Site, Stage, Target, Visitor, Webspace, WebspaceTarget, changed_since, connect,
    export, go_live, prepare,
};
use devwerft_core::stranger::{Guest, Report, WebVisitor};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::forge::Keyring;
use super::history::now;

const CHANGED: &str = "publish-changed";
/// Pause nach dem ersten Blick auf die Seite im Netz, danach jeweils doppelt so lang.
const LOOK_PAUSE: Duration = Duration::from_secs(5);
const BUILD_LIMIT: Duration = Duration::from_secs(15 * 60);
const NETLIFY_TOKEN: &str = "publish:netlify";
const NETLIFY_ACCOUNT: &str = "publish:netlify-account";
const NETLIFY_TOKEN_PAGE: &str = "https://app.netlify.com/user/applications#personal-access-tokens";

/// Was gerade geschieht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum Progress {
    Preparing,
    Uploading {
        done: usize,
        total: usize,
    },
    /// Läuft die Fassung, die ersetzt wird? (ADR-0136)
    CheckingOld,
    /// Läuft die neue an der echten Adresse?
    CheckingNew,
    /// Die vorige Fassung kommt zurück.
    Returning,
    TakingOffline,
}

impl From<Stage> for Progress {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::CheckingOld => Self::CheckingOld,
            Stage::Uploading { done, total } => Self::Uploading { done, total },
            Stage::CheckingNew => Self::CheckingNew,
            Stage::Returning => Self::Returning,
        }
    }
}

/// Was der Mensch vor seinem Okay sieht.
#[derive(Debug, Clone, Serialize)]
pub struct Review {
    /// Kennung genau dieses vorbereiteten Stands.
    pub id: u64,
    pub commit: String,
    pub files: usize,
    pub bytes: u64,
    pub needs_server: bool,
    /// Geht nur als Paket für den eigenen Server hinaus (ADR-0064).
    pub server: bool,
    pub no_legal: bool,
    /// Öffnet sich nach dem ersten Besuch auch ohne Internet (ADR-0119).
    pub offline: Option<Offline>,
    /// Fremde Dateien auf dem Webspace, die ersetzt würden.
    pub conflicts: Vec<String>,
    /// Was Fremde sehen könnten (ADR-0053).
    pub stranger: Report,
    /// Lizenzen der verwendeten Pakete, nur als Hinweis (ADR-0131).
    pub licenses: Licenses,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum Prepared {
    Ready { review: Box<Review> },
    Blocked { obstacle: Obstacle },
}

struct Waiting {
    site: Arc<Site>,
    review: Review,
}

struct Job {
    cancel: Arc<AtomicBool>,
    progress: Progress,
}

#[derive(Default)]
pub struct Publishing {
    jobs: Mutex<HashMap<PathBuf, Job>>,
    waiting: Mutex<HashMap<PathBuf, Waiting>>,
    next: AtomicU64,
    /// Das Testkonto für den Blick eines zweiten Nutzers.
    guest: Guest,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Publishing {
    pub fn busy(&self) -> bool {
        !lock(&self.jobs).is_empty()
    }

    fn begin(&self, project: &Path, progress: Progress) -> Result<Arc<AtomicBool>, String> {
        let mut jobs = lock(&self.jobs);
        if jobs.contains_key(project) {
            return Err("Das Veröffentlichen läuft schon.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        jobs.insert(
            project.to_path_buf(),
            Job {
                cancel: Arc::clone(&cancel),
                progress,
            },
        );
        Ok(cancel)
    }

    /// Hält einen vorbereiteten Stand bereit und ersetzt den vorigen.
    fn offer(
        &self,
        project: &Path,
        site: Site,
        conflicts: Vec<String>,
        stranger: Report,
    ) -> Review {
        let review = Review {
            id: self.next.fetch_add(1, Ordering::Relaxed) + 1,
            commit: site.commit.clone(),
            files: site.files.len(),
            bytes: site.bytes(),
            needs_server: site.needs_server,
            server: site.server,
            no_legal: site.no_legal,
            offline: site.offline,
            conflicts,
            stranger,
            licenses: site.licenses.clone(),
        };
        lock(&self.waiting).insert(
            project.to_path_buf(),
            Waiting {
                site: Arc::new(site),
                review: review.clone(),
            },
        );
        review
    }

    /// Der Stand, den der Mensch gesehen hat, und kein anderer.
    fn seen(&self, project: &Path, id: u64) -> Result<(Arc<Site>, Review), String> {
        lock(&self.waiting)
            .get(project)
            .filter(|w| w.review.id == id)
            .map(|w| (Arc::clone(&w.site), w.review.clone()))
            .ok_or_else(|| "Dieser Stand ist nicht mehr aktuell. Bereite ihn neu vor.".into())
    }

    /// Gibt den Stand heraus. Sind Daten offen oder ungeklärt, braucht es dafür
    /// ein eigenes Ja.
    fn confirmed(&self, project: &Path, id: u64, accept_open: bool) -> Result<Arc<Site>, String> {
        let (site, review) = self.seen(project, id)?;
        if review.stranger.clear() || accept_open {
            Ok(site)
        } else {
            Err("Fremde könnten an Daten kommen. Bestätige zuerst, dass das so sein soll.".into())
        }
    }

    /// Ergänzt, was beim Nachsehen herauskam. Die Kennung wird neu, denn ein
    /// früheres Ja galt einem anderen Bericht.
    fn looked(&self, project: &Path, id: u64, stranger: Report) -> Result<Review, String> {
        let mut waiting = lock(&self.waiting);
        let entry = waiting
            .get_mut(project)
            .filter(|w| w.review.id == id)
            .ok_or("Dieser Stand ist nicht mehr aktuell. Bereite ihn neu vor.")?;
        entry.review.id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        entry.review.stranger = stranger;
        Ok(entry.review.clone())
    }

    fn discard(&self, project: &Path) {
        lock(&self.waiting).remove(project);
    }
}

/// Meldet das Projekt am Ende wieder frei, auch nach einem Fehler.
struct Shift<'a> {
    app: &'a AppHandle,
    project: &'a Path,
    cancel: Arc<AtomicBool>,
}

impl<'a> Shift<'a> {
    fn begin(app: &'a AppHandle, project: &'a Path, step: Progress) -> Result<Self, String> {
        let cancel = app.state::<Publishing>().begin(project, step)?;
        changed(app, project);
        Ok(Self {
            app,
            project,
            cancel,
        })
    }

    fn progress(&self, step: Progress) {
        if let Some(job) = lock(&self.app.state::<Publishing>().jobs).get_mut(self.project) {
            job.progress = step;
        }
        changed(self.app, self.project);
    }
}

impl Drop for Shift<'_> {
    fn drop(&mut self) {
        lock(&self.app.state::<Publishing>().jobs).remove(self.project);
        changed(self.app, self.project);
    }
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
}

pub(super) fn store(app: &AppHandle) -> Result<PublishStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| PublishStore::new(&dir.join("publications.json")))
        .map_err(|e| e.to_string())
}

/// Adresse und Titel der Seite, die gerade online ist.
pub fn online(app: &AppHandle, project: &Path) -> Result<Option<(String, Option<String>)>, String> {
    let entry = store(app)?.get(project).map_err(text)?;
    Ok(entry
        .filter(|e| e.online)
        .and_then(|e| Some((e.url?, e.title))))
}

/// Alles, was schon einmal veröffentlicht wurde.
pub fn all(app: &AppHandle) -> Result<Vec<Publication>, String> {
    store(app)?.list().map_err(text)
}

/// Die veröffentlichten Fassungen, neueste zuerst, und ob sie noch online ist.
pub fn releases(app: &AppHandle, project: &Path) -> Result<(Vec<Release>, bool), String> {
    let entry = store(app)?.get(project).map_err(text)?;
    Ok(entry.map_or_else(Default::default, |e| (e.releases, e.online)))
}

fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn webspace_key(project: &Path) -> String {
    format!("publish:webspace:{}", project.display())
}

fn load(app: &AppHandle, project: &Path) -> Result<Publication, String> {
    store(app)?
        .get(project)
        .map_err(text)?
        .ok_or_else(|| "Wähle zuerst, wo dein Produkt stehen soll.".into())
}

/// In Entwicklungsbauten lässt sich Netlify durch eine Attrappe ersetzen.
fn netlify<'a>(http: &'a UreqClient, token: &'a str) -> Netlify<'a, UreqClient> {
    let client = Netlify::new(http, token);
    match std::env::var("DEVWERFT_NETLIFY_API") {
        Ok(api) if cfg!(debug_assertions) => client.with_api(&api),
        _ => client,
    }
}

/// Öffnet den Zugang zum gewählten Ziel.
fn with_host<T>(
    publication: &Publication,
    work: impl FnOnce(&dyn Host) -> Result<T, String>,
) -> Result<T, String> {
    let secret = |key: &str| {
        Keyring
            .get(key)
            .map_err(text)?
            .ok_or_else(|| "Der Zugang fehlt. Verbinde dich neu.".to_string())
    };
    match &publication.target {
        Target::Netlify { .. } => {
            let token = secret(NETLIFY_TOKEN)?;
            work(&netlify(&UreqClient::default(), &token))
        }
        Target::Webspace(_) => {
            let password = secret(&webspace_key(&publication.project))?;
            work(&Webspace::new(&password))
        }
    }
}

/// Der Stand, der als fertig gilt: der Hauptstand von „Mein Produkt“, sonst
/// der zuletzt gesicherte. Angefangenes liegt auf eigenen Branches.
pub(super) fn revision(app: &AppHandle, project: &Path) -> String {
    super::journey::base(app, project).unwrap_or_else(|| "HEAD".into())
}

/// Alles, was die Oberfläche zeigt.
#[derive(Debug, Clone, Serialize)]
pub struct PublishView {
    pub target: Option<Target>,
    pub url: Option<String>,
    pub online: bool,
    /// Was online steht, bringt Name und Symbol für den Startbildschirm mit (ADR-0109).
    pub app: bool,
    /// Was online steht, öffnet sich auch ohne Internet (ADR-0119).
    pub offline: Option<Offline>,
    pub releases: Vec<Release>,
    /// Die letzte Veröffentlichung klappte online nicht (ADR-0136).
    pub setback: Option<Setback>,
    /// Es gibt einen neueren gesicherten Stand als den veröffentlichten.
    pub newer: bool,
    pub netlify_account: Option<String>,
    pub suggested_name: String,
    /// Das Produkt hat einen eigenen Server und geht nur als Paket hinaus.
    pub server: bool,
    pub progress: Option<Progress>,
    pub review: Option<Review>,
}

fn view(app: &AppHandle, project: &Path) -> Result<PublishView, String> {
    let entry = store(app)?.get(project).map_err(text)?;
    let state = app.state::<Publishing>();
    let shown = entry.as_ref().and_then(|e| e.releases.first());
    Ok(PublishView {
        newer: shown.is_some_and(|r| changed_since(project, &r.commit, &revision(app, project))),
        target: entry.as_ref().map(|e| e.target.clone()),
        url: entry.as_ref().and_then(|e| e.url.clone()),
        online: entry.as_ref().is_some_and(|e| e.online),
        app: entry.as_ref().is_some_and(|e| e.app),
        offline: entry.as_ref().and_then(|e| e.offline),
        setback: entry.as_ref().and_then(|e| e.setback.clone()),
        releases: entry.map(|e| e.releases).unwrap_or_default(),
        netlify_account: Keyring.get(NETLIFY_ACCOUNT).ok().flatten(),
        suggested_name: package_slug(
            &project
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        server: Block::of(project).is_some(),
        progress: lock(&state.jobs).get(project).map(|j| j.progress),
        review: lock(&state.waiting).get(project).map(|w| w.review.clone()),
    })
}

#[tauri::command]
pub async fn publish_get(app: AppHandle, project: PathBuf) -> Result<PublishView, String> {
    blocking(move || view(&app, &project)).await
}

/// Prüft den Zugang bei Netlify und legt ihn in den Schlüsselbund.
#[tauri::command]
pub async fn publish_netlify_login(token: String) -> Result<String, String> {
    blocking(move || {
        let token = token.trim();
        if token.is_empty() || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("Das sieht nicht wie ein Zugangsschlüssel aus.".to_string());
        }
        let account = netlify(&UreqClient::default(), token)
            .account()
            .map_err(text)?;
        Keyring.set(NETLIFY_TOKEN, token).map_err(text)?;
        Keyring.set(NETLIFY_ACCOUNT, &account).map_err(text)?;
        Ok(account)
    })
    .await
}

#[tauri::command]
pub async fn publish_netlify_logout() -> Result<(), String> {
    blocking(|| {
        Keyring.delete(NETLIFY_TOKEN)?;
        Keyring.delete(NETLIFY_ACCOUNT)
    })
    .await
}

/// Ein Ziel ersetzt nie eine Seite, die noch online ist.
fn choose(app: &AppHandle, project: &Path, target: Target) -> Result<PublishView, String> {
    let store = store(app)?;
    if app.state::<Publishing>().busy_with(project) {
        return Err("Das Veröffentlichen läuft gerade.".into());
    }
    if store.get(project).map_err(text)?.is_some_and(|p| p.online) {
        return Err("Dein Produkt ist schon online. Nimm es zuerst offline.".into());
    }
    app.state::<Publishing>().discard(project);
    store
        .put(&Publication::new(project, target))
        .map_err(text)?;
    changed(app, project);
    view(app, project)
}

#[tauri::command]
pub async fn publish_choose_netlify(
    app: AppHandle,
    project: PathBuf,
    name: String,
) -> Result<PublishView, String> {
    blocking(move || {
        let target = Target::Netlify {
            name: package_slug(&name),
            site_id: None,
        };
        let view = choose(&app, &project, target)?;
        Keyring.delete(&webspace_key(&project)).map_err(text)?;
        Ok::<_, String>(view)
    })
    .await
}

/// Verbindet den eigenen Webspace. Das erneute Verbinden mit demselben Ort
/// behält, was über die hochgeladenen Dateien bekannt ist.
#[tauri::command]
pub async fn publish_connect_webspace(
    app: AppHandle,
    project: PathBuf,
    target: WebspaceTarget,
    password: String,
) -> Result<PublishView, String> {
    blocking(move || {
        // Wer sich bewusst neu verbindet, nimmt den Server, wie er jetzt ist.
        let fresh = WebspaceTarget {
            fingerprint: None,
            ..target
        };
        let known = connect(fresh, &password).map_err(text)?;
        let store = store(&app)?;
        let same = store
            .get(&project)
            .map_err(text)?
            .filter(|p| matches!(&p.target, Target::Webspace(old) if old.same_place(&known)));
        let key = webspace_key(&project);
        if let Some(mut entry) = same {
            if app.state::<Publishing>().busy_with(&project) {
                return Err("Das Veröffentlichen läuft gerade.".to_string());
            }
            // Das Okay galt der bisherigen Adresse.
            app.state::<Publishing>().discard(&project);
            Keyring.set(&key, &password).map_err(text)?;
            entry.url = Some(known.url.clone());
            entry.target = Target::Webspace(known);
            store.put(&entry).map_err(text)?;
            changed(&app, &project);
            return view(&app, &project);
        }
        let view = choose(&app, &project, Target::Webspace(known))?;
        Keyring.set(&key, &password).map_err(text)?;
        Ok(view)
    })
    .await
}

/// Baut und prüft. Dabei wird nichts übertragen.
#[tauri::command]
pub async fn publish_prepare(
    app: AppHandle,
    project: PathBuf,
    commit: Option<String>,
) -> Result<Prepared, String> {
    blocking(move || {
        app.state::<Publishing>().discard(&project);
        let shift = Shift::begin(&app, &project, Progress::Preparing)?;
        let entry = store(&app)?.get(&project).map_err(text)?;
        let wanted = commit.unwrap_or_else(|| revision(&app, &project));
        let runner = PatientRunner::new(Arc::clone(&shift.cancel), BUILD_LIMIT);
        let result = prepare(&project, &wanted, &runner).map_err(text)?;
        if shift.cancel.load(Ordering::Relaxed) {
            return Err("Angehalten.".to_string());
        }
        let site = match result {
            Ok(site) => site,
            Err(obstacle) => return Ok(Prepared::Blocked { obstacle }),
        };
        let conflicts = match &entry {
            Some(entry) if !site.server => {
                with_host(entry, |host| host.conflicts(&site, entry).map_err(text))?
            }
            _ => Vec::new(),
        };
        let stranger = site
            .trial(&shift.cancel)
            .unwrap_or_else(|| look(&app, &project, &site, false));
        if shift.cancel.load(Ordering::Relaxed) {
            return Err("Angehalten.".to_string());
        }
        let review = app
            .state::<Publishing>()
            .offer(&project, site, conflicts, stranger);
        Ok(Prepared::Ready {
            review: Box::new(review),
        })
    })
    .await
}

/// Sieht nach, was Fremde zu sehen bekommen (ADR-0053).
fn look(app: &AppHandle, project: &Path, site: &Site, remote: bool) -> Report {
    let product = app.state::<super::terminal::Terminals>().product(project);
    site.survey.visit(
        &WebVisitor::default(),
        &app.state::<Publishing>().guest,
        product.as_deref(),
        remote,
    )
}

/// Fragt auch die Datenbank im Netz, nur auf ausdrücklichen Wunsch und nur lesend.
#[tauri::command]
pub async fn publish_look(app: AppHandle, project: PathBuf, id: u64) -> Result<Review, String> {
    blocking(move || {
        let (site, before) = app.state::<Publishing>().seen(&project, id)?;
        let report = look(&app, &project, &site, true);
        if report.remote.is_some() {
            return Err("Die Datenbank hat nicht geantwortet.".to_string());
        }
        let report = if site.server {
            report.with_trial(&before.stranger)
        } else {
            report
        };
        app.state::<Publishing>().looked(&project, id, report)
    })
    .await
}

/// Hält das Vorbereiten oder das Nachsehen an. Eine laufende Übertragung wird zu
/// Ende geführt, damit keine halbe Seite online steht. Ohne Nachsehen bleibt die
/// neue Fassung online.
#[tauri::command]
pub fn publish_cancel(project: PathBuf, state: State<'_, Publishing>) {
    if let Some(job) = lock(&state.jobs).get(&project)
        && matches!(job.progress, Progress::Preparing | Progress::CheckingNew)
    {
        job.cancel.store(true, Ordering::Relaxed);
    }
}

/// Verwirft einen vorbereiteten Stand.
#[tauri::command]
pub fn publish_discard(app: AppHandle, project: PathBuf, state: State<'_, Publishing>) {
    state.discard(&project);
    changed(&app, &project);
}

/// Stellt genau den bestätigten Stand online und sieht dort nach. Läuft er nicht,
/// kommt die vorige Fassung zurück, außer mit `stay` (ADR-0136).
#[tauri::command]
pub async fn publish_go(
    app: AppHandle,
    project: PathBuf,
    id: u64,
    replace: bool,
    accept_open: bool,
    stay: bool,
) -> Result<Outcome, String> {
    blocking(move || {
        let site = app
            .state::<Publishing>()
            .confirmed(&project, id, accept_open)?;
        if site.server {
            return Err(
                "Dein Produkt braucht einen eigenen Server. Nimm es als Ordner mit.".into(),
            );
        }
        let shift = Shift::begin(&app, &project, Progress::Uploading { done: 0, total: 0 })?;
        let store = store(&app)?;
        let mut entry = load(&app, &project)?;
        let browser = super::journey::browser_dir(&app)?;
        let language = super::journey::language(&app, &project).unwrap_or_else(|_| "de".into());
        let eyes = Visitor {
            http: &UreqClient::default(),
            browser: Some(&browser),
            language: &language,
            pause: LOOK_PAUSE,
            cancel: &shift.cancel,
        };
        let consent = Consent {
            replace,
            stay,
            at: now(),
        };
        let outcome = with_host(&entry.clone(), |host| {
            go_live(
                host,
                &eyes,
                &site,
                &mut entry,
                consent,
                &mut |stage| shift.progress(stage.into()),
                &mut |entry| store.put(entry),
            )
            .map_err(text)
        });
        // Auch nach einem Abbruch kann sich geändert haben, was online ist.
        super::uptime::restart(&app, &project);
        app.state::<Publishing>().discard(&project);
        outcome
    })
    .await
}

/// Legt die vorbereiteten Dateien in einen Ordner, zum Selbst-Hochladen.
#[tauri::command]
pub async fn publish_export(
    app: AppHandle,
    project: PathBuf,
    id: u64,
    folder: PathBuf,
    accept_open: bool,
) -> Result<PathBuf, String> {
    blocking(move || {
        let site = app
            .state::<Publishing>()
            .confirmed(&project, id, accept_open)?;
        let name = view(&app, &project)?.suggested_name;
        let made = export(&site, &folder, &format!("{name}-online")).map_err(text)?;
        if site.server {
            super::uptime::label(&project, &made, &site.commit);
        }
        let _ = browse::path(&made);
        Ok::<_, String>(made)
    })
    .await
}

#[tauri::command]
pub async fn publish_offline(app: AppHandle, project: PathBuf) -> Result<PublishView, String> {
    blocking(move || {
        {
            let _shift = Shift::begin(&app, &project, Progress::TakingOffline)?;
            let store = store(&app)?;
            let mut entry = load(&app, &project)?;
            with_host(&entry.clone(), |host| {
                host.take_offline(&mut entry).map_err(text)
            })?;
            entry.setback = None;
            store.put(&entry).map_err(text)?;
        }
        super::uptime::restart(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Vergisst das Ziel. Was online ist, bleibt online.
#[tauri::command]
pub async fn publish_forget(app: AppHandle, project: PathBuf) -> Result<PublishView, String> {
    blocking(move || {
        if app.state::<Publishing>().busy_with(&project) {
            return Err("Das Veröffentlichen läuft gerade.".to_string());
        }
        app.state::<Publishing>().discard(&project);
        store(&app)?.remove(&project).map_err(text)?;
        Keyring.delete(&webspace_key(&project)).map_err(text)?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Öffnet die veröffentlichte Seite im Browser.
#[tauri::command]
pub async fn publish_open(app: AppHandle, project: PathBuf) -> Result<(), String> {
    blocking(move || {
        let url = load(&app, &project)?.url.unwrap_or_default();
        let url = devwerft_core::url::validate_http_url(&url, true, false).map_err(text)?;
        browse::link(&url)
    })
    .await
}

/// Die Adresse der veröffentlichten Seite als QR-Code.
#[tauri::command]
pub async fn publish_qr(app: AppHandle, project: PathBuf) -> Result<String, String> {
    blocking(move || {
        let url = load(&app, &project)?.url.unwrap_or_default();
        let url = devwerft_core::url::validate_http_url(&url, true, false).map_err(text)?;
        super::share::qr(&url)
    })
    .await
}

/// Öffnet die Seite, auf der man bei Netlify einen Zugangsschlüssel anlegt.
#[tauri::command]
pub async fn publish_netlify_help() -> Result<(), String> {
    blocking(|| browse::link(NETLIFY_TOKEN_PAGE)).await
}

impl Publishing {
    pub fn busy_with(&self, project: &Path) -> bool {
        lock(&self.jobs).contains_key(project)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::care::SystemDirRunner;
    use devwerft_core::stranger::Doubt;
    use std::process::Command;

    fn site() -> Site {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<title>x</title>").unwrap();
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "x",
            ],
        ] {
            let status = Command::new("git").current_dir(&dir).args(args).status();
            assert!(status.unwrap().success());
        }
        prepare(dir.path(), "HEAD", &SystemDirRunner)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn online_geht_nur_der_bestaetigte_stand() {
        let state = Publishing::default();
        let project = Path::new("/p");
        let offer = || state.offer(project, site(), Vec::new(), Report::default());
        assert!(state.confirmed(project, 1, false).is_err());
        let seen = offer();
        assert!(state.confirmed(project, seen.id, false).is_ok());
        assert!(state.confirmed(Path::new("/q"), seen.id, false).is_err());
        // Wird neu vorbereitet, gilt das alte Okay nicht mehr.
        let newer = offer();
        assert!(state.confirmed(project, seen.id, false).is_err());
        assert!(state.confirmed(project, newer.id, false).is_ok());
        state.discard(project);
        assert!(state.confirmed(project, newer.id, false).is_err());
    }

    #[test]
    fn offene_daten_brauchen_ein_eigenes_ja() {
        let state = Publishing::default();
        let project = Path::new("/p");
        let open = Report {
            doubts: vec![Doubt::Rules],
            ..Report::default()
        };
        let first = state.offer(project, site(), Vec::new(), open.clone());
        assert!(state.confirmed(project, first.id, false).is_err());
        assert!(state.confirmed(project, first.id, true).is_ok());
        // Nach dem Nachsehen gilt das alte Ja nicht mehr.
        let looked = state.looked(project, first.id, open).unwrap();
        assert!(state.confirmed(project, first.id, true).is_err());
        assert!(state.looked(project, first.id, Report::default()).is_err());
        let safe = state.looked(project, looked.id, Report::default()).unwrap();
        assert!(state.confirmed(project, safe.id, false).is_ok());
    }

    #[test]
    fn je_projekt_nur_ein_lauf() {
        let state = Publishing::default();
        assert!(!state.busy());
        assert!(state.begin(Path::new("/p"), Progress::Preparing).is_ok());
        assert!(state.begin(Path::new("/p"), Progress::Preparing).is_err());
        assert!(state.begin(Path::new("/q"), Progress::Preparing).is_ok());
        assert!(state.busy() && state.busy_with(Path::new("/p")));
    }
}
