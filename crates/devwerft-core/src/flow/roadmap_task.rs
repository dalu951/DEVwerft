//! Roadmap-Aufgaben im geführten Ablauf (ADR-0013). Die Aufgabe gibt Ziel,
//! Titel und Branch vor; Beginn, Ende und Blockaden landen in der Roadmap des
//! Repositorys und werden mit dem Feature committet.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use crate::roadmap::{
    Evidence, EvidenceKind, NextTask, RoadmapError, find_task, next_tasks, store, task_blocked,
    task_finished, task_started,
};

use super::FlowError;
use super::engine::TaskTracker;

pub struct RoadmapTask {
    root: PathBuf,
    task: NextTask,
    today: NaiveDate,
}

fn roadmap_err(err: RoadmapError) -> FlowError {
    FlowError::Workspace(err.to_string())
}

impl RoadmapTask {
    /// Sucht die Aufgabe unter den Aufgaben, die jetzt bearbeitet werden können.
    pub fn load(root: &Path, id: &str, today: NaiveDate) -> Result<Self, FlowError> {
        let roadmap = store::load(root)
            .map_err(roadmap_err)?
            .ok_or_else(|| roadmap_err(RoadmapError::Missing))?;
        let task = next_tasks(&roadmap, usize::MAX)
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| {
                FlowError::Workspace(format!(
                    "Die Aufgabe {id} ist gerade nicht bereit (erledigt, blockiert oder wartet auf andere)."
                ))
            })?;
        Ok(Self {
            root: root.to_path_buf(),
            task,
            today,
        })
    }

    /// Die Aufgabe eines unterbrochenen Ablaufs. Sie darf inzwischen blockiert
    /// oder schon als erledigt eingetragen sein.
    pub fn resume(root: &Path, id: &str, today: NaiveDate) -> Result<Self, FlowError> {
        let task = store::load(root)
            .map_err(roadmap_err)?
            .as_ref()
            .and_then(|roadmap| find_task(roadmap, id))
            .ok_or_else(|| roadmap_err(RoadmapError::UnknownTask(id.into())))?;
        Ok(Self {
            root: root.to_path_buf(),
            task,
            today,
        })
    }

    /// Der Arbeitsauftrag für den Agenten.
    pub fn brief(&self) -> &str {
        &self.task.brief
    }
}

impl TaskTracker for RoadmapTask {
    fn id(&self) -> &str {
        &self.task.id
    }

    fn title(&self) -> &str {
        &self.task.title
    }

    fn branch(&self) -> &str {
        &self.task.branch
    }

    fn started(&mut self, branch: &str) -> Result<(), FlowError> {
        let (id, today) = (self.task.id.clone(), self.today);
        store::update(&self.root, |r| {
            task_started(r, &id, Some(branch.to_string()), today)
        })
        .map_err(roadmap_err)
    }

    fn finished(&mut self, commit: &str) -> Result<(), FlowError> {
        let (id, today) = (self.task.id.clone(), self.today);
        let evidence = Evidence {
            kind: EvidenceKind::Commit,
            reference: commit.to_string(),
            note: "Geführter Ablauf".into(),
        };
        store::update(&self.root, |r| task_finished(r, &id, evidence, today)).map_err(roadmap_err)
    }

    fn blocked(&mut self, reason: &str) {
        let (id, today) = (self.task.id.clone(), self.today);
        let _ = store::update(&self.root, |r| task_blocked(r, &id, reason, today));
    }

    fn own_files(&self) -> Vec<String> {
        vec![format!("{}/{}", store::DIR, store::FILE)]
    }
}
