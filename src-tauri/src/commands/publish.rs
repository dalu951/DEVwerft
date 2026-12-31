//! Fertige Produkte veröffentlichen (ADR-0044). Vorbereiten und Übertragen
//! sind zwei Befehle: Online geht nur ein vorbereiteter Stand, den der Mensch
//! gesehen und mit seiner Kennung bestätigt hat.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use base64::Engine;
use devwerft_core::browse;
use devwerft_core::care::Licenses;
use devwerft_core::forge::{SecretStore, UreqClient};
use devwerft_core::journey::PatientRunner;
use devwerft_core::project::{Block, package_slug};
use devwerft_core::publish::shield::Refused;
use devwerft_core::publish::{
    Camera, Consent, CopyNews, Draft, DraftShelf, Gaps, Host, Netlify, Obstacle, Offline, Outcome,
    Preview, Publication, PublishStore, Release, Server, ServerTarget, Setback, Site, Stage, Step,
    Target, Visitor, Webspace, WebspaceTarget, changed_since, connect, export, go_live,
    prepare_pictured, show_draft, withdraw_draft,
};
use devwerft_core::stranger::{Guest, Report, WebVisitor};
use devwerft_core::uptime::label_package;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tempfile::TempDir;

use super::blocking;
use super::forge::Keyring;
use super::history::now;
use super::server_copies::{Begin, Luggage, luggage, packed};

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
    /// Läuft der Entwurf unter seiner Adresse? (ADR-0151)
    CheckingDraft,
    Withdrawing,
    TakingOffline,
    /// Eine Kopie der Einträge kommt auf den Server zurück (ADR-0165).
    Restoring,
    /// Der eigene Server baut und wechselt (ADR-0163).
    Server {
        stage: Step,
    },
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
    /// Was beim Teilen des Links erscheint (ADR-0158).
    pub preview: Preview,
    /// Verweise ins Leere und anderes, was zum Rundsein fehlt.
    pub gaps: Gaps,
    /// Das sind die Dateien des Entwurfs, kein neuer Bau (ADR-0151).
    pub draft: bool,
    /// Liefe in einem Unterordner nicht, also auf dem Webspace nicht als Entwurf.
    pub rooted: bool,
    /// Auf dem Server gibt es noch keine Einträge, und diese könnten mit (ADR-0165).
    pub luggage: Option<Luggage>,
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
        draft: bool,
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
            preview: site.preview.clone(),
            gaps: site.gaps.clone(),
            draft,
            rooted: !site.server && site.rooted(),
            luggage: None,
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

    /// Was zum Server mitgehen könnte. Danach braucht es eine Antwort darauf.
    fn carry(&self, project: &Path, review: &mut Review, luggage: Luggage) {
        review.luggage = Some(luggage).filter(|l| !l.is_empty());
        if let Some(entry) = lock(&self.waiting).get_mut(project) {
            entry.review.luggage.clone_from(&review.luggage);
        }
    }

    /// Läuft hier etwas, oder sieht sich der Mensch gerade einen Stand an?
    pub fn engaged(&self, project: &Path) -> bool {
        self.busy_with(project) || lock(&self.waiting).contains_key(project)
    }

    fn progress(&self, project: &Path, step: Progress) {
        if let Some(job) = lock(&self.jobs).get_mut(project) {
            job.progress = step;
        }
    }

    fn discard(&self, project: &Path) {
        lock(&self.waiting).remove(project);
    }
}

/// Meldet das Projekt am Ende wieder frei, auch nach einem Fehler.
pub(super) struct Shift<'a> {
    app: &'a AppHandle,
    project: &'a Path,
    cancel: Arc<AtomicBool>,
}

impl<'a> Shift<'a> {
    pub(super) fn begin(
        app: &'a AppHandle,
        project: &'a Path,
        step: Progress,
    ) -> Result<Self, String> {
        let cancel = app.state::<Publishing>().begin(project, step)?;
        changed(app, project);
        Ok(Self {
            app,
            project,
            cancel,
        })
    }

    fn progress(&self, step: Progress) {
        advance(self.app, self.project, step);
    }
}

impl Drop for Shift<'_> {
    fn drop(&mut self) {
        lock(&self.app.state::<Publishing>().jobs).remove(self.project);
        changed(self.app, self.project);
    }
}

fn advance(app: &AppHandle, project: &Path, step: Progress) {
    app.state::<Publishing>().progress(project, step);
    changed(app, project);
}

pub(super) fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
}

pub(super) fn store(app: &AppHandle) -> Result<PublishStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| PublishStore::new(&dir.join("publications.json")))
        .map_err(|e| e.to_string())
}

/// Eine Seite, die DEVwerft veröffentlicht hat und die gerade online ist.
pub struct Online {
    pub url: String,
    pub title: Option<String>,
    /// Läuft auf dem eigenen Server und kann Fehler melden.
    pub server: bool,
}

pub fn online(app: &AppHandle, project: &Path) -> Result<Option<Online>, String> {
    let entry = store(app)?.get(project).map_err(text)?;
    Ok(entry.filter(|e| e.online).and_then(|e| {
        Some(Online {
            server: matches!(e.target, Target::Server(_)),
            url: e.url?,
            title: e.title,
        })
    }))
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

/// Die Dateien der Entwürfe liegen neben dem Verzeichnis der Veröffentlichungen.
fn shelf(app: &AppHandle) -> Result<DraftShelf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| DraftShelf::new(&dir.join("entwuerfe")))
        .map_err(|e| e.to_string())
}

/// Sieht unter der echten Adresse nach.
fn with_eyes<T>(
    app: &AppHandle,
    project: &Path,
    cancel: &AtomicBool,
    work: impl FnOnce(&Visitor<'_, UreqClient>) -> Result<T, String>,
) -> Result<T, String> {
    let browser = super::journey::browser_dir(app)?;
    let language = super::journey::language(app, project).unwrap_or_else(|_| "de".into());
    work(&Visitor {
        http: &UreqClient::default(),
        browser: Some(&browser),
        language: &language,
        pause: LOOK_PAUSE,
        cancel,
    })
}

/// Löscht den Entwurf beim Anbieter und danach die aufgehobenen Dateien.
fn withdraw(
    app: &AppHandle,
    project: &Path,
    cancel: &AtomicBool,
    entry: &mut Publication,
) -> Result<(), String> {
    if entry.draft.is_none() {
        return Ok(());
    }
    let (store, shelf) = (store(app)?, shelf(app)?);
    with_eyes(app, project, cancel, |eyes| {
        with_host(app, &entry.clone(), |host| {
            withdraw_draft(host, eyes, &shelf, entry, &mut |e| store.put(e)).map_err(text)
        })
    })
}

pub(super) fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn webspace_key(project: &Path) -> String {
    format!("publish:webspace:{}", project.display())
}

pub(super) fn load(app: &AppHandle, project: &Path) -> Result<Publication, String> {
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
    app: &AppHandle,
    publication: &Publication,
    work: impl FnOnce(&dyn Host) -> Result<T, String>,
) -> Result<T, String> {
    with_loaded_host(app, publication, None, work)
}

/// `bring`: Mit diesen Einträgen beginnt es auf dem eigenen Server.
fn with_loaded_host<T>(
    app: &AppHandle,
    publication: &Publication,
    bring: Option<&Path>,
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
        Target::Server(_) => {
            let project = &publication.project;
            let password = secret(&super::own_server::password_key(project))?;
            work(&Server {
                password: &password,
                env: super::keys::env(app, project)?,
                bring,
                report: &|stage| advance(app, project, Progress::Server { stage }),
            })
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
    /// Suchmaschinen sind gebeten, sie nicht aufzunehmen (ADR-0158).
    pub hidden: bool,
    pub releases: Vec<Release>,
    /// Die letzte Veröffentlichung klappte online nicht (ADR-0136).
    pub setback: Option<Setback>,
    /// Es gibt einen neueren gesicherten Stand als den veröffentlichten.
    pub newer: bool,
    /// Eine Fassung, die nur sieht, wer den Link hat (ADR-0151).
    pub draft: Option<Draft>,
    /// Das Produkt hat sich seit dem Entwurf verändert.
    pub draft_newer: bool,
    pub can_draft: bool,
    pub netlify_account: Option<String>,
    pub suggested_name: String,
    /// Das Produkt hat einen eigenen Server und geht nur als Paket hinaus.
    pub server: bool,
    /// Wie es um die Kopien der Einträge auf dem Server steht (ADR-0165).
    pub copies: CopyNews,
    pub progress: Option<Progress>,
    pub review: Option<Review>,
}

pub(super) fn view(app: &AppHandle, project: &Path) -> Result<PublishView, String> {
    let entry = store(app)?.get(project).map_err(text)?;
    let state = app.state::<Publishing>();
    let shown = entry.as_ref().and_then(|e| e.releases.first());
    let draft = entry.as_ref().and_then(|e| e.draft.clone());
    let newer = |commit: &str| changed_since(project, commit, &revision(app, project));
    Ok(PublishView {
        newer: shown.is_some_and(|r| newer(&r.commit)),
        draft_newer: draft.as_ref().is_some_and(|d| newer(&d.commit)),
        draft,
        can_draft: entry.as_ref().is_some_and(Publication::can_draft),
        target: entry.as_ref().map(|e| e.target.clone()),
        url: entry.as_ref().and_then(|e| e.url.clone()),
        online: entry.as_ref().is_some_and(|e| e.online),
        app: entry.as_ref().is_some_and(|e| e.app),
        offline: entry.as_ref().and_then(|e| e.offline),
        hidden: entry.as_ref().is_some_and(|e| e.hidden),
        setback: entry.as_ref().and_then(|e| e.setback.clone()),
        copies: entry.as_ref().map(|e| e.copies.clone()).unwrap_or_default(),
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
pub(super) fn choose(
    app: &AppHandle,
    project: &Path,
    target: Target,
) -> Result<PublishView, String> {
    let store = store(app)?;
    if app.state::<Publishing>().busy_with(project) {
        return Err("Das Veröffentlichen läuft gerade.".into());
    }
    if let Some(entry) = store.get(project).map_err(text)? {
        if entry.online {
            return Err("Dein Produkt ist schon online. Nimm es zuerst offline.".into());
        }
        if entry.draft.is_some() {
            return Err("Es gibt noch einen Entwurf. Verwirf ihn zuerst.".into());
        }
    }
    app.state::<Publishing>().discard(project);
    store
        .put(&Publication::new(project, target))
        .map_err(text)?;
    forget_passwords(project)?;
    changed(app, project);
    view(app, project)
}

/// Die Passwörter des bisherigen Ziels. Der Zugang zu Netlify gilt für alle Produkte.
fn forget_passwords(project: &Path) -> Result<(), String> {
    Keyring.delete(&webspace_key(project)).map_err(text)?;
    Keyring
        .delete(&super::own_server::password_key(project))
        .map_err(text)
}

/// Derselbe Server mit einem erneuerten Zugang oder, solange nichts online ist,
/// mit einer anderen Adresse.
pub(super) fn relink(
    app: &AppHandle,
    mut entry: Publication,
    target: ServerTarget,
) -> Result<(), String> {
    if app.state::<Publishing>().busy_with(&entry.project) {
        return Err("Das Veröffentlichen läuft gerade.".into());
    }
    if entry.online && entry.url.as_ref() != Some(&target.url) {
        return Err("Dein Produkt ist schon online. Nimm es zuerst offline.".into());
    }
    app.state::<Publishing>().discard(&entry.project);
    entry.url = Some(target.url.clone());
    entry.target = Target::Server(target);
    store(app)?.put(&entry).map_err(text)?;
    changed(app, &entry.project);
    Ok(())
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
        choose(&app, &project, target)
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
            entry.reconnect(known);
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

/// Baut und prüft. Dabei wird nichts übertragen. Mit `folder` sollen die Dateien
/// nur in einen Ordner, dafür braucht es keinen Zugang.
#[tauri::command]
pub async fn publish_prepare(
    app: AppHandle,
    project: PathBuf,
    commit: Option<String>,
    folder: bool,
) -> Result<Prepared, String> {
    blocking(move || prepare_now(&app, &project, commit, folder)).await
}

/// Passt das Produkt zum gewählten Ziel? Mit eigener Datenbank geht es nur auf den
/// eigenen Server, und nur solche Produkte gehen dorthin.
fn fits(site: &Site, target: &Target) -> bool {
    site.server == matches!(target, Target::Server(_))
}

fn prepare_now(
    app: &AppHandle,
    project: &Path,
    commit: Option<String>,
    folder: bool,
) -> Result<Prepared, String> {
    app.state::<Publishing>().discard(project);
    let shift = Shift::begin(app, project, Progress::Preparing)?;
    let entry = store(app)?.get(project).map_err(text)?;
    let wanted = commit.unwrap_or_else(|| revision(app, project));
    let runner = PatientRunner::new(Arc::clone(&shift.cancel), BUILD_LIMIT);
    let browser = super::journey::browser_dir(app)?;
    let language = super::journey::language(app, project).unwrap_or_else(|_| "de".into());
    let camera = Camera {
        browser: Some(&browser),
        language: &language,
        cancel: &shift.cancel,
    };
    let result = prepare_pictured(project, &wanted, &runner, &camera).map_err(text)?;
    if shift.cancel.load(Ordering::Relaxed) {
        return Err("Angehalten.".to_string());
    }
    let site = match result {
        Ok(site) => site,
        Err(obstacle) => return Ok(Prepared::Blocked { obstacle }),
    };
    let conflicts = match &entry {
        Some(entry) if !folder && fits(&site, &entry.target) => with_host(app, entry, |host| {
            host.conflicts(&site, entry).map_err(text)
        })?,
        _ => Vec::new(),
    };
    let stranger = site
        .trial(&shift.cancel)
        .unwrap_or_else(|| look(app, project, &site, false));
    if shift.cancel.load(Ordering::Relaxed) {
        return Err("Angehalten.".to_string());
    }
    let state = app.state::<Publishing>();
    let luggage = if site.server && !folder && !super::own_server::has_entries(app, project)? {
        luggage(app, project)?
    } else {
        Luggage::default()
    };
    let mut review = state.offer(project, site, conflicts, stranger, false);
    state.carry(project, &mut review, luggage);
    Ok(Prepared::Ready {
        review: Box::new(review),
    })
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
        // Zu den aufgehobenen Dateien fehlt, wo die Datenbank liegt. Nachgesehen wurde vorher.
        if before.draft {
            return Err("Hier gibt es nichts mehr nachzusehen.".to_string());
        }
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

/// Das Bild zum Teilen, damit der Mensch es vor dem Veröffentlichen sieht.
#[tauri::command]
pub async fn publish_picture(
    app: AppHandle,
    project: PathBuf,
    id: u64,
) -> Result<Option<String>, String> {
    blocking(move || {
        let (site, _) = app.state::<Publishing>().seen(&project, id)?;
        Ok::<_, String>(site.picture().map(|(kind, bytes)| {
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            format!("data:{kind};base64,{data}")
        }))
    })
    .await
}

/// Hält das Vorbereiten oder das Nachsehen an. Eine laufende Übertragung wird zu
/// Ende geführt, damit keine halbe Seite online steht. Ohne Nachsehen bleibt die
/// neue Fassung online.
#[tauri::command]
pub fn publish_cancel(project: PathBuf, state: State<'_, Publishing>) {
    if let Some(job) = lock(&state.jobs).get(&project)
        && matches!(
            job.progress,
            Progress::Preparing | Progress::CheckingNew | Progress::CheckingDraft
        )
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
#[allow(clippy::too_many_arguments)]
pub async fn publish_go(
    app: AppHandle,
    project: PathBuf,
    id: u64,
    replace: bool,
    accept_open: bool,
    stay: bool,
    hidden: bool,
    begin: Option<Begin>,
) -> Result<Outcome, String> {
    blocking(move || {
        let offered = app.state::<Publishing>().seen(&project, id)?.1.luggage;
        if offered.is_some() && begin.is_none() {
            return Err("Wähle zuerst, womit dein Produkt auf dem Server beginnt.".into());
        }
        let site = app
            .state::<Publishing>()
            .confirmed(&project, id, accept_open)?;
        if !fits(&site, &load(&app, &project)?.target) {
            return Err(if site.server {
                "Dein Produkt braucht einen eigenen Server. Wähle ihn als Ziel oder nimm es als Ordner mit.".into()
            } else {
                "Dein Produkt braucht keinen eigenen Server mehr. Wähle dafür ein anderes Ziel."
                    .into()
            });
        }
        let bring = match begin.filter(|_| offered.is_some()) {
            Some(begin) => packed(&app, &project, begin)?,
            None => None,
        };
        let shift = Shift::begin(&app, &project, Progress::Uploading { done: 0, total: 0 })?;
        let consent = Consent {
            replace,
            stay,
            hidden,
            at: now(),
        };
        go_now(&app, &project, &shift, &site, consent, bring.as_ref().map(TempDir::path))
    })
    .await
}

fn go_now(
    app: &AppHandle,
    project: &Path,
    shift: &Shift<'_>,
    site: &Site,
    consent: Consent,
    bring: Option<&Path>,
) -> Result<Outcome, String> {
    let store = store(app)?;
    let mut entry = load(app, project)?;
    if site.server {
        super::uptime::label(project, |key| site.label(key));
    }
    let outcome = with_eyes(app, project, &shift.cancel, |eyes| {
        with_loaded_host(app, &entry.clone(), bring, |host| {
            go_live(
                host,
                eyes,
                site,
                &mut entry,
                consent,
                &mut |stage| shift.progress(stage.into()),
                &mut |entry| store.put(entry),
            )
            .map_err(text)
        })
    });
    // Was jetzt alle sehen, braucht keinen Entwurf mehr. Gelingt das Aufräumen
    // nicht, bleibt er in der Oberfläche stehen und lässt sich dort verwerfen.
    if outcome.is_ok() && entry.draft_is_live() {
        shift.progress(Progress::Withdrawing);
        let _ = withdraw(app, project, &AtomicBool::new(false), &mut entry);
    }
    // Auch nach einem Abbruch kann sich geändert haben, was online ist.
    super::uptime::restart(app, project);
    super::server_guard::renew(app, project);
    app.state::<Publishing>().discard(project);
    outcome
}

/// Stellt eine geprüfte Sicherheitskorrektur ohne Nachfrage online (ADR-0162).
/// Was sonst ein Ja im Dialog bräuchte, ist hier ein Grund, es zu lassen. `still`
/// sagt kurz vor der Übertragung, ob es noch gewollt ist, sonst `None`.
pub(super) fn correct(
    app: &AppHandle,
    project: &Path,
    commit: &str,
    still: impl Fn() -> bool,
) -> Result<Option<Outcome>, Refused> {
    let failed = |message| Refused::Failed { message };
    let state = app.state::<Publishing>();
    let review = match prepare_now(app, project, Some(commit.into()), false).map_err(failed)? {
        Prepared::Ready { review } => review,
        Prepared::Blocked { .. } => return Err(Refused::Blocked),
    };
    let refused = if !review.stranger.clear() {
        Some(Refused::Open)
    } else if !review.conflicts.is_empty() {
        Some(Refused::Conflicts)
    } else if review.server {
        Some(Refused::Blocked)
    } else {
        None
    };
    if let Some(refused) = refused {
        state.discard(project);
        return Err(refused);
    }
    // Kommt der Mensch dazwischen, geht er vor.
    let Ok(site) = state.confirmed(project, review.id, false) else {
        return Ok(None);
    };
    let Ok(shift) = Shift::begin(app, project, Progress::Uploading { done: 0, total: 0 }) else {
        return Ok(None);
    };
    if !still() {
        state.discard(project);
        return Ok(None);
    }
    let consent = Consent {
        replace: false,
        stay: false,
        // Ob Suchmaschinen die Seite finden, bleibt, wie der Mensch es wählte.
        hidden: load(app, project).map_err(failed)?.hidden,
        at: now(),
    };
    go_now(app, project, &shift, &site, consent, None)
        .map(Some)
        .map_err(failed)
}

/// Zeigt den bestätigten Stand unter einer eigenen Adresse. Die Fassung für alle
/// bleibt, wie sie ist (ADR-0151).
#[tauri::command]
pub async fn publish_show(
    app: AppHandle,
    project: PathBuf,
    id: u64,
    accept_open: bool,
) -> Result<PublishView, String> {
    blocking(move || {
        {
            let state = app.state::<Publishing>();
            let site = state.confirmed(&project, id, accept_open)?;
            let (_, review) = state.seen(&project, id)?;
            let shift = Shift::begin(&app, &project, Progress::Uploading { done: 0, total: 0 })?;
            let (store, shelf) = (store(&app)?, shelf(&app)?);
            let mut entry = load(&app, &project)?;
            let shown = with_eyes(&app, &project, &shift.cancel, |eyes| {
                with_host(&app, &entry.clone(), |host| {
                    show_draft(
                        host,
                        eyes,
                        &shelf,
                        (&site, &review.stranger),
                        &mut entry,
                        now(),
                        &mut |stage| {
                            shift.progress(match stage {
                                Stage::CheckingNew => Progress::CheckingDraft,
                                stage => stage.into(),
                            })
                        },
                        &mut |entry| store.put(entry),
                    )
                    .map_err(text)
                })
            });
            state.discard(&project);
            shown?;
        }
        view(&app, &project)
    })
    .await
}

/// Legt die Dateien des Entwurfs zum Übernehmen bereit. Online gehen sie erst nach
/// dem Okay wie jede Fassung.
#[tauri::command]
pub async fn publish_adopt(app: AppHandle, project: PathBuf) -> Result<Review, String> {
    blocking(move || {
        app.state::<Publishing>().discard(&project);
        let _shift = Shift::begin(&app, &project, Progress::Preparing)?;
        let entry = load(&app, &project)?;
        let draft = entry
            .draft
            .as_ref()
            .filter(|d| d.ready)
            .ok_or("Es gibt keinen Entwurf zum Übernehmen.")?;
        let (site, mut stranger) = shelf(&app)?.take(&project, draft).map_err(text)?;
        stranger.remote = None;
        let conflicts = with_host(&app, &entry, |host| {
            host.conflicts(&site, &entry).map_err(text)
        })?;
        Ok::<_, String>(
            app.state::<Publishing>()
                .offer(&project, site, conflicts, stranger, true),
        )
    })
    .await
}

/// Verwirft den Entwurf. Danach führt der Link ins Leere.
#[tauri::command]
pub async fn publish_withdraw(app: AppHandle, project: PathBuf) -> Result<PublishView, String> {
    blocking(move || {
        {
            let shift = Shift::begin(&app, &project, Progress::Withdrawing)?;
            app.state::<Publishing>().discard(&project);
            let mut entry = load(&app, &project)?;
            withdraw(&app, &project, &shift.cancel, &mut entry)?;
        }
        view(&app, &project)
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
    hidden: bool,
) -> Result<PathBuf, String> {
    blocking(move || {
        let site = app
            .state::<Publishing>()
            .confirmed(&project, id, accept_open)?;
        let name = view(&app, &project)?.suggested_name;
        // Wo der Ordner einmal steht, ist offen, deshalb ohne Adresse.
        let site = site.finished(None, hidden).map_err(text)?;
        let made = export(&site, &folder, &format!("{name}-online")).map_err(text)?;
        if site.server {
            super::uptime::label(&project, |key| label_package(&made, &site.commit, key));
            super::shield::handed(&app, &project, &site.commit);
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
            let shift = Shift::begin(&app, &project, Progress::TakingOffline)?;
            let store = store(&app)?;
            let mut entry = load(&app, &project)?;
            with_host(&app, &entry.clone(), |host| {
                host.take_offline(&mut entry).map_err(text)
            })?;
            entry.setback = None;
            store.put(&entry).map_err(text)?;
            // „Nicht mehr zu erreichen“ gilt auch für den Entwurf.
            withdraw(&app, &project, &shift.cancel, &mut entry)?;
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
        // Ohne Ziel ließe sich ein Entwurf nicht mehr löschen.
        let entry = store(&app)?.get(&project).map_err(text)?;
        if entry.is_some_and(|e| e.draft.is_some()) {
            return Err("Es gibt noch einen Entwurf. Verwirf ihn zuerst.".into());
        }
        app.state::<Publishing>().discard(&project);
        store(&app)?.remove(&project).map_err(text)?;
        forget_passwords(&project)?;
        super::shield::forget(&app, &project);
        super::server_guard::forget(&app, &project);
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Die Adresse der Seite oder die ihres Entwurfs.
fn address(app: &AppHandle, project: &Path, draft: bool) -> Result<String, String> {
    let entry = load(app, project)?;
    let url = if draft {
        entry.draft.and_then(|d| d.url)
    } else {
        entry.url
    };
    devwerft_core::url::validate_http_url(&url.unwrap_or_default(), true, false).map_err(text)
}

/// Öffnet die veröffentlichte Seite oder ihren Entwurf im Browser.
#[tauri::command]
pub async fn publish_open(app: AppHandle, project: PathBuf, draft: bool) -> Result<(), String> {
    blocking(move || {
        let url = address(&app, &project, draft)?;
        browse::link(&url)
    })
    .await
}

/// Die Adresse der veröffentlichten Seite oder ihres Entwurfs als QR-Code.
#[tauri::command]
pub async fn publish_qr(app: AppHandle, project: PathBuf, draft: bool) -> Result<String, String> {
    blocking(move || {
        let url = address(&app, &project, draft)?;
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
    use devwerft_core::publish::prepare;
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
        let offer = || state.offer(project, site(), Vec::new(), Report::default(), false);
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
        let first = state.offer(project, site(), Vec::new(), open.clone(), false);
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
