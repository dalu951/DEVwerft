//! Eingehende Pull/Merge Requests prüfen (ADR-0018): auf Knopfdruck oder im
//! Hintergrund für Projekte, bei denen das automatische Prüfen an ist.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use devwerft_core::care::GitAuth;
use devwerft_core::diagnostics::fault;
use devwerft_core::flow::HarnessAgent;
use devwerft_core::forge::{Account, ForgeKind, PoliteClient, PrState, PullRequest, client_for};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{BudgetRule, UsageLedger};
use devwerft_core::logins::Watch;
use devwerft_core::review::{
    Candidate, Estimate, GitPrSource, Limits, Plan, PrSource, Progress, Review, ReviewSettings,
    ReviewStore, Seat, Skipped, candidates, estimate, plan, render_comment, review,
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
/// Hintergrund nicht doppelt arbeiten. Der Schalter hält die Prüfung an.
#[derive(Default)]
pub struct Reviews {
    running: Mutex<HashMap<(PathBuf, u64), Arc<AtomicBool>>>,
    /// Vom Menschen angehalten: Der Hintergrund beginnt damit nicht von selbst
    /// noch einmal, bis er die Prüfung selbst startet oder die App neu startet.
    halted: Mutex<HashSet<(PathBuf, u64)>>,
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

    /// Der Schalter zum Anhalten, oder `None`, wenn die Prüfung schon läuft.
    fn claim(&self, root: &Path, number: u64) -> Option<Arc<AtomicBool>> {
        match self
            .running
            .lock()
            .ok()?
            .entry((root.to_path_buf(), number))
        {
            Entry::Occupied(_) => None,
            Entry::Vacant(free) => Some(Arc::clone(free.insert(Arc::default()))),
        }
    }

    fn stop(&self, root: &Path, number: u64) {
        if let Ok(running) = self.running.lock()
            && let Some(stop) = running.get(&(root.to_path_buf(), number))
        {
            stop.store(true, Ordering::Relaxed);
            if let Ok(mut halted) = self.halted.lock() {
                halted.insert((root.to_path_buf(), number));
            }
        }
    }

    fn resume(&self, root: &Path, number: u64) {
        if let Ok(mut halted) = self.halted.lock() {
            halted.remove(&(root.to_path_buf(), number));
        }
    }

    fn is_halted(&self, root: &Path, number: u64) -> bool {
        self.halted
            .lock()
            .is_ok_and(|h| h.contains(&(root.to_path_buf(), number)))
    }

    fn release(&self, root: &Path, number: u64) {
        if let Ok(mut r) = self.running.lock() {
            r.remove(&(root.to_path_buf(), number));
        }
    }

    fn is_running(&self, root: &Path, number: u64) -> bool {
        self.running
            .lock()
            .map(|r| r.contains_key(&(root.to_path_buf(), number)))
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
    Progress(Progress),
    Finished { review: Review },
    Stopped,
    Failed { message: String },
}

/// Was eine Prüfung umfasst und ungefähr kostet, bevor sie beginnt (ADR-0087).
#[derive(Debug, Serialize)]
pub struct ReviewPreview {
    parts: usize,
    files: Vec<String>,
    skipped: Vec<Skipped>,
    reviewers: Vec<HarnessKind>,
    estimate: Estimate,
}

fn root_of(repo: &str) -> Result<PathBuf, String> {
    let git = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
    Ok(git.info().map_err(|e| e.to_string())?.root)
}

/// Token nur für HTTPS-Remotes (oder strenges Loopback-HTTP) des passenden
/// Kontohosts; bei SSH greifen die Schlüssel des Nutzers.
fn git_auth(root: &Path, account: &Account, token: &str) -> Option<GitAuth> {
    let url = Repo::open(root).ok()?.remote_fetch_url("origin")?;
    devwerft_core::forge::auth_for_url(account, token, &url)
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

/// Holt die Änderungen und sagt, was die Prüfung umfasst. Es startet kein Agent.
#[tauri::command]
pub async fn review_preview(
    app: AppHandle,
    repo: String,
    number: u64,
) -> Result<ReviewPreview, String> {
    let file = accounts_file(&app)?;
    blocking(move || {
        let root = root_of(&repo)?;
        let (account, token, path) = remote_account(&file, &repo)?;
        let pr = open_pr(&account, &token, &path, number)?;
        let reviewers = ReviewStore::open(&root)?.settings().reviewers();
        let limits = Limits::for_agents(&reviewers, false);
        let plan = fetch_plan(&root, &account, &token, &pr, limits)?;
        let ledger = UsageLedger::new(&super::history::usage_file(&app)?);
        let rates: Vec<Option<f64>> = reviewers
            .iter()
            .map(|h| ledger.rate(*h, super::models::model_name(&app, *h).as_deref()))
            .collect();
        Ok::<_, String>(ReviewPreview {
            parts: plan.parts.len(),
            estimate: estimate(&plan, &rates),
            files: plan.files,
            skipped: plan.skipped,
            reviewers,
        })
    })
    .await
}

/// Hält eine laufende Prüfung an, auch eine im Hintergrund.
#[tauri::command]
pub async fn review_stop(
    repo: String,
    number: u64,
    reviews: State<'_, Arc<Reviews>>,
) -> Result<(), String> {
    let reviews = Arc::clone(reviews.inner());
    blocking(move || {
        reviews.stop(&root_of(&repo)?, number);
        Ok::<_, String>(())
    })
    .await
}

fn open_pr(account: &Account, token: &str, path: &str, number: u64) -> Result<PullRequest, String> {
    let http = PoliteClient::default();
    client_for(account, token, &http)
        .and_then(|forge| forge.list_pull_requests(path, PrState::Open))
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.number == number)
        .ok_or_else(|| format!("Pull Request {number} ist nicht mehr offen."))
}

fn fetch_plan(
    root: &Path,
    account: &Account,
    token: &str,
    pr: &PullRequest,
    limits: Limits,
) -> Result<Plan, String> {
    let source = GitPrSource {
        root: root.to_path_buf(),
        remote: "origin".into(),
        auth: git_auth(root, account, token),
    };
    let diff = source
        .fetch(account.kind, pr)
        .map_err(|e| format!("Die Änderungen konnten nicht geholt werden: {e}"))?;
    Ok(plan(&diff, limits))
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
    let Some(stop) = reviews.claim(&root, number) else {
        return Err("Dieser Pull Request wird gerade schon geprüft.".into());
    };
    reviews.resume(&root, number);
    std::thread::spawn(move || {
        let result = (|| {
            let (account, token, path) = remote_account(&file, &repo)?;
            let pr = open_pr(&account, &token, &path, number)?;
            let job = Job {
                app: &app,
                root: &root,
                account: &account,
                token: &token,
                path: &path,
                hooks,
                rule: super::history::rule(over_budget),
                watch: Watch::Present,
                stop: &stop,
            };
            job.run(&pr, None, &mut |progress| {
                let _ = on_event.send(ReviewEvent::Progress(progress));
            })
        })();
        reviews.release(&root, number);
        super::inbox::poke(&app);
        let _ = on_event.send(match result {
            Err(_) if stop.load(Ordering::Relaxed) => ReviewEvent::Stopped,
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
    stop: &'a Arc<AtomicBool>,
}

impl Job<'_> {
    /// Holt den PR, prüft ihn und speichert das Ergebnis. Mit `skip_known`
    /// wird ein schon geprüfter Stand übersprungen (`Ok(None)`).
    fn run(
        &self,
        pr: &PullRequest,
        skip_known: Option<&Review>,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Option<Review>, String> {
        let store = ReviewStore::open(self.root)?;
        let settings = store.settings();
        let reviewers = settings.reviewers();
        if let Some(h) = reviewers.iter().find(|h| !h.supports(Autonomy::ReadOnly)) {
            return Err(format!(
                "{} kann nicht nur lesend prüfen. Wähle einen anderen Agenten.",
                h.label()
            ));
        }
        let limits = Limits::for_agents(&reviewers, self.watch == Watch::Alone);
        let plan = fetch_plan(self.root, self.account, self.token, pr, limits)?;
        if skip_known.is_some_and(|r| r.head_sha == plan.head_sha) {
            return Ok(None);
        }
        let mut agents = Vec::new();
        for harness in reviewers {
            ensure_ready(harness, self.root, self.hooks, || {})?;
            let env = super::models::session_env(self.app, harness, self.root, self.watch)?;
            let agent = HarnessAgent::new(
                harness,
                Autonomy::ReadOnly,
                self.root.to_path_buf(),
                Arc::clone(self.stop),
                super::history::meter(self.app, self.root, harness, "review", self.rule),
            )
            .with_env(env);
            agents.push((harness, agent));
        }
        let mut seats: Vec<Seat> = agents
            .iter_mut()
            .map(|(harness, agent)| Seat {
                harness: *harness,
                agent,
            })
            .collect();

        let shown = self.app.state::<Arc<Agents>>().inner().clone();
        let key = format!("review-{}-{}", self.root.display(), pr.number);
        shown.started(
            key.clone(),
            "review",
            self.root.to_path_buf(),
            &format!("Prüft #{} {}", pr.number, pr.title),
        );
        let result = review(&mut seats, pr, &plan, now(), progress);
        shown.finished(&key);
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
        // Auch die Anmeldung jedes Agenten muss das erlauben (ADR-0081).
        let check = settings.auto
            && allowed
            && settings
                .reviewers()
                .iter()
                .all(|h| super::logins::permit(app, *h, &root).is_ok());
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
        for candidate in candidates(prs, &store.reviews(), &settings, me.as_deref())
            .into_iter()
            .filter(|c| c.watched && !reviews.is_halted(&root, c.pr.number))
        {
            let number = candidate.pr.number;
            let Some(stop) = reviews.claim(&root, number) else {
                continue;
            };
            let job = Job {
                app,
                root: &root,
                account: &account,
                token: &token,
                path: &path,
                hooks: false,
                rule: BudgetRule::Strict,
                watch: Watch::Alone,
                stop: &stop,
            };
            // Fehler eines PRs halten die anderen nicht auf; sie erscheinen
            // beim nächsten Öffnen der Ansicht, wenn der Nutzer selbst prüft.
            let _ = job.run(&candidate.pr, candidate.review.as_ref(), &mut |_| {});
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angehaltenes_beginnt_nicht_von_selbst_neu() {
        let reviews = Reviews::default();
        let root = Path::new("/projekt");
        let stop = reviews.claim(root, 7).unwrap();
        assert!(reviews.claim(root, 7).is_none());
        reviews.stop(root, 8);
        assert!(!reviews.is_halted(root, 8));
        reviews.stop(root, 7);
        assert!(stop.load(Ordering::Relaxed) && reviews.is_halted(root, 7));
        reviews.release(root, 7);
        assert!(!reviews.is_running(root, 7) && reviews.is_halted(root, 7));
        reviews.resume(root, 7);
        assert!(!reviews.is_halted(root, 7));
    }

    #[test]
    fn fortschritt_kommt_flach_bei_der_oberflaeche_an() {
        let event = ReviewEvent::Progress(Progress::Part {
            harness: HarnessKind::Codex,
            part: 2,
            of: 5,
        });
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({"kind": "progress", "step": "part", "harness": "codex", "part": 2, "of": 5})
        );
    }

    #[test]
    fn git_auth_nutzt_host_abgleich_und_account_login() {
        let set_origin = |url: &str| {
            let dir = tempfile::tempdir().unwrap();
            Repo::init(dir.path()).unwrap();
            let config = dir.path().join(".git/config");
            let mut text = std::fs::read_to_string(&config).unwrap();
            text.push_str(&format!("\n[remote \"origin\"]\n\turl = {url}\n"));
            std::fs::write(&config, text).unwrap();
            dir
        };
        let gh = Account::new(ForgeKind::GitHub, None, "github.com/dalu").with_username("dalu");
        let ok = set_origin("https://github.com/dalu/app.git");
        let auth = git_auth(ok.path(), &gh, "tok").unwrap();
        assert_eq!(auth.username, "x-access-token");

        let wrong_host = set_origin("https://evil.example/dalu/app.git");
        assert!(git_auth(wrong_host.path(), &gh, "tok").is_none());

        let plain_http = set_origin("http://github.com/dalu/app.git");
        assert!(git_auth(plain_http.path(), &gh, "tok").is_none());

        let ssh = set_origin("git@github.com:dalu/app.git");
        assert!(git_auth(ssh.path(), &gh, "tok").is_none());

        let local = Account::new(
            ForgeKind::Gitea,
            Some("http://127.0.0.1:3000".into()),
            "127.0.0.1:3000/alice",
        )
        .with_username("alice-login");
        let loopback = set_origin("http://127.0.0.1:3000/alice/app.git");
        let auth = git_auth(loopback.path(), &local, "tok").unwrap();
        assert_eq!(auth.username, "alice-login");
    }
}
