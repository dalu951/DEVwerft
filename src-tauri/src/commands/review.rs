//! Eingehende Pull/Merge Requests prüfen (ADR-0018): auf Knopfdruck oder im
//! Hintergrund für Projekte, bei denen das automatische Prüfen an ist.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use devwerft_core::care::GitAuth;
use devwerft_core::diagnostics::fault;
use devwerft_core::flow::HarnessAgent;
use devwerft_core::forge::{Account, ForgeKind, PoliteClient, PrState, PullRequest, client_for};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::logins::Watch;
use devwerft_core::review::{
    Candidate, GitPrSource, PrSource, Review, ReviewSettings, ReviewStore, candidates,
    render_comment, review_diff,
};
use devwerft_core::talks::place_in;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::care::remote_account;
use super::forge::accounts_file;
use super::projects::Agents;
use super::sessions::ensure_ready;

/// Wie oft der Hintergrund nach neuen PRs schaut.
const WATCH_INTERVAL: Duration = Duration::from_secs(10 * 60);

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// PRs, die gerade geprüft werden (Projektordner, Nummer), damit Knopf und
/// Hintergrund nicht doppelt arbeiten.
#[derive(Default)]
pub struct Reviews {
    running: Mutex<HashSet<(PathBuf, u64)>>,
    /// Offene PRs je Projekt, wie der Dienst sie zuletzt nannte. Ergebnisse zu
    /// geschlossenen warten auf niemanden mehr.
    open: Mutex<HashMap<PathBuf, HashSet<u64>>>,
}

impl Reviews {
    fn note_open(&self, app: &AppHandle, root: &Path, prs: &[PullRequest]) {
        if let Ok(mut open) = self.open.lock() {
            open.insert(root.to_path_buf(), prs.iter().map(|p| p.number).collect());
        }
        super::inbox::poke(app);
    }

    /// `None`, solange der Dienst noch nicht geantwortet hat.
    pub fn known_open(&self, project: &Path) -> Option<HashSet<u64>> {
        let root = root_of(&project.to_string_lossy()).ok()?;
        self.open.lock().ok()?.get(&root).cloned()
    }

    fn claim(&self, root: &Path, number: u64) -> bool {
        self.running
            .lock()
            .map(|mut r| r.insert((root.to_path_buf(), number)))
            .unwrap_or(false)
    }

    fn release(&self, root: &Path, number: u64) {
        if let Ok(mut r) = self.running.lock() {
            r.remove(&(root.to_path_buf(), number));
        }
    }

    fn is_running(&self, root: &Path, number: u64) -> bool {
        self.running
            .lock()
            .map(|r| r.contains(&(root.to_path_buf(), number)))
            .unwrap_or(false)
    }
}

/// Was die Oberfläche zum Projekt zeigt.
#[derive(Debug, Serialize)]
pub struct ReviewOverview {
    pub kind: ForgeKind,
    pub repo: String,
    pub settings: ReviewSettings,
    pub items: Vec<ReviewItem>,
}

#[derive(Debug, Serialize)]
pub struct ReviewItem {
    #[serde(flatten)]
    pub candidate: Candidate,
    pub running: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ReviewEvent {
    Activity { tool: String, detail: String },
    Finished { review: Review },
    Failed { message: String },
}

fn root_of(repo: &str) -> Result<PathBuf, String> {
    let git = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
    Ok(git.info().map_err(|e| e.to_string())?.root)
}

/// Token nur für HTTPS-Remotes; bei SSH greifen die Schlüssel des Nutzers.
fn git_auth(root: &Path, account: &Account, token: &str) -> Option<GitAuth> {
    let url = Repo::open(root).ok()?.remote_url("origin")?;
    let https = url.starts_with("https://") || url.starts_with("http://");
    https.then(|| {
        let login = account.id.rsplit('/').next().unwrap_or_default();
        GitAuth::for_account(account.kind, login, token)
    })
}

#[tauri::command]
pub async fn review_overview(
    app: AppHandle,
    repo: String,
    reviews: State<'_, Arc<Reviews>>,
) -> Result<ReviewOverview, String> {
    let file = accounts_file(&app)?;
    let running = Arc::clone(reviews.inner());
    blocking(move || {
        let root = root_of(&repo)?;
        let (account, token, path) = remote_account(&file, &repo)?;
        let store = ReviewStore::open(&root)?;
        let http = PoliteClient::default();
        let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
        let prs = forge
            .list_pull_requests(&path, PrState::Open)
            .map_err(|e| e.to_string())?;
        running.note_open(&app, &root, &prs);
        let me = forge.current_user().ok().map(|u| u.login);
        let settings = store.settings();
        let items = candidates(prs, &store.reviews(), &settings, me.as_deref())
            .into_iter()
            .map(|candidate| ReviewItem {
                running: running.is_running(&root, candidate.pr.number),
                candidate,
            })
            .collect();
        Ok::<_, String>(ReviewOverview {
            kind: account.kind,
            repo: path,
            settings,
            items,
        })
    })
    .await
}

#[tauri::command]
pub async fn review_settings_save(repo: String, settings: ReviewSettings) -> Result<(), String> {
    blocking(move || ReviewStore::open(&root_of(&repo)?)?.set_settings(settings)).await
}

/// Prüft einen PR jetzt. Das Ergebnis wird gespeichert und, wenn so
/// eingestellt, gleich als Kommentar zurückgeschrieben.
#[tauri::command]
pub fn review_start(
    app: AppHandle,
    repo: String,
    number: u64,
    hooks: bool,
    on_event: Channel<ReviewEvent>,
    over_budget: Option<bool>,
) -> Result<(), String> {
    let root = root_of(&repo)?;
    let file = accounts_file(&app)?;
    let reviews = app.state::<Arc<Reviews>>().inner().clone();
    if !reviews.claim(&root, number) {
        return Err("Dieser Pull Request wird gerade schon geprüft.".into());
    }
    std::thread::spawn(move || {
        let result = (|| {
            let (account, token, path) = remote_account(&file, &repo)?;
            let http = PoliteClient::default();
            let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
            let pr = forge
                .list_pull_requests(&path, PrState::Open)
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|p| p.number == number)
                .ok_or_else(|| format!("Pull Request {number} ist nicht mehr offen."))?;
            let job = Job {
                app: &app,
                root: &root,
                account: &account,
                token: &token,
                path: &path,
                hooks,
                rule: super::history::rule(over_budget),
                watch: Watch::Present,
            };
            job.run(&pr, None, &mut |tool, detail| {
                let _ = on_event.send(ReviewEvent::Activity {
                    tool: tool.into(),
                    detail: detail.into(),
                });
            })
        })();
        reviews.release(&root, number);
        super::inbox::poke(&app);
        let _ = on_event.send(match result {
            Ok(Some(review)) => ReviewEvent::Finished { review },
            Ok(None) => ReviewEvent::Failed {
                message: "Nichts Neues zu prüfen.".into(),
            },
            Err(message) => ReviewEvent::Failed { message },
        });
    });
    Ok(())
}

/// Schreibt ein (evtl. bearbeitetes) Review als Kommentar zum Dienst.
#[tauri::command]
pub async fn review_post(app: AppHandle, repo: String, review: Review) -> Result<(), String> {
    let file = accounts_file(&app)?;
    blocking(move || {
        let root = root_of(&repo)?;
        let (account, token, path) = remote_account(&file, &repo)?;
        post(&root, &account, &token, &path, &review)?;
        super::inbox::poke(&app);
        Ok::<_, String>(())
    })
    .await
}

fn post(
    root: &Path,
    account: &Account,
    token: &str,
    path: &str,
    review: &Review,
) -> Result<(), String> {
    let store = ReviewStore::open(root)?;
    store.record(review)?;
    let http = PoliteClient::default();
    let rendered = render_comment(review);
    let findings = devwerft_core::review::inline_comments(review);
    // Lässt sich eine Zeile nicht einordnen, steht der Befund in der Übersicht.
    let lines = place_in(root, review.number, &review.head_sha, &findings).unwrap_or_else(|err| {
        fault("Befunde nicht in den Diff eingeordnet", err);
        Vec::new()
    });
    client_for(account, token, &http)
        .and_then(|f| f.post_review(path, review.number, &review.head_sha, &rendered, &lines))
        .map_err(|e| e.to_string())?;
    store.mark_posted(review.number, &review.head_sha)
}

/// Ein Review-Lauf für ein Projekt.
struct Job<'a> {
    app: &'a AppHandle,
    root: &'a Path,
    account: &'a Account,
    token: &'a str,
    path: &'a str,
    hooks: bool,
    rule: BudgetRule,
    watch: Watch,
}

impl Job<'_> {
    /// Holt den PR, prüft ihn und speichert das Ergebnis. Mit `skip_known`
    /// wird ein schon geprüfter Stand übersprungen (`Ok(None)`).
    fn run(
        &self,
        pr: &PullRequest,
        skip_known: Option<&Review>,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<Option<Review>, String> {
        let store = ReviewStore::open(self.root)?;
        let settings = store.settings();
        let harness = settings.harness;
        if !harness.supports(Autonomy::ReadOnly) {
            return Err(format!(
                "{} kann nicht nur lesend prüfen. Wähle einen anderen Agenten.",
                harness.label()
            ));
        }
        let source = GitPrSource {
            root: self.root.to_path_buf(),
            remote: "origin".into(),
            auth: git_auth(self.root, self.account, self.token),
        };
        let diff = source
            .fetch(self.account.kind, pr)
            .map_err(|e| format!("Die Änderungen konnten nicht geholt werden: {e}"))?;
        if skip_known.is_some_and(|r| r.head_sha == diff.head_sha) {
            return Ok(None);
        }
        ensure_ready(harness, self.root, self.hooks, || {})?;
        let env = super::models::session_env(self.app, harness, self.root, self.watch)?;
        let mut agent = HarnessAgent::new(
            harness,
            Autonomy::ReadOnly,
            self.root.to_path_buf(),
            Arc::new(AtomicBool::new(false)),
            super::history::meter(self.app, self.root, harness, "review", self.rule),
        )
        .with_env(env);

        let agents = self.app.state::<Arc<Agents>>().inner().clone();
        let key = format!("review-{}-{}", self.root.display(), pr.number);
        agents.started(
            key.clone(),
            "review",
            self.root.to_path_buf(),
            &format!("Prüft #{} {}", pr.number, pr.title),
        );
        let result = review_diff(&mut agent, harness, pr, &diff, now(), activity);
        agents.finished(&key);
        let review = result.map_err(|e| e.to_string())?;
        store.record(&review)?;
        if settings.post_automatically {
            post(self.root, self.account, self.token, self.path, &review)?;
            return Ok(store.latest(review.number));
        }
        Ok(Some(review))
    }
}

/// Startet den Hintergrund: alle zehn Minuten werden Projekte mit
/// automatischem Prüfen nach neuen PRs und neuen Commits durchsucht.
pub fn start_watcher(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // Erst etwas warten, damit der Start der App nicht ausgebremst wird.
        std::thread::sleep(Duration::from_secs(30));
        loop {
            watch_once(&app);
            std::thread::sleep(WATCH_INTERVAL);
        }
    });
}

fn watch_once(app: &AppHandle) {
    let Ok(registry) = super::projects::registry(app) else {
        return;
    };
    let Ok(file) = accounts_file(app) else {
        return;
    };
    let Ok(projects) = registry.view() else {
        return;
    };
    let reviews = app.state::<Arc<Reviews>>().inner().clone();
    for project in projects.projects.iter().filter(|p| !p.missing) {
        let repo = project.path.to_string_lossy().to_string();
        let Ok(root) = root_of(&repo) else { continue };
        let Ok(store) = ReviewStore::open(&root) else {
            continue;
        };
        let settings = store.settings();
        // Mit aufgebrauchtem Budget oder ohne Freigabe (ADR-0051) wird nicht
        // geprüft.
        let allowed = super::history::within_budget(app, &root).is_ok()
            && devwerft_core::trust::check(&root).is_ok();
        if settings.auto && !allowed {
            super::inbox::held(app, &root);
        }
        // Auch die Anmeldung des Agenten muss das erlauben (ADR-0081).
        let check =
            settings.auto && allowed && super::logins::permit(app, settings.harness, &root).is_ok();
        // Wartet noch ein Ergebnis, muss der Posteingang wissen, ob der PR noch
        // offen ist.
        if !check && store.reviews().iter().all(|r| r.posted) {
            continue;
        }
        let Ok((account, token, path)) = remote_account(&file, &repo) else {
            continue;
        };
        let http = PoliteClient::default();
        let Ok(forge) = client_for(&account, &token, &http) else {
            continue;
        };
        let Ok(prs) = forge.list_pull_requests(&path, PrState::Open) else {
            continue;
        };
        reviews.note_open(app, &root, &prs);
        if !check {
            continue;
        }
        let me = forge.current_user().ok().map(|u| u.login);
        let job = Job {
            app,
            root: &root,
            account: &account,
            token: &token,
            path: &path,
            hooks: false,
            rule: BudgetRule::Strict,
            watch: Watch::Alone,
        };
        for candidate in candidates(prs, &store.reviews(), &settings, me.as_deref())
            .into_iter()
            .filter(|c| c.watched)
        {
            let number = candidate.pr.number;
            if !reviews.claim(&root, number) {
                continue;
            }
            // Fehler eines PRs halten die anderen nicht auf; sie erscheinen
            // beim nächsten Öffnen der Ansicht, wenn der Nutzer selbst prüft.
            let _ = job.run(&candidate.pr, candidate.review.as_ref(), &mut |_, _| {});
            reviews.release(&root, number);
            super::inbox::poke(app);
        }
    }
}

/// Agenten, die für Reviews in Frage kommen (sie müssen nur lesend arbeiten können).
#[tauri::command]
pub fn review_harnesses() -> Vec<HarnessKind> {
    HarnessKind::ALL
        .iter()
        .copied()
        .filter(|h| h.supports(Autonomy::ReadOnly))
        .collect()
}
