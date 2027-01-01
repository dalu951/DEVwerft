//! Kopien der Einträge vom eigenen Server (ADR-0165): einmal am Tag kommt die neueste
//! auf diesen Rechner, und von beiden Orten lässt sich eine zurückholen. Auf dem
//! Server ändert sich dabei nur beim Zurückholen etwas.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use devwerft_core::diagnostics::fault;
use devwerft_core::publish::{
    CopyKind, CopyNews, ServerCopies, ServerTarget, bring_back, copies, download, hand_back,
};
use devwerft_core::vault::{DATA, Vault, copy_to, now as look_at};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::history::now;
use super::own_server::access;
use super::publish::{Progress, PublishView, Publishing, Shift, all, changed, store, text, view};

/// Erst die Oberfläche hochkommen lassen.
const DELAY: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(5 * 60);
/// So lange gilt der letzte Blick auf den Server.
const FRESH: i64 = 20 * 60 * 60;
/// Nach einem Fehler, etwa ohne Internet, geht es nicht sofort weiter.
const RETRY: i64 = 60 * 60;

fn vaults(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(text)?;
    Ok(dir.join("produktdaten"))
}

fn vault(app: &AppHandle, project: &Path) -> Result<Vault, String> {
    Ok(Vault::of_server(&vaults(app)?, project))
}

/// Womit das Produkt auf einem Server ohne Einträge beginnt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Begin {
    Empty,
    /// Mit den Einträgen von diesem Rechner.
    Mine,
    /// Mit der neuesten Kopie vom bisherigen Server.
    Copy,
}

/// Was sich mitnehmen lässt. Fehlt beides, beginnt es leer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Luggage {
    /// Einträge auf diesem Rechner.
    pub mine: Option<u64>,
    pub copy: Option<LocalCopy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalCopy {
    pub at: i64,
    pub entries: Option<u64>,
}

impl Luggage {
    pub fn is_empty(&self) -> bool {
        self.mine.is_none() && self.copy.is_none()
    }

    fn of(project: &Path, vault: &Vault) -> Self {
        let copies = vault.list();
        let newest = copies.iter().max_by_key(|copy| copy.at);
        Self {
            mine: look_at(&project.join(DATA))
                .and_then(|found| found.entries)
                .filter(|entries| *entries > 0),
            copy: newest.map(|copy| LocalCopy {
                at: copy.at,
                entries: copy.entries,
            }),
        }
    }
}

pub(super) fn luggage(app: &AppHandle, project: &Path) -> Result<Luggage, String> {
    Ok(Luggage::of(project, &vault(app, project)?))
}

/// Legt bereit, was mitgeht: ein Ordner mit `data`, der danach wieder verschwindet.
pub(super) fn packed(
    app: &AppHandle,
    project: &Path,
    begin: Begin,
) -> Result<Option<tempfile::TempDir>, String> {
    let dir = tempfile::tempdir().map_err(text)?;
    let place = dir.path().join(DATA);
    match begin {
        Begin::Empty => return Ok(None),
        Begin::Mine => {
            if !copy_to(&project.join(DATA), &place).map_err(text)? {
                return Err("Auf diesem Rechner gibt es keine Einträge mehr zum Mitnehmen.".into());
            }
        }
        Begin::Copy => {
            let vault = vault(app, project)?;
            let copies = vault.list();
            let newest = copies.iter().max_by_key(|copy| copy.at);
            let id = newest.map(|copy| copy.id.clone()).unwrap_or_default();
            vault.lay_out(&id, &place).map_err(text)?;
        }
    }
    Ok(Some(dir))
}

/// Eine Kopie, wie sie die Oberfläche zeigt. Dieselbe an beiden Orten steht einmal da.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub at: i64,
    pub kind: CopyKind,
    pub entries: Option<u64>,
    pub bytes: u64,
    /// Kennung auf dem Server.
    pub there: Option<String>,
    /// Kennung auf diesem Rechner.
    pub here: Option<String>,
}

fn rows(found: &ServerCopies, local: &[devwerft_core::vault::Copy]) -> Vec<Row> {
    let mut rows: Vec<Row> = found
        .copies
        .iter()
        .map(|copy| Row {
            at: copy.at,
            kind: copy.kind,
            entries: copy.entries,
            bytes: copy.bytes,
            there: Some(copy.id.clone()),
            here: None,
        })
        .collect();
    for copy in local {
        let same = rows
            .iter_mut()
            .find(|row| row.kind == CopyKind::Daily && row.at == copy.at);
        match same {
            Some(row) => row.here = Some(copy.id.clone()),
            None => rows.push(Row {
                at: copy.at,
                kind: CopyKind::Daily,
                entries: copy.entries,
                bytes: copy.bytes,
                there: None,
                here: Some(copy.id.clone()),
            }),
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    rows
}

#[derive(Debug, Clone, Serialize)]
pub struct CopiesView {
    rows: Vec<Row>,
    /// Warum der Server gerade nichts sagt. Dann stehen nur die Kopien von hier da.
    unreachable: Option<String>,
}

/// Merkt sich, was der Server sagt, und holt die neueste Kopie, wenn sie hier fehlt.
fn collect(
    app: &AppHandle,
    project: &Path,
    target: &ServerTarget,
    password: &str,
    found: &ServerCopies,
) -> Result<(), String> {
    let store = store(app)?;
    let known = store.get(project).map_err(text)?;
    let only_there = known.is_none_or(|entry| entry.copies.only_there);
    let newest = found
        .copies
        .iter()
        .find(|copy| copy.kind == CopyKind::Daily);
    if let Some(copy) = newest.filter(|_| !only_there) {
        let vault = vault(app, project)?;
        if vault.list().iter().all(|local| local.at < copy.at) {
            let dir = tempfile::tempdir().map_err(text)?;
            download(target, password, &copy.id, dir.path()).map_err(text)?;
            let data = dir.path().join(DATA);
            // Was sich hier nicht lesen lässt, verdrängt keine gute Kopie.
            if look_at(&data).and_then(|seen| seen.entries).is_none() {
                return Err("Die Kopie vom Server ließ sich nicht lesen.".into());
            }
            vault.take_in(&data, copy.at).map_err(text)?;
        }
    }
    let news = CopyNews {
        only_there,
        checked_at: Some(now()),
        newest: newest.map(|copy| copy.at),
        trouble: found.trouble.as_ref().map(|trouble| trouble.text.clone()),
    };
    store
        .note_copies(project, |copies| {
            // Der Schalter kann inzwischen anders stehen.
            *copies = CopyNews {
                only_there: copies.only_there,
                ..news
            };
        })
        .map_err(text)?;
    changed(app, project);
    Ok(())
}

fn due(news: &CopyNews, tried: Option<i64>, now: i64) -> bool {
    let rested =
        |since: Option<i64>, pause| since.is_none_or(|at| !(0..pause).contains(&(now - at)));
    rested(news.checked_at, FRESH) && rested(tried, RETRY)
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut tried: HashMap<PathBuf, i64> = HashMap::new();
        // Mit abgelehntem Zugang noch einmal anzuklopfen, sperrt womöglich diesen Rechner
        // aus. Erst ein anderer Zugang ist einen Versuch wert.
        let mut refused: HashMap<PathBuf, (ServerTarget, String)> = HashMap::new();
        std::thread::sleep(DELAY);
        loop {
            for entry in all(&app).unwrap_or_default() {
                let project = entry.project;
                let last = tried.get(&project).copied();
                if !entry.online
                    || !due(&entry.copies, last, now())
                    || app.state::<Publishing>().busy_with(&project)
                {
                    continue;
                }
                // Andere Ziele haben keinen Server. Ohne Internet oder Zugang klappt es
                // später, die Karte sagt, von wann der letzte Blick ist.
                let Ok((target, password)) = access(&app, &project) else {
                    continue;
                };
                if refused
                    .get(&project)
                    .is_some_and(|(to, with)| *to == target && *with == password)
                {
                    continue;
                }
                tried.insert(project.clone(), now());
                let done = match copies(&target, &password) {
                    Ok(found) => collect(&app, &project, &target, &password, &found),
                    Err(err) => {
                        let why = text(&err);
                        if err.is_refusal() {
                            refused.insert(project, (target, password));
                        }
                        Err(why)
                    }
                };
                if let Err(err) = done {
                    fault("Kopien vom Server", err);
                }
            }
            std::thread::sleep(TICK);
        }
    });
}

/// Alle Kopien, vom Server und von hier. Fehlt hier die neueste, kommt sie danach
/// im Hintergrund.
#[tauri::command]
pub async fn server_copies(app: AppHandle, project: PathBuf) -> Result<CopiesView, String> {
    blocking(move || {
        let answer = access(&app, &project).and_then(|(target, password)| {
            let found = copies(&target, &password).map_err(text)?;
            Ok((target, password, found))
        });
        let local = vault(&app, &project)?.list();
        Ok::<_, String>(match answer {
            Ok((target, password, found)) => {
                let view = CopiesView {
                    rows: rows(&found, &local),
                    unreachable: None,
                };
                std::thread::spawn(move || {
                    if let Err(err) = collect(&app, &project, &target, &password, &found) {
                        fault("Kopien vom Server", err);
                    }
                });
                view
            }
            Err(err) => CopiesView {
                rows: rows(&ServerCopies::default(), &local),
                unreachable: Some(err),
            },
        })
    })
    .await
}

/// Holt eine Kopie zurück, vom Server (`there`) oder von diesem Rechner. Den jetzigen
/// Stand hebt der Server vorher auf.
#[tauri::command]
pub async fn server_copy_restore(
    app: AppHandle,
    project: PathBuf,
    id: String,
    there: bool,
) -> Result<PublishView, String> {
    blocking(move || {
        {
            let _shift = Shift::begin(&app, &project, Progress::Restoring)?;
            let (target, password) = access(&app, &project)?;
            if there {
                bring_back(&target, &password, &id).map_err(text)?;
            } else {
                let dir = tempfile::tempdir().map_err(text)?;
                vault(&app, &project)?
                    .lay_out(&id, &dir.path().join(DATA))
                    .map_err(text)?;
                hand_back(&target, &password, dir.path()).map_err(text)?;
            }
        }
        view(&app, &project)
    })
    .await
}

/// Ob Kopien auch auf diesem Rechner liegen sollen. Vorhandene bleiben zunächst.
#[tauri::command]
pub async fn server_copies_here(
    app: AppHandle,
    project: PathBuf,
    on: bool,
) -> Result<PublishView, String> {
    blocking(move || {
        store(&app)?
            .note_copies(&project, |copies| copies.only_there = !on)
            .map_err(text)?;
        view(&app, &project)
    })
    .await
}

/// Löscht die Kopien auf diesem Rechner. Die auf dem Server bleiben.
#[tauri::command]
pub async fn server_copies_clear(app: AppHandle, project: PathBuf) -> Result<(), String> {
    blocking(move || vault(&app, &project)?.clear().map_err(text)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::publish::ServerCopy;
    use devwerft_core::vault::Copy;

    fn local(id: &str, at: i64) -> Copy {
        Copy {
            id: id.into(),
            at,
            digest: String::new(),
            bytes: 5,
            entries: Some(2),
            migrations: None,
            held: false,
        }
    }

    #[test]
    fn dieselbe_kopie_an_beiden_orten_steht_einmal_da() {
        let there = |id: &str, at, kind| ServerCopy {
            id: id.into(),
            at,
            kind,
            bytes: 5,
            entries: Some(2),
        };
        let found = ServerCopies {
            copies: vec![
                there("2", 200, CopyKind::Before),
                there("1", 100, CopyKind::Daily),
            ],
            trouble: None,
        };
        let all = rows(&found, &[local("9", 100), local("8", 50), local("7", 200)]);
        let brief: Vec<_> = all
            .iter()
            .map(|r| (r.at, r.there.as_deref(), r.here.as_deref()))
            .collect();
        assert_eq!(
            brief,
            [
                (200, Some("2"), None),
                (200, None, Some("7")),
                (100, Some("1"), Some("9")),
                (50, None, Some("8")),
            ]
        );
    }

    #[test]
    fn einmal_am_tag_und_nach_einem_fehler_nicht_sofort() {
        let news = |checked_at| CopyNews {
            checked_at,
            ..CopyNews::default()
        };
        let now = 1_000_000;
        assert!(due(&news(None), None, now));
        assert!(!due(&news(Some(now - 60)), None, now));
        assert!(due(&news(Some(now - FRESH)), None, now));
        assert!(!due(&news(None), Some(now - 60), now));
        assert!(due(&news(None), Some(now - RETRY), now));
        // Eine zurückgestellte Uhr hält nichts für immer auf.
        assert!(due(&news(Some(now + 60)), None, now));
    }

    #[test]
    fn zum_mitnehmen_gibt_es_nur_was_da_ist() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("p");
        std::fs::create_dir_all(project.join(DATA)).unwrap();
        let vault = Vault::of_server(&dir.path().join("kopien"), &project);
        assert!(Luggage::of(&project, &vault).is_empty());
        std::fs::write(project.join(DATA).join("notiz"), "x").unwrap();
        for at in [70, 60] {
            std::fs::write(project.join(DATA).join("notiz"), at.to_string()).unwrap();
            vault.take_in(&project.join(DATA), at).unwrap().unwrap();
        }
        let found = Luggage::of(&project, &vault);
        assert_eq!((found.mine, found.copy.unwrap().at), (None, 70));
    }
}
