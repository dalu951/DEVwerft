//! Wie viel Platz DEVwerft belegt und was davon entbehrlich ist (ADR-0148).
//!
//! Gemessen wird nur, was die App selbst angelegt hat, nie der Projektordner.
//! Von selbst verschwinden höchstens alte Pakete in ruhenden Arbeitskopien
//! ([`Copies::tidy`]), alles andere erst nach einem Klick.

mod disk;

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::copies::Copies;
use crate::git::Repo;
use crate::models::local::free_space;
use crate::storage::{with_path_lock, write_atomic};
use crate::vault::Vault;
pub(crate) use disk::{children, discard, is_dir, is_real_dir_under, size, sweep};

/// Darunter wird es eng: Ein Bau mit Paketen, Tests und Browser füllt leicht
/// einige Gigabyte, und eine volle Systemplatte macht den Rechner unbrauchbar.
pub const TIGHT: u64 = 5_000_000_000;

const DAY: u64 = 24 * 60 * 60;
/// So lange muss eine Arbeitskopie ruhen, bis ihre Pakete von selbst gehen.
const RESTS: Duration = Duration::from_secs(14 * DAY);
/// Ebenso, wenn der Platz knapp ist.
const RESTS_WHEN_TIGHT: Duration = Duration::from_secs(2 * DAY);

/// Zwischenspeicher, die `sandbox` Agenten gibt. Selbst installierte Programme
/// (`go-bin`, `cargo/bin`) gehören nicht dazu.
const CACHES: [&str; 15] = [
    "xdg",
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "pip",
    "uv",
    "cargo/registry",
    "cargo/git",
    "go-build",
    "go-mod",
    "go/pkg",
    "gradle",
    "nuget",
];

/// Freier Platz dort, wo gebaut wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Room {
    pub free: u64,
    pub tight: bool,
}

impl Room {
    /// Das vollste der Laufwerke, auf denen `places` liegen. `None`, wenn sich
    /// keines befragen lässt.
    pub fn at(places: &[&Path]) -> Option<Self> {
        let free = places.iter().filter_map(|place| free_space(place)).min()?;
        Some(Self::of(free))
    }

    fn of(free: u64) -> Self {
        Self {
            free,
            tight: free < TIGHT,
        }
    }

    /// Wie lange eine Arbeitskopie ruhen muss, bis ihre Pakete von selbst gehen.
    pub fn patience(&self) -> Duration {
        if self.tight { RESTS_WHEN_TIGHT } else { RESTS }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Arbeitskopien paralleler Agenten.
    Copies,
    /// Kopien der Einträge aus Produkten.
    ProductData,
    /// Stände der Projekte im eigenen Sicherungsordner.
    Backups,
    /// Lokale Modelle samt Laufzeit.
    Models,
    /// Spracherkennung zum Diktieren.
    Speech,
    /// Selbst installiertes Git, Node.js und Agenten.
    Tools,
    /// Nachgeladener Browser für den Probelauf.
    Browser,
    /// Paket-Zwischenspeicher der Agenten.
    AgentCache,
    /// Verlauf, Stände der Sitzungen und Anhänge.
    History,
    /// Einstellungen, Protokolle und alles Übrige.
    Other,
}

/// Der Anteil eines Projekts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    pub name: String,
    pub project: PathBuf,
    pub bytes: u64,
    /// Was sich davon jetzt löschen lässt.
    pub spare: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Area {
    pub kind: Kind,
    pub bytes: u64,
    pub spare: u64,
    /// Nur bei Arbeitskopien und Produktdaten, das größte zuerst.
    pub parts: Vec<Part>,
}

/// Die Ordner der App.
#[derive(Debug, Clone)]
pub struct Places {
    pub data: PathBuf,
    pub local: PathBuf,
    pub cache: PathBuf,
    /// Siehe `toolbox::Places`.
    pub tools: PathBuf,
}

/// Löst nur den Ordner darüber auf. Ist `path` selbst ein Verweis, bleibt er es
/// und zählt nicht mit, was dahinter liegt.
fn settled(path: &Path) -> PathBuf {
    let parent = path.parent().and_then(|dir| dunce::canonicalize(dir).ok());
    match parent.zip(path.file_name()) {
        Some((parent, name)) => parent.join(name),
        None => path.to_path_buf(),
    }
}

/// Zählt jede Datei nur einmal, auch wenn Bereiche ineinander liegen.
#[derive(Default)]
struct Meter {
    seen: HashSet<(u64, u64)>,
    counted: Vec<PathBuf>,
}

impl Meter {
    fn of(&mut self, path: &Path) -> u64 {
        let path = settled(path);
        let bytes = size(&path, &self.counted, &mut self.seen);
        self.counted.push(path);
        bytes
    }
}

impl Places {
    fn vaults(&self) -> PathBuf {
        self.data.join("produktdaten")
    }

    /// Vom Rechner und vom eigenen Server.
    fn vaults_of(&self, project: &Path) -> [Vault; 2] {
        let folder = self.vaults();
        [
            Vault::new(&folder, project),
            Vault::of_server(&folder, project),
        ]
    }

    fn browser(&self) -> PathBuf {
        self.local.join("browser")
    }

    fn caches(&self) -> Vec<PathBuf> {
        let folder = self.data.join("agenten-cache");
        CACHES
            .iter()
            .map(|name| folder.join(name))
            .filter(|path| is_real_dir_under(&self.data, path))
            .collect()
    }

    /// Misst alle Bereiche. In Kopien, für die `busy` gilt, arbeitet gerade
    /// jemand, dort ist nichts entbehrlich.
    pub fn survey(
        &self,
        copies: &Copies,
        projects: &[(String, PathBuf)],
        busy: &dyn Fn(&Path) -> bool,
    ) -> Vec<Area> {
        let mut meter = Meter::default();
        let mut areas = vec![
            self.copies(copies, projects, busy, &mut meter),
            self.product_data(projects, &mut meter),
        ];
        let (data, local) = (&self.data, &self.local);
        let mut add = |kind, folders: &[PathBuf], disposable: bool| {
            let bytes = folders.iter().map(|folder| meter.of(folder)).sum();
            areas.push(Area {
                kind,
                bytes,
                spare: if disposable { bytes } else { 0 },
                parts: Vec::new(),
            });
        };
        add(Kind::Backups, &[data.join("sicherungen")], false);
        add(Kind::Models, &[local.join("lokale-modelle")], false);
        add(Kind::Speech, &[local.join("speech")], false);
        add(Kind::Tools, std::slice::from_ref(&self.tools), false);
        add(Kind::Browser, &[self.browser()], true);
        add(Kind::AgentCache, &self.caches(), true);
        let history = [
            "history",
            "parallel",
            "papierkorb",
            "sitzungsstaende",
            "anhaenge",
        ];
        let mut history: Vec<PathBuf> = history.iter().map(|name| data.join(name)).collect();
        history.push(self.cache.join("verlauf.sqlite"));
        add(Kind::History, &history, false);
        let rest = [data.clone(), local.clone(), self.cache.clone()];
        add(Kind::Other, &rest, false);
        areas.retain(|area| area.bytes > 0);
        areas.sort_by_key(|area| std::cmp::Reverse(area.bytes));
        areas
    }

    fn copies(
        &self,
        copies: &Copies,
        projects: &[(String, PathBuf)],
        busy: &dyn Fn(&Path) -> bool,
        meter: &mut Meter,
    ) -> Area {
        let mut parts = Vec::new();
        for (name, project) in projects {
            let Ok(repo) = Repo::open(project) else {
                continue;
            };
            let measured = copies.space(&repo).unwrap_or_default();
            let (mut bytes, mut spare) = (0, 0);
            for copy in measured {
                bytes += copy.total;
                if !busy(&copy.path) {
                    spare += copy.rebuildable;
                }
                // Erst jetzt, sonst zählte die Kopie gar nicht.
                meter.counted.push(settled(&copy.path));
            }
            parts.push(Part {
                name: name.clone(),
                project: project.clone(),
                bytes,
                spare,
            });
        }
        area(Kind::Copies, None, parts)
    }

    fn product_data(&self, projects: &[(String, PathBuf)], meter: &mut Meter) -> Area {
        let mut parts = Vec::new();
        for (name, project) in projects {
            let vaults = self.vaults_of(project);
            parts.push(Part {
                name: name.clone(),
                project: project.clone(),
                bytes: vaults.iter().map(|vault| meter.of(vault.folder())).sum(),
                spare: vaults
                    .iter()
                    .flat_map(Vault::spare)
                    .map(|copy| copy.bytes)
                    .sum(),
            });
        }
        // Auch Kopien von Projekten, die nicht mehr in der Liste stehen.
        let others = meter.of(&self.vaults());
        area(Kind::ProductData, Some(others), parts)
    }

    /// Löscht den nachgeladenen Browser. Der nächste Probelauf bietet ihn wieder an.
    pub fn drop_browser(&self) -> io::Result<()> {
        sweep(&self.local);
        discard(&[self.browser()], &self.local)
    }

    /// Leert die Paket-Zwischenspeicher der Agenten. Nur aufrufen, wenn keiner
    /// arbeitet.
    pub fn drop_caches(&self) -> io::Result<()> {
        sweep(&self.data);
        discard(&self.caches(), &self.data)
    }

    /// Löscht ältere Kopien der Einträge dieser Projekte, siehe [`Vault::thin`].
    pub fn thin_product_data(&self, projects: &[PathBuf]) -> Result<(), crate::vault::VaultError> {
        projects
            .iter()
            .flat_map(|project| self.vaults_of(project))
            .try_for_each(|vault| vault.thin().map(|_| ()))
    }
}

fn area(kind: Kind, others: Option<u64>, mut parts: Vec<Part>) -> Area {
    parts.retain(|part| part.bytes > 0);
    parts.sort_by_key(|part| std::cmp::Reverse(part.bytes));
    Area {
        kind,
        bytes: parts.iter().map(|part| part.bytes).sum::<u64>() + others.unwrap_or(0),
        spare: parts.iter().map(|part| part.spare).sum(),
        parts,
    }
}

/// Was zuletzt von selbst gelöscht wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidied {
    /// Unix-Zeit in Sekunden.
    pub at: i64,
    pub freed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Alte Pakete in ruhenden Arbeitskopien von selbst löschen.
    pub auto: bool,
    pub last: Option<Tidied>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto: true,
            last: None,
        }
    }
}

pub struct SpaceStore {
    file: PathBuf,
}

impl SpaceStore {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    /// Lässt sich die Datei nicht lesen, löscht DEVwerft lieber nichts von selbst.
    pub fn load(&self) -> Settings {
        crate::damaged::read(&self.file).unwrap_or(Settings {
            auto: false,
            last: None,
        })
    }

    pub fn change(&self, edit: impl FnOnce(&mut Settings)) -> io::Result<()> {
        with_path_lock(&self.file, || {
            let mut settings: Settings = crate::damaged::read(&self.file)?;
            edit(&mut settings);
            let json = serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?;
            write_atomic(&self.file, &json)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unter_der_grenze_ist_es_eng_und_die_geduld_kuerzer() {
        assert!(Room::of(TIGHT - 1).tight && !Room::of(TIGHT).tight);
        assert!(Room::of(0).patience() < Room::of(TIGHT).patience());
        let dir = tempfile::tempdir().unwrap();
        assert!(Room::at(&[&dir.path().join("fehlt")]).unwrap().free > 0);
        assert_eq!(Room::at(&[]), None);
    }
}
