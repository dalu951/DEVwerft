//! Sicherheitslücken in der Fassung, die online steht (ADR-0162): sieht im
//! Hintergrund nach, treibt die Pflege an und veröffentlicht die Korrektur nur
//! dann ohne Nachfrage, wenn der Mensch das für dieses Produkt eingeschaltet hat.
//! Die Regeln stehen in `devwerft_core::publish::shield`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use devwerft_core::diagnostics::fault;
use devwerft_core::forge::UreqClient;
use devwerft_core::inbox::{Item, sources};
use devwerft_core::journey::Journey;
use devwerft_core::project::Block;
use devwerft_core::publish::shield::{
    Hold, Refused, Shield, ShieldStore, Standing, Subject, compare, subject,
};
use devwerft_core::publish::{Outcome, Target};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::history::now;
use super::publish::Publishing;

const CHANGED: &str = "shield-changed";
/// Erst die Oberfläche hochkommen lassen.
const DELAY: Duration = Duration::from_secs(25);
const TICK: Duration = Duration::from_secs(60);
const NAME: &str = "Lücken in der Fassung im Netz";

fn store(app: &AppHandle) -> Result<ShieldStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| ShieldStore::new(&dir.join("luecken.json")))
        .map_err(|e| e.to_string())
}

/// Ein Produkt, von dem eine Fassung online steht.
struct Case {
    journey: Journey,
    shield: Shield,
    subject: Subject,
    /// Läuft auf dem eigenen Server. Dorthin geht nichts ohne den Menschen.
    server: bool,
    /// DEVwerft bringt es auf Knopfdruck dorthin (ADR-0163).
    direct: bool,
    /// Eine Fassung, die online schon einmal nicht lief.
    setback: Option<String>,
    host: String,
}

impl Case {
    /// `None`, wenn nichts online steht, wovon DEVwerft weiß.
    fn load(app: &AppHandle, project: &Path) -> Result<Option<Self>, String> {
        if !super::journey::exists(app, project) {
            return Ok(None);
        }
        let shield = store(app)?.get(project)?;
        let entry = super::publish::store(app)?
            .get(project)
            .map_err(|e| e.to_string())?;
        let published = entry
            .as_ref()
            .filter(|e| e.online)
            .and_then(|e| Some((e.releases.first()?.commit.clone(), e.url.clone()?)));
        let direct = published.is_some();
        let server = match &entry {
            Some(entry) if direct => matches!(entry.target, Target::Server(_)),
            _ => Block::of(project).is_some(),
        };
        let shown = match published {
            Some(found) => Some(found),
            // Ob das Paket auf dem Server läuft, verrät erst die eingetragene Adresse.
            None if server => shield
                .handed
                .clone()
                .zip(super::uptime::own_address(app, project)?),
            None => None,
        };
        let Some((commit, url)) = shown else {
            return Ok(None);
        };
        let journey = super::journey::known(app, project)?;
        Ok(Some(Self {
            subject: subject(&journey, &commit),
            journey,
            shield,
            server,
            direct,
            setback: entry.and_then(|e| e.setback).map(|s| s.commit),
            host: devwerft_core::uptime::host(&url),
        }))
    }

    fn standing(&self) -> Standing {
        self.shield.standing_of(&self.subject)
    }

    fn hold(&self) -> Option<Hold> {
        self.shield.hold(&self.journey, self.setback.as_deref())
    }

    /// Geht die bereite Fassung ohne den Menschen online, wenn auch später?
    fn goes_alone(&self, app: &AppHandle) -> bool {
        self.shield.alone && !self.server && !super::autopilot::paused(app) && self.hold().is_none()
    }
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(DELAY);
        loop {
            if let Err(err) = round(&app) {
                fault(NAME, err);
            }
            std::thread::sleep(TICK);
        }
    });
}

fn round(app: &AppHandle) -> Result<(), String> {
    for project in super::uptime::projects(app)? {
        // Ein Produkt mit Schwierigkeiten hält die anderen nicht auf.
        if let Err(err) = tend(app, &project) {
            fault(NAME, err);
        }
    }
    Ok(())
}

fn tend(app: &AppHandle, project: &Path) -> Result<(), String> {
    let Some(case) = Case::load(app, project)? else {
        return Ok(());
    };
    if app.state::<Publishing>().busy_with(project) {
        // Gleich steht womöglich etwas anderes online.
        return Ok(());
    }
    if case.shield.is_due(&case.subject, now()) {
        check(app, project, &case)?;
    }
    correct(app, project)
}

/// Vergleicht und merkt sich das Ergebnis. Gefragt wird ohne Sperre.
fn check(app: &AppHandle, project: &Path, case: &Case) -> Result<(), String> {
    let found = compare(project, &case.subject, &UreqClient::default());
    let missed = found.as_ref().err().map(ToString::to_string);
    let hurry = store(app)?.update(project, |shield| match found {
        Ok(found) => shield.learn(found, now()),
        Err(_) => {
            shield.miss(now());
            false
        }
    })?;
    if hurry {
        super::journey::hasten_care(app, project)?;
    }
    changed(app, project);
    missed.map_or(Ok(()), Err)
}

/// Veröffentlicht eine Korrektur ohne Nachfrage, wenn alles dafür spricht.
fn correct(app: &AppHandle, project: &Path) -> Result<(), String> {
    let Some(case) = Case::load(app, project)? else {
        return Ok(());
    };
    let Standing::Ready { commit, .. } = case.standing() else {
        return Ok(());
    };
    if !case.goes_alone(app)
        || !case.journey.on_duty(now())
        || super::journey::at_work(app, project)
        || app.state::<Publishing>().engaged(project)
    {
        return Ok(());
    }
    // Bis zur Übertragung vergehen Minuten, in denen der Mensch es sich anders
    // überlegen oder selbst etwas veröffentlichen kann.
    let still = || {
        Case::load(app, project).is_ok_and(|now| {
            now.is_some_and(|now| now.subject == case.subject && now.goes_alone(app))
        })
    };
    let refused = match super::publish::correct(app, project, &commit, still) {
        Ok(None) => return Ok(()),
        Ok(Some(Outcome::Setback)) => Some(Refused::Setback),
        Ok(Some(_)) => None,
        Err(refused) => Some(refused),
    };
    match refused {
        None => {
            let item = sources::gap_closed(project, &case.host, now());
            super::inbox::finished(app, item);
        }
        Some(refused) => {
            store(app)?.update(project, |shield| shield.refuse(&commit, refused))?;
            // Blieb die neue Fassung trotz Fehler online, fragt sonst niemand mehr nach.
            if Case::load(app, project)?.is_some_and(|now| now.subject.shown == commit) {
                super::inbox::finished(app, sources::gap_shaky(project, &case.host, now()));
            }
        }
    }
    changed(app, project);
    Ok(())
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
    super::inbox::poke(app);
}

/// Dieser Stand ging als Paket für den eigenen Server hinaus.
pub(super) fn handed(app: &AppHandle, project: &Path, commit: &str) {
    note(app, project, |shield| shield.handed = Some(commit.into()));
}

/// Das Ziel ist vergessen, damit auch das Ja zum Veröffentlichen ohne Nachfrage.
pub(super) fn forget(app: &AppHandle, project: &Path) {
    note(app, project, |shield| shield.set_alone(false));
}

fn note(app: &AppHandle, project: &Path, work: impl FnOnce(&mut Shield)) {
    if let Err(err) = store(app).and_then(|s| s.update(project, work)) {
        fault(NAME, err);
    }
    changed(app, project);
}

/// Lücken, die den Menschen brauchen, für den Posteingang.
pub fn waiting(app: &AppHandle) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    for project in super::uptime::projects(app)? {
        match Case::load(app, &project) {
            Ok(Some(case)) => items.extend(sources::gaps(
                &project,
                &case.host,
                &case.standing(),
                case.goes_alone(app),
                case.shield.since,
            )),
            Ok(None) => {}
            Err(err) => fault(NAME, err),
        }
    }
    Ok(items)
}

/// Alles, was die Oberfläche zeigt.
#[derive(Debug, Clone, Serialize)]
pub struct ShieldView {
    #[serde(flatten)]
    standing: Standing,
    server: bool,
    direct: bool,
    /// Sicherheitskorrekturen ohne Nachfrage veröffentlichen.
    alone: bool,
    /// Warum DEVwerft trotzdem fragt.
    hold: Option<Hold>,
    checked_at: Option<i64>,
    /// Zuletzt kam keine Auskunft.
    missed: bool,
    /// Kümmert sich die Pflege von selbst um eine Korrektur?
    cares: bool,
    /// Am Produkt wird gerade gearbeitet.
    working: bool,
}

fn view(app: &AppHandle, project: &Path) -> Result<Option<ShieldView>, String> {
    let Some(case) = Case::load(app, project)? else {
        return Ok(None);
    };
    let standing = case.standing();
    let ready = matches!(standing, Standing::Ready { .. });
    Ok(Some(ShieldView {
        hold: (ready && case.shield.alone && !case.server)
            .then(|| case.hold())
            .flatten(),
        standing,
        server: case.server,
        direct: case.direct,
        alone: case.shield.alone,
        checked_at: case.shield.checked_at,
        missed: case.shield.missed,
        cares: super::journey::cares_alone(app, &case.journey),
        working: super::journey::at_work(app, project),
    }))
}

/// `None`, solange nichts online steht.
#[tauri::command]
pub async fn shield_get(app: AppHandle, project: PathBuf) -> Result<Option<ShieldView>, String> {
    blocking(move || view(&app, &project)).await
}

/// Sieht sofort nach.
#[tauri::command]
pub async fn shield_check(app: AppHandle, project: PathBuf) -> Result<Option<ShieldView>, String> {
    blocking(move || {
        if let Some(case) = Case::load(&app, &project)? {
            check(&app, &project, &case)?;
        }
        view(&app, &project)
    })
    .await
}

/// Baut die reparierten Bausteine gleich ein und prüft das Produkt.
#[tauri::command]
pub async fn shield_mend(app: AppHandle, project: PathBuf) -> Result<Option<ShieldView>, String> {
    blocking(move || {
        super::journey::care_now(&app, &project)?;
        view(&app, &project)
    })
    .await
}

/// Ob Sicherheitskorrekturen künftig ohne Nachfrage online gehen.
#[tauri::command]
pub async fn shield_alone(
    app: AppHandle,
    project: PathBuf,
    alone: bool,
) -> Result<Option<ShieldView>, String> {
    blocking(move || {
        if alone && Case::load(&app, &project)?.is_none_or(|case| case.server) {
            return Err("Das geht nur, wenn DEVwerft dein Produkt selbst online stellt.".into());
        }
        store(&app)?.update(&project, |shield| shield.set_alone(alone))?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}
