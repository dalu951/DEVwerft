//! Posteingang „Wartet auf dich“ (ADR-0062): sammelt aus allen Projekten, was
//! den Menschen braucht, und meldet es auf dem Rechner und auf Wunsch ohne
//! Inhalt aufs Handy. Die Regeln stehen in `devwerft_core::inbox`.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use devwerft_core::diagnostics::fault;
use devwerft_core::forge::SecretStore;
use devwerft_core::harness::HarnessKind;
use devwerft_core::history::{BudgetStop, UsageLedger, Work};
use devwerft_core::inbox::week::{self, Sources, Span, Week};
use devwerft_core::inbox::{
    InboxStore, Item, Place, Settings, State as Memory, View, notices, push, sources,
};
use devwerft_core::review::ReviewStore;
use devwerft_core::sandbox;
use devwerft_core::trust;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::forge::Keyring;
use super::history::now;

/// Der Posteingang hat sich geändert.
const CHANGED: &str = "inbox-changed";
/// Auch ohne Anstoß wird so oft nachgesehen.
const TICK: Duration = Duration::from_secs(20);
/// Mehrere Anstöße kurz hintereinander werden zu einem.
const SETTLE: Duration = Duration::from_millis(300);
const TOKEN_KEY: &str = "inbox-push-token";

#[derive(Default)]
pub struct Inbox {
    view: Mutex<View>,
    /// Projekte, in denen Arbeit im Hintergrund wegen Budget oder fehlender
    /// Freigabe wartet. Der Posteingang prüft selbst, ob das noch stimmt.
    held: Mutex<BTreeSet<PathBuf>>,
    /// Agenten, die dort mit ihrer Anmeldung nicht von selbst starten (ADR-0081).
    barred: Mutex<BTreeSet<(HarnessKind, PathBuf)>>,
    wake: (Mutex<bool>, Condvar),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn inbox(app: &AppHandle) -> Arc<Inbox> {
    app.state::<Arc<Inbox>>().inner().clone()
}

fn store(app: &AppHandle) -> Result<InboxStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| InboxStore::new(&dir.join("inbox.json")))
        .map_err(|e| e.to_string())
}

/// Etwas könnte sich geändert haben: bald neu nachsehen.
pub fn poke(app: &AppHandle) {
    let inbox = inbox(app);
    *lock(&inbox.wake.0) = true;
    inbox.wake.1.notify_all();
}

/// Arbeit ohne Aufsicht wartet hier auf Budget oder Freigabe.
pub fn held(app: &AppHandle, project: &Path) {
    if lock(&inbox(app).held).insert(project.to_path_buf()) {
        poke(app);
    }
}

/// Der Agent darf hier mit seiner Anmeldung nicht ohne Aufsicht arbeiten.
pub fn barred(app: &AppHandle, harness: HarnessKind, project: &Path) {
    if lock(&inbox(app).barred).insert((harness, project.to_path_buf())) {
        poke(app);
    }
}

/// Was mit der App endet, ist kein Ergebnis. Das meldet der nächste Start
/// (ADR-0099).
pub fn finished(app: &AppHandle, item: Item) {
    if sandbox::ending() {
        return;
    }
    change(app, |memory| memory.finished(item));
}

pub fn forget(app: &AppHandle, id: &str) {
    change(app, |memory| memory.forget(id));
}

fn change(app: &AppHandle, work: impl FnOnce(&mut Memory)) {
    if let Err(err) = store(app).and_then(|s| s.update(work)) {
        fault("Posteingang nicht aktualisiert", err);
    }
    poke(app);
}

/// Darf DEVwerft im Verlauf nach Wiederholungen suchen (ADR-0159)?
pub fn watches_repeats(app: &AppHandle) -> Result<bool, String> {
    Ok(store(app)?.settings()?.repeats)
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let inbox = inbox(&app);
        loop {
            if let Err(err) = refresh(&app, &inbox) {
                fault("Posteingang nicht aktualisiert", err);
            }
            let woken = lock(&inbox.wake.0);
            let (mut woken, _) = inbox
                .wake
                .1
                .wait_timeout_while(woken, TICK, |woken| !*woken)
                .unwrap_or_else(|e| e.into_inner());
            if *woken {
                drop(woken);
                std::thread::sleep(SETTLE);
                woken = lock(&inbox.wake.0);
            }
            *woken = false;
        }
    });
}

/// Verlaufs-IDs der Arbeit, die an einer Nutzungsgrenze auf den Menschen wartet.
pub fn limited(app: &AppHandle) -> Result<Vec<(Work, String)>, String> {
    store(app)?.update(|memory| {
        let work = |item: &Item| match item.place {
            Place::Session => Some(Work::Session),
            Place::Parallel => Some(Work::Parallel),
            Place::Flow => Some(Work::Flow),
            _ => None,
        };
        memory
            .limited()
            .filter_map(|item| Some((work(item)?, item.record.clone()?)))
            .collect()
    })
}

fn refresh(app: &AppHandle, inbox: &Inbox) -> Result<(), String> {
    // Ein verbundenes Handy soll nicht auf langsamere Quellen warten.
    app.state::<Arc<super::link::SessionFeed>>().look_again(app);
    let found = collect(app, inbox)?;
    let store = store(app)?;
    let projects = projects(app)?;
    let span = Span::last();
    if store.update(|memory| memory.wants_week(&span, now()))? {
        let week = Week::new(span, &look_back(app, &span), &projects, now());
        store.update(|memory| memory.keep_week(week))?;
    }
    let watching = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_focused().unwrap_or(false));
    let (view, fresh, settings, push) = store.update(|memory| {
        let mut view = memory.view(found, now());
        name(&mut view, &projects);
        view.week = memory.week(&span, &projects);
        let fresh = memory.announce(&view.open, watching);
        let push = memory.push_due(&view.open, now());
        (view, fresh, memory.settings.clone(), push)
    })?;
    show(app, inbox, view.clone());
    for notice in notices(&fresh, &settings.language) {
        super::system::notify(app, &notice.title, &notice.body);
    }
    if push {
        let result = send(&settings);
        store.update(|memory| memory.push_result(&view.open, result, now()))?;
    }
    Ok(())
}

fn show(app: &AppHandle, inbox: &Inbox, view: View) {
    let mut current = lock(&inbox.view);
    if *current != view {
        let _ = app.emit(CHANGED, &view);
        *current = view;
    }
}

fn send(settings: &Settings) -> Result<(), String> {
    let token = Keyring.get(TOKEN_KEY).map_err(|e| e.to_string())?;
    push::send(
        &push::PushClient::default(),
        &settings.push.address,
        token.as_deref(),
        &settings.language,
    )
}

fn projects(app: &AppHandle) -> Result<Vec<(PathBuf, String)>, String> {
    Ok(super::projects::registry(app)?
        .load()
        .map_err(|e| e.to_string())?
        .projects
        .into_iter()
        .map(|p| (p.path, p.name))
        .collect())
}

/// Trägt die Namen aus der Projektliste ein. Was zu keinem Projekt der Liste
/// gehört, erscheint nicht: Dort ließe es sich nicht öffnen.
fn name(view: &mut View, projects: &[(PathBuf, String)]) {
    let known = |item: &mut Item| {
        let Some(path) = &item.project else {
            return true;
        };
        let found = week::home(projects, path).map(|i| &projects[i]);
        if let Some((root, name)) = found {
            item.project = Some(root.clone());
            item.project_name.clone_from(name);
        }
        found.is_some()
    };
    view.open.retain_mut(known);
    view.later.retain_mut(|later| known(&mut later.item));
}

fn collect(app: &AppHandle, inbox: &Inbox) -> Result<Vec<Item>, String> {
    let mut items = app.state::<Arc<super::link::SessionFeed>>().waiting();
    items.extend(super::journey::waiting(app));
    items.extend(app.state::<Arc<super::ciwatch::CiWatch>>().waiting(app));
    let reviews = app.state::<Arc<super::review::Reviews>>();
    for (path, _) in projects(app)? {
        // Ohne Git oder ohne Prüfungen gibt es nichts zu melden.
        if let Ok(store) = ReviewStore::open(&path) {
            let list = store.reviews();
            if !list.is_empty() {
                items.extend(sources::reviews(
                    &path,
                    &list,
                    reviews.known_open(&path).as_ref(),
                ));
            }
        }
        match super::talks::rounds(&path) {
            Ok(rounds) => items.extend(sources::talks(
                &path,
                &rounds,
                reviews.known_open(&path).as_ref(),
            )),
            Err(err) => fault("Gespräche in Pull Requests", err),
        }
    }
    // Ist der Stand des Wächters nicht lesbar, sollen die anderen Einträge bleiben.
    match super::uptime::waiting(app) {
        Ok(live) => items.extend(live),
        Err(err) => fault("Wächter für Produkte", err),
    }
    match super::suggest::open(app) {
        Ok(found) => items.extend(found.as_ref().map(sources::suggestion)),
        Err(err) => fault("Vorschlag für eine Automation", err),
    }
    match super::shield::waiting(app) {
        Ok(gaps) => items.extend(gaps),
        Err(err) => fault("Lücken in der Fassung im Netz", err),
    }
    items.extend(holds(app, inbox));
    items.extend(accounts(app, inbox));
    Ok(sources::one_cause(items))
}

/// Was die Bereiche über die Woche festgehalten haben. Was sich nicht lesen
/// lässt, fehlt im Überblick mit Ansage (ADR-0147).
fn look_back(app: &AppHandle, span: &Span) -> Sources {
    fn read<T>(result: Result<T, String>) -> Option<T> {
        result
            .inspect_err(|err| fault("Wochenüberblick unvollständig", err))
            .ok()
    }
    let usage = |since| {
        UsageLedger::new(&super::history::usage_file(app)?)
            .between(since, span.until, None)
            .map_err(|e| e.to_string())
    };
    Sources {
        usage: read(usage(Some(span.from))),
        known: usage(None).is_ok_and(|all| all.total.runs > 0),
        history: read(super::archive::everything(app)),
        products: read(super::journey::all(app)),
        releases: read(super::publish::all(app)),
        lead: read(super::lead::all(app)),
        automations: read(super::automation::all(app)),
        care: read(super::autopilot::load(app)),
    }
}

/// Projekte, in denen Hintergrundarbeit wirklich noch wartet.
fn holds(app: &AppHandle, inbox: &Inbox) -> Vec<Item> {
    let candidates: Vec<PathBuf> = lock(&inbox.held).iter().cloned().collect();
    let month = chrono::Local::now().format("%Y-%m").to_string();
    let mut items = Vec::new();
    let mut free = HashSet::new();
    for project in candidates {
        let before = items.len();
        if let Err(untrusted) = trust::check(&project) {
            items.push(sources::trust(&project, &untrusted.files, now()));
        }
        if let Err(stop) = budget(app, &project) {
            items.push(sources::budget(&project, &stop, &month, now()));
        }
        if items.len() == before {
            free.insert(project);
        }
    }
    lock(&inbox.held).retain(|p| !free.contains(p));
    items
}

/// Agenten, denen ihre Anmeldung die Arbeit ohne Aufsicht noch immer verwehrt.
fn accounts(app: &AppHandle, inbox: &Inbox) -> Vec<Item> {
    let candidates = lock(&inbox.barred).clone();
    let mut items = Vec::new();
    for (harness, project) in candidates {
        match super::logins::barred(app, harness, &project) {
            Ok(Some(no)) => items.push(sources::account(&no, now())),
            Ok(None) => {
                lock(&inbox.barred).remove(&(harness, project));
            }
            Err(err) => fault("Anmeldung eines Agenten nicht geprüft", err),
        }
    }
    items
}

fn budget(app: &AppHandle, project: &Path) -> Result<(), BudgetStop> {
    app.state::<Arc<devwerft_core::history::Books>>()
        .check(&super::history::project_of(project))
}

#[tauri::command]
pub fn inbox_view(inbox: State<'_, Arc<Inbox>>) -> View {
    lock(&inbox.view).clone()
}

/// Ändert den Stand und zeigt das Ergebnis sofort.
async fn act(
    app: AppHandle,
    work: impl FnOnce(&mut Memory, &View) -> Result<(), String> + Send + 'static,
) -> Result<View, String> {
    blocking(move || {
        let inbox = inbox(&app);
        let view = lock(&inbox.view).clone();
        store(&app)?.update(|memory| work(memory, &view))??;
        refresh(&app, &inbox)?;
        let view = lock(&inbox.view).clone();
        Ok::<_, String>(view)
    })
    .await
}

/// Schlummern bis `until` (Unix-Sekunden), `None` holt es zurück.
#[tauri::command]
pub async fn inbox_snooze(app: AppHandle, id: String, until: Option<i64>) -> Result<View, String> {
    act(app, move |memory, _| {
        memory.snooze(&id, until, now());
        Ok(())
    })
    .await
}

/// Abhaken. Ist der Eintrag schon weg, ist nichts zu tun.
#[tauri::command]
pub async fn inbox_dismiss(app: AppHandle, ids: Vec<String>) -> Result<View, String> {
    act(app, move |memory, view| {
        view.open
            .iter()
            .chain(view.later.iter().map(|l| &l.item))
            .filter(|i| ids.contains(&i.id))
            .try_for_each(|item| memory.dismiss(item))
    })
    .await
}

/// Der Wochenüberblick ist gelesen. Der nächste kommt am Montag.
#[tauri::command]
pub async fn inbox_week_read(app: AppHandle) -> Result<View, String> {
    act(app, move |memory, view| {
        if let Some(week) = &view.week {
            memory.read_week(week.span.monday);
        }
        Ok(())
    })
    .await
}

#[derive(Serialize)]
pub struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    has_token: bool,
    push_error: Option<String>,
}

fn settings_view(app: &AppHandle) -> Result<SettingsView, String> {
    let (settings, push_error) =
        store(app)?.update(|memory| (memory.settings.clone(), memory.push_error.clone()))?;
    // Ohne Adresse gibt es keinen Schlüssel, also auch keine Frage an den Schlüsselbund.
    let has_token = !settings.push.address.is_empty()
        && Keyring.get(TOKEN_KEY).is_ok_and(|token| token.is_some());
    Ok(SettingsView {
        settings,
        has_token,
        push_error,
    })
}

#[tauri::command]
pub async fn inbox_settings(app: AppHandle) -> Result<SettingsView, String> {
    blocking(move || settings_view(&app)).await
}

#[derive(Deserialize)]
pub struct NewSettings {
    desktop: bool,
    week: bool,
    repeats: bool,
    push: bool,
    address: String,
    /// `None` lässt den gespeicherten Schlüssel, leer entfernt ihn.
    token: Option<String>,
}

fn should_drop_token(old: &str, address: &str) -> bool {
    old.is_empty() || !push::same_server(old, address)
}

#[tauri::command]
pub async fn inbox_settings_save(
    app: AppHandle,
    settings: NewSettings,
) -> Result<SettingsView, String> {
    blocking(move || {
        let store = store(&app)?;
        let address = settings.address.trim();
        let address = if address.is_empty() && !settings.push {
            String::new()
        } else {
            push::check_address(address)?
        };
        let old = store.settings()?.push.address;
        let secret = |e: devwerft_core::forge::ForgeError| e.to_string();
        match settings.token.as_deref().map(str::trim) {
            Some("") => Keyring.delete(TOKEN_KEY).map_err(secret)?,
            Some(token) => Keyring.set(TOKEN_KEY, token).map_err(secret)?,
            // Der alte Schlüssel geht nie an einen anderen oder nach Verlust von inbox.json an einen neuen Server.
            None if should_drop_token(&old, &address) => {
                Keyring.delete(TOKEN_KEY).map_err(secret)?;
            }
            None => {}
        }
        store.update(|memory| {
            memory.settings.desktop = settings.desktop;
            memory.settings.week = settings.week;
            memory.settings.repeats = settings.repeats;
            memory.settings.push.enabled = settings.push;
            memory.settings.push.address = address;
            memory.push_error = None;
        })?;
        poke(&app);
        settings_view(&app)
    })
    .await
}

/// Schickt sofort einen Hinweis, damit der Mensch sieht, ob er ankommt.
#[tauri::command]
pub async fn inbox_push_test(app: AppHandle) -> Result<(), String> {
    blocking(move || send(&store(&app)?.settings()?)).await
}

/// Sprache der Oberfläche, für die Mitteilungen.
#[tauri::command]
pub async fn inbox_language(app: AppHandle, language: String) -> Result<(), String> {
    let language = if language == "en" { "en" } else { "de" };
    blocking(move || store(&app)?.update(|memory| memory.settings.language = language.into())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schluessel_wird_ohne_alte_adresse_oder_bei_serverwechsel_verworfen() {
        assert!(should_drop_token("", "https://ntfy.sh/thema"));
        assert!(should_drop_token("", ""));
        assert!(should_drop_token(
            "https://ntfy.sh/a",
            "https://anderer.example/b"
        ));
        assert!(!should_drop_token("https://ntfy.sh/a", "https://NTFY.sh/b"));
    }
}
