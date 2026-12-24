//! Stände vor jedem Auftrag einer freien Sitzung (ADR-0075).
//!
//! Je Ordner gibt es ein eigenes Bare-Repository außerhalb des Projekts. Ein
//! Stand ist darin ein Commit mit allen Dateien, wie sie auf der Platte liegen,
//! auch den ungesicherten. Das Projekt selbst sieht davon nichts: kein Commit,
//! kein Verweis, kein veränderter Index.
//!
//! Zurücksetzen ändert nur Dateien. Branch und Commits bleiben, und vorher
//! entsteht immer ein Stand von jetzt. Was sich nicht vorher festhalten lässt,
//! wird auch nicht überschrieben.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::backup::BackupError;
use crate::backup::command::{git, run};
use crate::backup::project_dir;
use crate::backup::stand::{add, add_files};
use crate::git::{ChangeKind, Operation, Repo, blob_id};
use crate::history::is_valid_id;
use crate::storage::{with_path_lock, write_atomic};

/// Was das letzte Zurückgehen hinterließ, im Bare-Repository des Projekts.
const REWIND: &str = "zurueckgegangen.json";
const REFS: &str = "refs/sitzung";
/// Mehr Stände bleiben je Ordner nicht liegen, die ältesten gehen zuerst.
const MAX_KEPT: usize = 300;
/// Der Verlauf einer Sitzung entsteht kurz nach ihrem ersten Stand. So lange
/// gilt ein Stand ohne Verlauf nicht als herrenlos.
const GRACE: i64 = 24 * 60 * 60;
/// So viele Dateien nennt die Vorschau einzeln.
const MAX_LISTED: usize = 200;
/// Kein Filter, keine Zeilenenden, keine Ersetzungen: Jede Datei kommt Byte für
/// Byte zurück. Diese Datei geht jeder `.gitattributes` im Projekt vor.
const ATTRIBUTES: &str = "* -text -ident -filter -working-tree-encoding\n";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointError {
    #[error("Diesen Stand gibt es nicht mehr.")]
    Unknown,
    #[error("Im Projekt ist noch ein Merge oder Rebase offen. Schließe ihn zuerst unter „Git“ ab.")]
    Busy,
    #[error("Einzelne Dateien lassen sich nicht lesen.")]
    Unreadable,
    #[error("Unter {0} liegen Dateien, die nicht im Stand sind. Verschiebe sie zuerst.")]
    InTheWay(String),
    #[error("Es ist nichts geändert. {0}")]
    Undone(String),
    #[error(
        "Nicht alle Dateien ließen sich zurücksetzen: {reason}. Der Stand von eben ist aufgehoben: Öffne die Sitzung neu und wähle „Rückgängig“."
    )]
    Halfway {
        reason: String,
        /// Der Stand von eben.
        safe: String,
    },
    #[error("{0}")]
    Git(String),
}

impl From<BackupError> for CheckpointError {
    fn from(err: BackupError) -> Self {
        Self::Git(err.to_string())
    }
}

impl From<std::io::Error> for CheckpointError {
    fn from(err: std::io::Error) -> Self {
        Self::Git(err.to_string())
    }
}

/// Was zu einem Stand gemerkt wird (Nachricht seines Commits).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Meta {
    branch: Option<String>,
    head: Option<String>,
    /// Lag da, ist aber nicht enthalten: sehr große Dateien und eigene
    /// Repositories im Projekt (mit „/“ am Ende).
    skipped: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fate {
    /// War damals da und fehlt jetzt.
    Returns,
    Changes,
    /// Kam erst später dazu.
    Goes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileFate {
    pub path: String,
    pub fate: Fate,
}

/// Was beim Zurücksetzen geschieht, bevor es geschieht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outlook {
    /// Höchstens [`MAX_LISTED`].
    pub files: Vec<FileFate>,
    pub total: usize,
    /// Bleiben, wie sie jetzt sind.
    pub untouched: Vec<String>,
    /// Commits seit dem Stand. Sie bleiben.
    pub commits: usize,
    /// Der Branch von damals, falls inzwischen ein anderer gilt.
    pub other_branch: Option<String>,
}

/// Schritte von den jetzigen Dateien zu einem Stand.
#[derive(Debug, Default)]
struct Plan {
    /// Die Dateien von jetzt als Baum im Bare-Repository.
    now: String,
    skipped: Vec<String>,
    write: Vec<(String, Fate)>,
    remove: Vec<String>,
    untouched: Vec<String>,
}

pub struct Checkpoints {
    base: PathBuf,
}

impl Checkpoints {
    /// `base`: Ordner für alle Projekte, außerhalb der Reichweite der Agenten.
    pub fn new(base: &Path) -> Self {
        Self {
            base: base.to_path_buf(),
        }
    }

    /// Hält die Dateien von jetzt fest und nennt die Kennung des Stands. `None`,
    /// wenn der Ordner kein Git-Projekt ist.
    pub fn create(
        &self,
        workdir: &Path,
        session: &str,
        now: i64,
    ) -> Result<Option<String>, CheckpointError> {
        let Some(space) = self.space(workdir, session)? else {
            return Ok(None);
        };
        space.locked(|| {
            space.prepare()?;
            let skipped = space.capture()?;
            let id = space.record(&space.write_tree()?, skipped, now)?;
            space.limit()?;
            Ok(Some(id))
        })
    }

    /// Sieht nach, was ein Zurücksetzen änderte. Ändert nichts.
    pub fn outlook(
        &self,
        workdir: &Path,
        session: &str,
        id: &str,
    ) -> Result<Outlook, CheckpointError> {
        let space = self
            .space(workdir, session)?
            .ok_or(CheckpointError::Unknown)?;
        space.locked(|| {
            let meta = space.meta(id)?;
            space.prepare()?;
            let work = space.workspace()?;
            let plan = space.plan(id, &meta, work.path())?;
            let mut files: Vec<FileFate> = plan
                .write
                .iter()
                .map(|(path, fate)| (path, *fate))
                .chain(plan.remove.iter().map(|path| (path, Fate::Goes)))
                .map(|(path, fate)| FileFate {
                    path: path.clone(),
                    fate,
                })
                .collect();
            files.sort_by(|a, b| a.path.cmp(&b.path));
            let total = files.len();
            files.truncate(MAX_LISTED);
            let (branch, head) = space.head()?;
            Ok(Outlook {
                files,
                total,
                untouched: plan.untouched,
                commits: match (&meta.head, &head) {
                    (Some(then), Some(now)) => space.commits_between(then, now),
                    _ => 0,
                },
                other_branch: meta.branch.filter(|then| branch.as_ref() != Some(then)),
            })
        })
    }

    /// Stellt die Dateien eines Stands her und nennt den Stand von eben, mit dem
    /// sich das umkehren lässt. Scheitert etwas, kommen die Dateien zurück.
    pub fn restore(
        &self,
        workdir: &Path,
        session: &str,
        id: &str,
        now: i64,
    ) -> Result<String, CheckpointError> {
        let space = self
            .space(workdir, session)?
            .ok_or(CheckpointError::Unknown)?;
        space.locked(|| {
            let meta = space.meta(id)?;
            let repo = Repo::open(&space.root).map_err(|e| CheckpointError::Git(e.to_string()))?;
            let text = |e: crate::git::GitError| CheckpointError::Git(e.to_string());
            if repo.sync_state().map_err(text)?.operation != Operation::None {
                return Err(CheckpointError::Busy);
            }
            space.prepare()?;
            let work = space.workspace()?;
            let plan = space.plan(id, &meta, work.path())?;
            let safe = space.record(&plan.now, plan.skipped.clone(), now)?;
            check_obstacles(&space.root, &plan)?;
            let staged = settled(&repo, &plan).map_err(text)?;
            if let Err(err) = space.apply(id, &meta, &plan, work.path()) {
                return Err(space.go_back(&safe, err));
            }
            // Sonst käme das Zurückgenommene mit dem nächsten Commit doch hinein.
            // Die Dateien stimmen da schon, deshalb kein Grund zum Umkehren.
            let paths: Vec<&str> = staged.iter().map(String::as_str).collect();
            if !paths.is_empty()
                && let Err(err) = repo.unstage(&paths)
            {
                crate::diagnostics::fault("Bereitgestelltes nicht zurückgenommen", err);
            }
            space.limit()?;
            if let Err(err) = space.note_rewind(&plan) {
                crate::diagnostics::fault("Zurückgehen nicht vermerkt", err);
            }
            Ok(safe)
        })
    }

    /// Stammt alles in `unsaved` vom letzten Zurückgehen, dann alle Dateien, die
    /// davon noch ungesichert sind, auch neue. Sonst `None`.
    pub fn rewound(&self, workdir: &Path, unsaved: &[String]) -> Option<Vec<String>> {
        let repo = Repo::open(workdir).ok()?;
        let root = repo.info().ok()?.root;
        let note = fs::read(project_dir(&self.base, &root).join(REWIND)).ok()?;
        let note: BTreeMap<String, Option<String>> = serde_json::from_slice(&note).ok()?;
        let as_left = |path: &String| {
            note.get(path).is_some_and(|then| {
                let now = fs::read(root.join(path)).ok();
                now.and_then(|bytes| blob_id(&bytes)) == *then
            })
        };
        if unsaved.is_empty() || !unsaved.iter().all(as_left) {
            return None;
        }
        let files = repo.status().ok()?.into_iter();
        Some(
            files
                .filter(|c| {
                    unsaved.contains(&c.path)
                        || (c.unstaged == Some(ChangeKind::Untracked) && as_left(&c.path))
                })
                .map(|c| c.path)
                .collect(),
        )
    }

    /// Der Commit, der bei diesem Stand galt.
    pub fn head(&self, workdir: &Path, session: &str, id: &str) -> Option<String> {
        self.space(workdir, session).ok()??.meta(id).ok()?.head
    }

    fn space(&self, workdir: &Path, session: &str) -> Result<Option<Space>, CheckpointError> {
        if !is_valid_id(session) {
            return Err(CheckpointError::Unknown);
        }
        let Some(root) = Repo::open(workdir)
            .and_then(|repo| repo.info())
            .ok()
            .map(|info| info.root)
        else {
            return Ok(None);
        };
        Ok(Some(Space {
            dir: project_dir(&self.base, &root),
            root,
            session: session.to_string(),
        }))
    }

    fn stores(&self) -> Vec<PathBuf> {
        let dirs = fs::read_dir(&self.base).into_iter().flatten().flatten();
        dirs.map(|e| e.path())
            .filter(|p| p.join("HEAD").is_file())
            .collect()
    }

    /// Entfernt die Stände dieser Sitzungen endgültig.
    pub fn forget(&self, sessions: &HashSet<String>) -> Result<(), CheckpointError> {
        self.remove(|name, _| sessions.contains(name))
    }

    /// Räumt Stände weg, zu denen es keine Sitzung mehr gibt.
    pub fn sweep(&self, known: &HashSet<String>, now: i64) -> Result<(), CheckpointError> {
        self.remove(|name, time| !known.contains(name) && time < now - GRACE)
    }

    fn remove(&self, gone: impl Fn(&str, i64) -> bool) -> Result<(), CheckpointError> {
        for dir in self.stores() {
            with_path_lock(&dir.with_extension("lock"), || {
                let all = refs(&dir)?;
                let (out, stay): (Vec<_>, Vec<_>) =
                    all.into_iter().partition(|r| gone(&r.session, r.time));
                if stay.is_empty() {
                    fs::remove_dir_all(&dir)?;
                    return Ok(());
                }
                let mut gc = vec!["gc", "--quiet", "--auto"];
                if !out.is_empty() {
                    delete(&dir, &out)?;
                    // Sonst läge der Inhalt weiter da, obwohl er gelöscht sein soll.
                    let _ = fs::remove_file(dir.join("index"));
                    gc = vec!["gc", "--quiet", "--prune=now"];
                }
                run(git(&dir, Some(&dir), None).args(gc), None)?.ok()?;
                Ok::<_, CheckpointError>(())
            })?;
        }
        Ok(())
    }
}

struct Ref {
    name: String,
    session: String,
    time: i64,
}

/// Alle Stände in `dir`, neueste zuerst.
fn refs(dir: &Path) -> Result<Vec<Ref>, CheckpointError> {
    let out = run(
        git(dir, Some(dir), None).args([
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(committerdate:unix) %(refname)",
            REFS,
        ]),
        None,
    )?
    .ok()?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let (time, name) = line.split_once(' ')?;
            let session = name
                .strip_prefix(REFS)?
                .strip_prefix('/')?
                .split('/')
                .next();
            Some(Ref {
                name: name.to_string(),
                session: session?.to_string(),
                time: time.parse().ok()?,
            })
        })
        .collect())
}

fn delete(dir: &Path, gone: &[Ref]) -> Result<(), CheckpointError> {
    let lines: String = gone
        .iter()
        .map(|r| format!("delete {}\n", r.name))
        .collect();
    let mut cmd = git(dir, Some(dir), None);
    run(cmd.args(["update-ref", "--stdin"]), Some(lines.as_bytes()))?.ok()?;
    Ok(())
}

/// Ein Projektordner, sein Bare-Repository und die Sitzung, um die es geht.
struct Space {
    root: PathBuf,
    dir: PathBuf,
    session: String,
}

impl Space {
    fn locked<T>(&self, f: impl FnOnce() -> T) -> T {
        with_path_lock(&self.dir.with_extension("lock"), f)
    }

    /// `git` mit den Dateien des Projekts, aber dem eigenen Repository.
    fn git(&self, args: &[&str]) -> std::process::Command {
        let mut cmd = git(&self.root, Some(&self.dir), None);
        cmd.env("GIT_WORK_TREE", &self.root)
            .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
            .args(args);
        cmd
    }

    fn prepare(&self) -> Result<(), CheckpointError> {
        if !self.dir.join("HEAD").is_file() {
            fs::create_dir_all(&self.dir)?;
            let init = ["init", "--quiet", "--bare", "--template="];
            run(git(&self.dir, None, None).args(init).arg(&self.dir), None)?.ok()?;
        }
        // Rest eines abgebrochenen Laufs. Die Sperre hält gerade nur dieser.
        let _ = fs::remove_file(self.dir.join("index.lock"));
        write_atomic(&self.dir.join("info/attributes"), ATTRIBUTES.as_bytes())?;
        Ok(())
    }

    /// Bringt den Index auf den Stand der Platte. Liefert, was draußen bleibt.
    fn capture(&self) -> Result<Vec<String>, CheckpointError> {
        let (mut skipped, partial) = add_files(&self.root, &self.dir)?;
        if partial {
            // Manche Programme schreiben genau in diesem Moment.
            let (again, partial) = add_files(&self.root, &self.dir)?;
            if partial {
                return Err(CheckpointError::Unreadable);
            }
            skipped = again;
        }
        // Was seit dem letzten Mal ignoriert wird oder zu groß wurde, steht noch
        // mit altem Inhalt im Index.
        let tracked = |dir: Option<&Path>, args: &[&str]| -> Result<Vec<String>, CheckpointError> {
            let mut cmd = match dir {
                Some(_) => self.git(args),
                None => {
                    let mut cmd = git(&self.root, None, None);
                    cmd.args(args);
                    cmd
                }
            };
            Ok(split(&run(&mut cmd, None)?.ok()?))
        };
        let ignored = ["ls-files", "-z", "-c", "-i", "--exclude-standard"];
        let own: HashSet<String> = tracked(None, &ignored)?.into_iter().collect();
        let mut stale: Vec<String> = tracked(Some(&self.dir), &ignored)?
            .into_iter()
            .filter(|p| !own.contains(p))
            .collect();
        if !skipped.is_empty() {
            let all = tracked(Some(&self.dir), &["ls-files", "-z"])?;
            stale.extend(all.into_iter().filter(|p| covers(&skipped, p)));
        }
        if !stale.is_empty() {
            let args = ["update-index", "--force-remove", "-z", "--stdin"];
            run(&mut self.git(&args), Some(join(&stale).as_bytes()))?.ok()?;
        }
        Ok(skipped)
    }

    fn write_tree(&self) -> Result<String, CheckpointError> {
        let out = run(&mut self.git(&["write-tree"]), None)?.ok()?;
        Ok(out.trim().to_string())
    }

    /// Branch und Commit, die im Projekt gerade gelten.
    fn head(&self) -> Result<(Option<String>, Option<String>), CheckpointError> {
        let ask = |args: &[&str]| -> Result<Option<String>, CheckpointError> {
            let out = run(git(&self.root, None, None).args(args), None)?;
            Ok((out.code == Some(0))
                .then(|| out.stdout.trim().to_string())
                .filter(|t| !t.is_empty()))
        };
        Ok((
            ask(&["symbolic-ref", "--quiet", "--short", "HEAD"])?,
            ask(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?,
        ))
    }

    fn commits_between(&self, then: &str, now: &str) -> usize {
        let range = format!("{then}..{now}");
        run(
            git(&self.root, None, None).args(["rev-list", "--count", &range, "--"]),
            None,
        )
        .ok()
        .and_then(|out| out.ok().ok()?.trim().parse().ok())
        .unwrap_or(0)
    }

    /// Macht aus einem Baum einen Stand dieser Sitzung.
    fn record(
        &self,
        tree: &str,
        skipped: Vec<String>,
        now: i64,
    ) -> Result<String, CheckpointError> {
        let (branch, head) = self.head()?;
        let meta = Meta {
            branch,
            head,
            skipped,
        };
        let message =
            serde_json::to_string(&meta).map_err(|e| CheckpointError::Git(e.to_string()))?;
        let mut commit = self.git(&["commit-tree", tree]);
        for role in ["AUTHOR", "COMMITTER"] {
            commit
                .env(format!("GIT_{role}_NAME"), "DEVwerft")
                .env(format!("GIT_{role}_EMAIL"), "sitzung@devwerft.invalid")
                .env(format!("GIT_{role}_DATE"), format!("@{now} +0000"));
        }
        let id = run(&mut commit, Some(message.as_bytes()))?.ok()?;
        let id = id.trim().to_string();
        let name = self.name(&id);
        run(&mut self.git(&["update-ref", &name, &id]), None)?.ok()?;
        Ok(id)
    }

    fn name(&self, id: &str) -> String {
        format!("{REFS}/{}/{id}", self.session)
    }

    /// Prüft, dass der Stand zu dieser Sitzung gehört, und liest seine Notiz.
    fn meta(&self, id: &str) -> Result<Meta, CheckpointError> {
        let hex = matches!(id.len(), 40 | 64) && id.chars().all(|c| c.is_ascii_hexdigit());
        if !hex || !self.dir.join("HEAD").is_file() {
            return Err(CheckpointError::Unknown);
        }
        let name = self.name(id);
        let known = run(
            &mut self.git(&["show-ref", "--verify", "--quiet", &name]),
            None,
        )?;
        if known.code != Some(0) {
            return Err(CheckpointError::Unknown);
        }
        let out = run(
            &mut self.git(&["log", "-1", "--no-show-signature", "--format=%B", id, "--"]),
            None,
        )?
        .ok()?;
        serde_json::from_str(out.trim()).map_err(|_| CheckpointError::Unknown)
    }

    fn limit(&self) -> Result<(), CheckpointError> {
        let all = refs(&self.dir)?;
        if let Some(old) = all.get(MAX_KEPT..).filter(|old| !old.is_empty()) {
            delete(&self.dir, old)?;
        }
        Ok(())
    }

    /// Platz für Zwischendateien.
    fn workspace(&self) -> Result<tempfile::TempDir, CheckpointError> {
        Ok(tempfile::Builder::new()
            .prefix("zurueck-")
            .tempdir_in(&self.dir)?)
    }

    fn plan(&self, id: &str, meta: &Meta, work: &Path) -> Result<Plan, CheckpointError> {
        let skipped = self.capture()?;
        let mut now = self.write_tree()?;
        let mut changes = self.changes(&now, id)?;
        // Liegt am Ziel etwas, das heute ignoriert wird oder zu groß ist, muss es
        // mit in den Stand von jetzt, bevor es überschrieben wird.
        let hidden: Vec<String> = changes
            .iter()
            .filter(|c| c.kind == 'A' && !c.module)
            .filter(|c| lies_here(&self.root, &c.path))
            .map(|c| c.path.clone())
            .collect();
        if !hidden.is_empty() {
            let specs: String = hidden
                .iter()
                .map(|p| format!(":(top,literal){p}\0"))
                .collect();
            if add(&self.root, &self.dir, &["-f"], &specs)? {
                return Err(CheckpointError::Unreadable);
            }
            now = self.write_tree()?;
            changes = self.changes(&now, id)?;
        }

        let mut plan = Plan {
            now,
            skipped,
            ..Plan::default()
        };
        let mut later = Vec::new();
        for change in changes {
            match change.kind {
                _ if change.module => plan.untouched.push(change.path),
                'D' if covers(&meta.skipped, &change.path) => plan.untouched.push(change.path),
                'D' => later.push(change.path),
                'A' => plan.write.push((change.path, Fate::Returns)),
                _ => plan.write.push((change.path, Fate::Changes)),
            }
        }
        // Für `apply` und die Regeln von damals.
        run(
            self.git(&["read-tree", id])
                .env("GIT_INDEX_FILE", work.join("index")),
            None,
        )?
        .ok()?;
        let ignored = self.ignored_then(&later, work)?;
        for path in later {
            if ignored.contains(&path) {
                plan.untouched.push(path);
            } else {
                plan.remove.push(path);
            }
        }
        plan.untouched.sort();
        Ok(plan)
    }

    /// Was von `paths` nach den Regeln des Stands ignoriert war. Der Stand weiß
    /// nicht, ob es solche Dateien damals gab, also bleiben sie liegen: Eine
    /// `.env` darf nicht verschwinden, nur weil sie zwischendurch nicht
    /// ignoriert war.
    fn ignored_then(
        &self,
        paths: &[String],
        work: &Path,
    ) -> Result<HashSet<String>, CheckpointError> {
        if paths.is_empty() {
            return Ok(HashSet::new());
        }
        let rules = work.join("regeln");
        fs::create_dir_all(&rules)?;
        let index = work.join("index");
        let list = ["ls-files", "-z", "--", ":(top,glob)**/.gitignore"];
        let files = run(self.git(&list).env("GIT_INDEX_FILE", &index), None)?.ok()?;
        let prefix = format!("--prefix={}/", rules.display());
        let out = ["checkout-index", "--force", &prefix, "-z", "--stdin"];
        run(
            self.git(&out).env("GIT_INDEX_FILE", &index),
            Some(files.as_bytes()),
        )?
        .ok()?;
        let mut check = git(&rules, Some(&self.dir), None);
        check
            .env("GIT_WORK_TREE", &rules)
            .args(["check-ignore", "--no-index", "-z", "--stdin"]);
        let found = run(&mut check, Some(join(paths).as_bytes()))?;
        match found.code {
            // 1 heißt: nichts davon.
            Some(1) => Ok(HashSet::new()),
            _ => Ok(split(&found.ok()?).into_iter().collect()),
        }
    }

    fn changes(&self, from: &str, to: &str) -> Result<Vec<Change>, CheckpointError> {
        let args = ["diff-tree", "-r", "-z", "--raw", "--no-renames", from, to];
        let out = run(&mut self.git(&args), None)?.ok()?;
        let mut parts = out.split('\0');
        let mut list = Vec::new();
        while let (Some(head), Some(path)) = (parts.next(), parts.next()) {
            // „:100644 100644 <alt> <neu> M“
            list.push(Change {
                path: path.to_string(),
                kind: head.chars().last().unwrap_or('M'),
                module: head
                    .trim_start_matches(':')
                    .split(' ')
                    .take(2)
                    .any(|m| m == "160000"),
            });
        }
        Ok(list)
    }

    /// Führt den Plan aus und sieht nach, ob wirklich alles stimmt.
    fn apply(
        &self,
        id: &str,
        meta: &Meta,
        plan: &Plan,
        work: &Path,
    ) -> Result<(), CheckpointError> {
        for path in &plan.remove {
            let file = self.root.join(path);
            match fs::remove_file(&file) {
                Err(err) if err.kind() != ErrorKind::NotFound => {
                    return Err(CheckpointError::Git(format!("{path}: {err}")));
                }
                _ => {}
            }
            // Ordner, die nur dafür da waren.
            let mut parent = file.parent();
            while let Some(dir) = parent.filter(|d| *d != self.root) {
                if fs::remove_dir(dir).is_err() {
                    break;
                }
                parent = dir.parent();
            }
        }
        if !plan.write.is_empty() {
            let paths: String = plan.write.iter().map(|(p, _)| format!("{p}\0")).collect();
            let args = ["checkout-index", "--force", "-z", "--stdin"];
            let index = work.join("index");
            run(
                self.git(&args).env("GIT_INDEX_FILE", &index),
                Some(paths.as_bytes()),
            )?
            .ok()?;
        }
        let check = self.workspace()?;
        let left = self.plan(id, meta, check.path())?;
        let left = left.write.first().map(|(p, _)| p).or(left.remove.first());
        match left {
            Some(path) => Err(CheckpointError::Git(format!(
                "{path} ließ sich nicht zurücksetzen"
            ))),
            None => Ok(()),
        }
    }

    /// Merkt sich je Datei, was das Zurückgehen hinterließ. Ungesichertes davon
    /// lässt sich später von eigener Arbeit unterscheiden.
    fn note_rewind(&self, plan: &Plan) -> Result<(), CheckpointError> {
        let read = |path: &String| fs::read(self.root.join(path)).ok();
        let left: BTreeMap<&String, Option<String>> = plan
            .write
            .iter()
            .map(|(path, _)| path)
            .chain(&plan.remove)
            .map(|path| (path, read(path).and_then(|bytes| blob_id(&bytes))))
            .collect();
        let text = serde_json::to_vec(&left).map_err(|e| CheckpointError::Git(e.to_string()))?;
        Ok(write_atomic(&self.dir.join(REWIND), &text)?)
    }

    /// Nach einem Fehler zurück zu den Dateien von eben.
    fn go_back(&self, safe: &str, err: CheckpointError) -> CheckpointError {
        let back = || -> Result<(), CheckpointError> {
            let meta = self.meta(safe)?;
            let work = self.workspace()?;
            let plan = self.plan(safe, &meta, work.path())?;
            self.apply(safe, &meta, &plan, work.path())
        };
        match back() {
            Ok(()) => CheckpointError::Undone(err.to_string()),
            Err(_) => CheckpointError::Halfway {
                reason: err.to_string(),
                safe: safe.to_string(),
            },
        }
    }
}

struct Change {
    path: String,
    kind: char,
    /// Ein Submodul oder eigenes Repository. Sein Inhalt steht nicht im Stand.
    module: bool,
}

/// Ob an dieser Stelle im Projekt eine Datei liegt. Was hinter einem Verweis
/// kommt, liegt woanders.
fn lies_here(root: &Path, path: &str) -> bool {
    let behind_link = path
        .match_indices('/')
        .any(|(at, _)| fs::symlink_metadata(root.join(&path[..at])).is_ok_and(|m| !m.is_dir()));
    !behind_link && fs::symlink_metadata(root.join(path)).is_ok_and(|m| !m.is_dir())
}

/// Ob einer der Einträge den Pfad meint oder als Ordner enthält.
fn covers(list: &[String], path: &str) -> bool {
    list.iter()
        .any(|entry| path == entry || (entry.ends_with('/') && path.starts_with(entry.as_str())))
}

fn split(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|p| !p.is_empty())
        .map(String::from)
        .collect()
}

fn join(paths: &[String]) -> String {
    paths.iter().map(|p| format!("{p}\0")).collect()
}

/// Bereitgestelltes, das genau so auch in den Dateien steht und zurückgenommen
/// wird. Weicht es ab, gibt es diese Fassung nur dort: Dann bleibt sie.
fn settled(repo: &Repo, plan: &Plan) -> Result<Vec<String>, crate::git::GitError> {
    let touched: HashSet<&str> = plan
        .write
        .iter()
        .map(|(p, _)| p)
        .chain(&plan.remove)
        .map(String::as_str)
        .collect();
    Ok(repo
        .status()?
        .into_iter()
        .filter(|c| c.staged.is_some() && c.unstaged.is_none())
        .map(|c| c.path)
        .filter(|p| touched.contains(p.as_str()))
        .collect())
}

/// Wo eine Datei hinsoll, darf nichts liegen, das niemand festgehalten hat.
fn check_obstacles(root: &Path, plan: &Plan) -> Result<(), CheckpointError> {
    let going: HashSet<&str> = plan.remove.iter().map(String::as_str).collect();
    for (path, _) in &plan.write {
        if let Some(found) = foreign_file(root, path, &going)? {
            return Err(CheckpointError::InTheWay(found));
        }
        for (at, _) in path.match_indices('/') {
            let above = &path[..at];
            let blocks = fs::symlink_metadata(root.join(above)).is_ok_and(|m| !m.is_dir());
            if blocks && !going.contains(above) {
                return Err(CheckpointError::InTheWay(above.to_string()));
            }
        }
    }
    Ok(())
}

/// Eine Datei unter dem Ordner `path`, die nicht in `going` steht.
fn foreign_file(
    root: &Path,
    path: &str,
    going: &HashSet<&str>,
) -> Result<Option<String>, CheckpointError> {
    if !fs::symlink_metadata(root.join(path)).is_ok_and(|m| m.is_dir()) {
        return Ok(None);
    }
    for entry in fs::read_dir(root.join(path))? {
        let entry = entry?;
        let inner = format!("{path}/{}", entry.file_name().to_string_lossy());
        let found = if entry.file_type()?.is_dir() {
            foreign_file(root, &inner, going)?
        } else {
            (!going.contains(inner.as_str())).then_some(inner)
        };
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}
