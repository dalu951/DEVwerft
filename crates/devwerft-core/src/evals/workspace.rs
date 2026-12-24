//! Übungsprojekt für einen Durchgang: frischer Ordner, eigenes Git-Repo mit
//! einem Ausgangs-Commit, damit sich Änderungen des Agenten genau messen lassen.

use std::fs;
use std::path::{Path, PathBuf};

use git2::{DiffOptions, IndexAddOption, Repository, Signature};

use super::EvalError;
use super::tasks::EvalTask;

const GITIGNORE: &str = "node_modules/\n";

pub struct Workspace {
    root: PathBuf,
}

/// Änderungen gegenüber dem Ausgangs-Commit. Versteckte Ordner und Dateien
/// (z. B. Einstellungen des Agenten) zählen nicht.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Geänderte, neue oder gelöschte Dateien, Pfade mit `/`.
    pub files: Vec<String>,
    /// Hinzugefügte plus entfernte Zeilen.
    pub lines: usize,
}

impl Changes {
    pub fn touches(&self, prefix: &str) -> bool {
        self.files.iter().any(|f| f.starts_with(prefix))
    }
}

impl Workspace {
    /// Legt das Übungsprojekt für `task` in `root` an (der Ordner darf noch
    /// nicht existieren) und hält den Stand in einem Commit fest.
    pub fn create(root: &Path, task: &EvalTask) -> Result<Self, EvalError> {
        let io = |e: std::io::Error| EvalError::Workspace(e.to_string());
        if root.exists() {
            return Err(EvalError::Workspace(format!(
                "{} existiert bereits",
                root.display()
            )));
        }
        fs::create_dir_all(root).map_err(io)?;
        fs::write(root.join(".gitignore"), GITIGNORE).map_err(io)?;
        for (path, content) in task.files {
            let target = root.join(path);
            if let Some(dir) = target.parent() {
                fs::create_dir_all(dir).map_err(io)?;
            }
            fs::write(target, content).map_err(io)?;
        }
        Repository::init(root).map_err(git)?;
        let ws = Self {
            root: root.to_path_buf(),
        };
        ws.commit_all("Übungsprojekt")?;
        Ok(ws)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Hält alles Vorhandene als neuen Ausgangsstand fest (z. B. nachdem der
    /// Agent für das Projekt eingerichtet wurde).
    pub fn commit_all(&self, message: &str) -> Result<(), EvalError> {
        let repo = Repository::open(&self.root).map_err(git)?;
        let mut index = repo.index().map_err(git)?;
        index
            .add_all(["*"].iter(), IndexAddOption::DEFAULT, None)
            .map_err(git)?;
        index.write().map_err(git)?;
        let tree_id = index.write_tree().map_err(git)?;
        let tree = repo.find_tree(tree_id).map_err(git)?;
        let sig = Signature::now("DEVwerft", "evals@devwerft.invalid").map_err(git)?;
        let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        if parent.as_ref().is_some_and(|p| p.tree_id() == tree_id) {
            return Ok(());
        }
        let parents: Vec<&git2::Commit> = parent.iter().collect();
        repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)
            .map_err(git)?;
        Ok(())
    }

    /// Was der Agent gegenüber dem letzten Commit geändert hat.
    pub fn changes(&self) -> Result<Changes, EvalError> {
        let repo = Repository::open(&self.root).map_err(git)?;
        let head = repo.head().and_then(|h| h.peel_to_tree()).map_err(git)?;
        let mut opts = DiffOptions::new();
        // Nur messen: Seit libgit2 2.0 schriebe der Vergleich sonst in den Index.
        opts.update_index(false)
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .show_untracked_content(true);
        let diff = repo
            .diff_tree_to_workdir_with_index(Some(&head), Some(&mut opts))
            .map_err(git)?;
        let mut changes = Changes::default();
        for (i, delta) in diff.deltas().enumerate() {
            let Some(path) = delta.new_file().path().or_else(|| delta.old_file().path()) else {
                continue;
            };
            let path = path.to_string_lossy().replace('\\', "/");
            if path.split('/').any(|part| part.starts_with('.')) {
                continue;
            }
            if let Ok(Some(patch)) = git2::Patch::from_diff(&diff, i) {
                let (_, added, removed) = patch.line_stats().map_err(git)?;
                changes.lines += added + removed;
            }
            changes.files.push(path);
        }
        changes.files.sort();
        Ok(changes)
    }

    /// Liest eine Datei des Projekts, `None`, wenn sie fehlt.
    pub fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.root.join(path)).ok()
    }

    /// Entfernt das Übungsprojekt.
    pub fn remove(self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(err: git2::Error) -> EvalError {
    EvalError::Workspace(err.message().to_string())
}
