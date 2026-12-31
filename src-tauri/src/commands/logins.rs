//! Konten und Abo-Regeln je Agent (ADR-0081). Was erlaubt ist, entscheidet
//! `devwerft_core::logins`. Hier geht nur die Art der Anmeldung über die Grenze,
//! nie ein Schlüssel.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use devwerft_core::ecc::SystemRunner;
use devwerft_core::harness::{self, HarnessKind};
use devwerft_core::logins::{
    Barred, Login, Look, Rule, Watch, claude_status, detours, own_model as own_model_set, route,
    rule_for, standing,
};
use devwerft_core::models::{ModelSettings, ModelStore};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;

/// Sieht auf diesem Rechner nach, mit der Umgebung, die auch der Agent erbt.
pub fn look<T>(
    app: &AppHandle,
    project: Option<&Path>,
    work: impl FnOnce(&Look<'_>) -> T,
) -> Result<T, String> {
    // Unter Windows richten sich die Agenten nach USERPROFILE, Tauri nicht.
    let home = match std::env::home_dir() {
        Some(home) => home,
        None => app.path().home_dir().map_err(|e| e.to_string())?,
    };
    Ok(work(&Look {
        home: &home,
        project,
        env: &|name| std::env::var(name).ok(),
    }))
}

fn settings(app: &AppHandle) -> Result<ModelSettings, String> {
    ModelStore::new(&super::models::models_file(app)?, &Keyring)
        .load()
        .map_err(|e| e.to_string())
}

/// Darf der Agent dort ohne den Menschen arbeiten?
pub fn barred(
    app: &AppHandle,
    harness: HarnessKind,
    project: &Path,
) -> Result<Option<Barred>, String> {
    let settings = settings(app)?;
    look(app, Some(project), |look| {
        route(&settings, harness, Watch::Alone, look).err()
    })
}

/// Für alles, was von selbst starten will, noch vor der Vorbereitung. Ein Nein
/// steht danach auch im Posteingang.
pub fn permit(app: &AppHandle, harness: HarnessKind, project: &Path) -> Result<(), String> {
    match barred(app, harness, project)? {
        None => Ok(()),
        Some(no) => {
            super::inbox::barred(app, harness, project);
            Err(no.to_string())
        }
    }
}

/// Konto und Regel eines Agenten.
#[derive(Debug, Serialize)]
pub struct Standing {
    kind: HarnessKind,
    login: Login,
    #[serde(flatten)]
    rule: Rule,
    /// Erlaubt der Anbieter damit Läufe ohne Aufsicht?
    alone: bool,
    /// Name des Modells, das dann einspringt.
    instead: Option<String>,
    /// Modelle, die dafür in Frage kommen.
    choices: Vec<Choice>,
}

#[derive(Debug, Serialize)]
struct Choice {
    id: String,
    name: String,
}

/// Konten der installierten Agenten, im Projekt oder allgemein.
#[tauri::command]
pub async fn logins_view(
    app: AppHandle,
    project: Option<PathBuf>,
) -> Result<Vec<Standing>, String> {
    blocking(move || {
        let settings = settings(&app)?;
        let agents = harness::detect(&SystemRunner)
            .into_iter()
            .filter(|h| h.installed)
            .map(|h| h.kind);
        look(&app, project.as_deref(), |look| {
            agents.map(|kind| view(&settings, kind, look)).collect()
        })
    })
    .await
}

/// Ob ein Agent hier von selbst starten würde, für Hinweise an Ort und Stelle.
#[derive(Debug, Serialize)]
pub struct Alone {
    /// Konto und Regel, wenn er es nicht darf.
    barred: Option<Reason>,
    /// Name des Modells, das einspringt.
    instead: Option<String>,
}

#[derive(Debug, Serialize)]
struct Reason {
    login: Login,
    #[serde(flatten)]
    rule: Rule,
}

#[tauri::command]
pub async fn logins_alone(
    app: AppHandle,
    harness: HarnessKind,
    project: PathBuf,
) -> Result<Alone, String> {
    blocking(move || {
        let settings = settings(&app)?;
        look(&app, Some(&project), |look| {
            match route(&settings, harness, Watch::Alone, look) {
                Err(no) => Alone {
                    barred: Some(Reason {
                        login: no.login,
                        rule: no.rule,
                    }),
                    instead: None,
                },
                Ok(id) => Alone {
                    barred: None,
                    instead: instead(&settings, harness, id),
                },
            }
        })
    })
    .await
}

/// Name des Profils `id`, wenn es nur für Läufe ohne Aufsicht einspringt.
fn instead(settings: &ModelSettings, kind: HarnessKind, id: Option<String>) -> Option<String> {
    let id = id.filter(|id| settings.use_for.get(&kind) != Some(id))?;
    let profile = settings.profiles.iter().find(|p| p.id == id)?;
    Some(profile.name.clone())
}

fn view(settings: &ModelSettings, kind: HarnessKind, look: &Look<'_>) -> Standing {
    let (login, rule) = usual(settings, kind, look, asked);
    let alone = rule.alone();
    Standing {
        kind,
        login,
        alone,
        instead: route(settings, kind, Watch::Alone, look)
            .ok()
            .and_then(|id| instead(settings, kind, id)),
        choices: detours(settings, kind, look)
            .into_iter()
            .map(|p| Choice {
                id: p.id.clone(),
                name: p.name.clone(),
            })
            .collect(),
        rule,
    }
}

/// Womit der Agent gewöhnlich arbeitet. `asked` fragt Claude Code selbst.
fn usual(
    settings: &ModelSettings,
    kind: HarnessKind,
    look: &Look<'_>,
    asked: impl FnOnce() -> Login,
) -> (Login, Rule) {
    let find = |id: &String| settings.profiles.iter().find(|p| &p.id == id);
    let profile = settings.use_for.get(&kind).and_then(find);
    let (login, rule) = standing(kind, profile, look);
    if kind != HarnessKind::Claude || login != Login::Unknown {
        return (login, rule);
    }
    // Auf dem Mac liegt die Anmeldung im Schlüsselbund, den nur Claude Code
    // selbst öffnen soll.
    let login = asked();
    (login, rule_for(kind, login))
}

/// Die Anmeldung für eine Schätzung. Claude Code wird dafür höchstens einmal je
/// Minute gefragt, denn die Ansicht lädt oft neu.
pub fn login(app: &AppHandle, kind: HarnessKind, project: &Path) -> Result<Login, String> {
    static LAST: Mutex<Option<(Instant, Login)>> = Mutex::new(None);
    let settings = settings(app)?;
    let remembered = || {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        match *last {
            Some((at, login)) if at.elapsed() < Duration::from_secs(60) => login,
            _ => {
                let login = asked();
                *last = Some((Instant::now(), login));
                login
            }
        }
    };
    look(app, Some(project), |look| {
        usual(&settings, kind, look, remembered).0
    })
}

/// Hat der Mensch dem Agenten außerhalb von DEVwerft ein Modell vorgegeben?
pub fn own_model(app: &AppHandle, kind: HarnessKind, project: &Path) -> Result<bool, String> {
    look(app, Some(project), |look| own_model_set(kind, look))
}

fn asked() -> Login {
    use devwerft_core::ecc::CommandRunner;
    SystemRunner
        .run(HarnessKind::Claude.program(), &["auth", "status"])
        .map_or(Login::Unknown, |out| claude_status(&out.stdout))
}
