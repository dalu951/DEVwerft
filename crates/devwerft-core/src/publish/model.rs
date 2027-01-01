//! Was wo online ist, je Projekt ein Eintrag in einer Datei im Datenordner.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::draft::{Draft, draft_url};
use super::host::PublishError;
use super::live::Flaw;
use super::offline::Offline;
use super::server::ServerTarget;

/// So viele frühere Fassungen bleiben zum Zurückholen in der Liste.
pub(crate) const RELEASES_KEPT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebspaceTarget {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Ordner auf dem Server, dessen Inhalt unter `url` erscheint.
    pub folder: String,
    pub url: String,
    /// Schlüssel des Servers vom ersten Verbinden. Passwörter gehen danach nur
    /// noch an genau diesen Server.
    #[serde(default)]
    pub fingerprint: Option<String>,
}

impl WebspaceTarget {
    /// Derselbe Ordner im selben Zugang? Nur dann gilt, was über die
    /// hochgeladenen Dateien bekannt ist. `htdocs` hat jeder Benutzer.
    pub fn same_place(&self, other: &Self) -> bool {
        (&self.host, self.port, &self.user, &self.folder)
            == (&other.host, other.port, &other.user, &other.folder)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Target {
    Netlify {
        /// Gewünschter Name in der Adresse.
        name: String,
        /// Fehlt, bis die Seite bei Netlify angelegt ist.
        #[serde(default)]
        site_id: Option<String>,
    },
    Webspace(WebspaceTarget),
    Server(ServerTarget),
}

/// Eine veröffentlichte Fassung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub at: i64,
    pub commit: String,
}

/// Eine Fassung, die online nicht funktionierte (ADR-0136).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setback {
    pub at: i64,
    pub commit: String,
    #[serde(flatten)]
    pub flaw: Flaw,
    /// Warum sie trotzdem online blieb. `None`: Die vorige ist wieder da.
    #[serde(default)]
    pub kept: Option<Kept>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "kebab-case")]
pub enum Kept {
    /// Vorher war nichts online.
    First,
    /// Auch die vorige Fassung lief zuletzt nicht zuverlässig.
    Shaky,
    /// Die vorige ließ sich nicht aufheben.
    NoWayBack,
    /// Der Mensch wollte es so.
    Chosen,
    /// Das Zurückholen selbst scheiterte.
    Failed { message: String },
}

/// Wie es um die Kopien der Einträge auf dem eigenen Server steht (ADR-0165), Stand vom
/// letzten Verbinden.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopyNews {
    /// Auf diesem Rechner liegt keine Kopie, der Mensch will es so.
    pub only_there: bool,
    pub checked_at: Option<i64>,
    /// Die neueste tägliche Kopie auf dem Server.
    pub newest: Option<i64>,
    /// Warum die letzte tägliche Kopie dort scheiterte.
    pub trouble: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publication {
    pub project: PathBuf,
    pub target: Target,
    pub url: Option<String>,
    pub online: bool,
    /// Pfad und Prüfsumme der Dateien, die DEVwerft auf den Webspace gelegt hat.
    #[serde(default)]
    pub uploaded: BTreeMap<String, String>,
    /// Neueste zuerst.
    #[serde(default)]
    pub releases: Vec<Release>,
    /// Titel der Seite, die online steht. Fehlt bei älteren Veröffentlichungen.
    #[serde(default)]
    pub title: Option<String>,
    /// Was online steht, lässt sich am Handy wie eine App ablegen (ADR-0109).
    #[serde(default)]
    pub app: bool,
    /// Was online steht, öffnet sich auch ohne Internet (ADR-0119).
    #[serde(default)]
    pub offline: Option<Offline>,
    /// Suchmaschinen sind gebeten, sie nicht aufzunehmen (ADR-0158).
    #[serde(default)]
    pub hidden: bool,
    /// Die letzte Veröffentlichung klappte online nicht.
    #[serde(default)]
    pub setback: Option<Setback>,
    /// Eine Fassung, die nur sieht, wer den Link hat (ADR-0151).
    #[serde(default)]
    pub draft: Option<Draft>,
    #[serde(default)]
    pub copies: CopyNews,
}

impl Publication {
    pub fn new(project: &Path, target: Target) -> Self {
        let url = match &target {
            Target::Netlify { .. } => None,
            Target::Webspace(space) => Some(space.url.clone()),
            Target::Server(server) => Some(server.url.clone()),
        };
        Self {
            project: project.to_path_buf(),
            target,
            url,
            online: false,
            uploaded: BTreeMap::new(),
            releases: Vec::new(),
            title: None,
            app: false,
            offline: None,
            hidden: false,
            setback: None,
            draft: None,
            copies: CopyNews::default(),
        }
    }

    /// Eine bei Netlify abgeschaltete Seite zeigt auch keine Entwürfe. Sie dafür
    /// einzuschalten brächte die alte Fassung wieder ins Netz.
    pub fn can_draft(&self) -> bool {
        match self.target {
            Target::Webspace(_) => true,
            Target::Netlify { .. } => self.online || self.releases.is_empty(),
            // Zwei Fassungen an denselben Einträgen vertragen sich nicht.
            Target::Server(_) => false,
        }
    }

    /// Sehen inzwischen alle, was der Entwurf zeigt?
    pub fn draft_is_live(&self) -> bool {
        self.online
            && self
                .draft
                .as_ref()
                .is_some_and(|d| self.releases.first().is_some_and(|r| r.commit == d.commit))
    }

    /// Derselbe Ort hat einen erneuerten Zugang oder eine andere Adresse.
    pub fn reconnect(&mut self, space: WebspaceTarget) {
        if let Some(draft) = &mut self.draft {
            draft.url = Some(draft_url(&space, &draft.place));
        }
        self.url = Some(space.url.clone());
        self.target = Target::Webspace(space);
    }

    pub fn released(&mut self, at: i64, commit: &str) {
        self.online = true;
        self.releases.retain(|r| r.commit != commit);
        self.releases.insert(
            0,
            Release {
                at,
                commit: commit.to_string(),
            },
        );
        self.releases.truncate(RELEASES_KEPT);
    }
}

pub struct PublishStore {
    file: PathBuf,
}

type Entries = BTreeMap<String, Publication>;

fn key(project: &Path) -> String {
    project.to_string_lossy().into_owned()
}

fn io(err: impl std::fmt::Display) -> PublishError {
    PublishError::Local(format!("Der Stand konnte nicht gespeichert werden: {err}"))
}

impl PublishStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn read(&self) -> Result<Entries, PublishError> {
        crate::damaged::read(&self.file).map_err(|e| {
            PublishError::Local(format!("Der gespeicherte Stand ist nicht lesbar: {e}"))
        })
    }

    fn change(&self, work: impl FnOnce(&mut Entries)) -> Result<(), PublishError> {
        crate::storage::with_path_lock(&self.file, || {
            let mut entries = self.read()?;
            work(&mut entries);
            let text = serde_json::to_string_pretty(&entries).map_err(io)?;
            crate::storage::write_atomic(&self.file, text.as_bytes()).map_err(io)
        })
    }

    pub fn get(&self, project: &Path) -> Result<Option<Publication>, PublishError> {
        Ok(self.read()?.remove(&key(project)))
    }

    pub fn list(&self) -> Result<Vec<Publication>, PublishError> {
        Ok(self.read()?.into_values().collect())
    }

    pub fn put(&self, publication: &Publication) -> Result<(), PublishError> {
        self.change(|all| {
            all.insert(key(&publication.project), publication.clone());
        })
    }

    /// Hält nur fest, wie es um die Kopien steht. Was sonst gerade geschieht, bleibt.
    pub fn note_copies(
        &self,
        project: &Path,
        work: impl FnOnce(&mut CopyNews),
    ) -> Result<(), PublishError> {
        self.change(|all| {
            if let Some(entry) = all.get_mut(&key(project)) {
                work(&mut entry.copies);
            }
        })
    }

    pub fn remove(&self, project: &Path) -> Result<(), PublishError> {
        self.change(|all| {
            all.remove(&key(project));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gleicher_ordner_bei_anderem_benutzer_ist_ein_anderer_ort() {
        let place = WebspaceTarget {
            host: "a.de".into(),
            port: 22,
            user: "ich".into(),
            folder: "htdocs".into(),
            url: "https://a.de".into(),
            fingerprint: Some("x".into()),
        };
        let moved = WebspaceTarget {
            url: "https://b.de".into(),
            fingerprint: None,
            ..place.clone()
        };
        assert!(place.same_place(&moved));
        for other in [
            WebspaceTarget {
                user: "du".into(),
                ..place.clone()
            },
            WebspaceTarget {
                port: 2222,
                ..place.clone()
            },
            WebspaceTarget {
                folder: "html".into(),
                ..place.clone()
            },
            WebspaceTarget {
                host: "b.de".into(),
                ..place.clone()
            },
        ] {
            assert!(!place.same_place(&other));
        }
    }
}
