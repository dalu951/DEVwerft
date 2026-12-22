//! Projekt-Anlage (ADR-0011): „App oder Website“ startet leer, „Spiel“ lädt die
//! Vorlage Claude Code Game Studios in fester Version. Beide bekommen ein
//! frisches Git-Repository, eine `AGENTS.md` mit der Arbeitsweise und
//! `.devwerft/project.json` mit der Projektart.

use std::fs;
use std::path::{Path, PathBuf};

use git2::{IndexAddOption, Repository, RepositoryInitOptions, Signature};
use serde::{Deserialize, Serialize};

use crate::care::DirRunner;
use crate::design::{self, DesignChoice, DesignError};
use crate::ecc::RunError;

use super::templates::{StarterTemplate, write_starter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectKind {
    /// App oder Website.
    App,
    /// Spiel mit der Game-Studios-Vorlage.
    Game,
}

/// Eine Projektvorlage in fester Version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub version: String,
    pub source: String,
}

impl Template {
    /// Claude Code Game Studios (MIT). Die Version wird bewusst angehoben,
    /// danach die Überschneidungen mit ECC neu prüfen (ADR-0011).
    pub fn game_studios() -> Self {
        Self {
            name: "Claude Code Game Studios".into(),
            version: "v1.3.0".into(),
            source: "https://github.com/donchitos/claude-code-game-studios".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewProject {
    pub kind: ProjectKind,
    /// Ordner, in dem der Projektordner entsteht.
    pub parent: PathBuf,
    pub name: String,
    /// Offline-Startervorlage für App-Projekte (ADR-0037).
    #[serde(default)]
    pub starter: StarterTemplate,
    /// Gewünschtes Aussehen (ADR-0041). Ohne Angabe bekommen Projekte mit
    /// Oberfläche den Standardstil.
    #[serde(default)]
    pub design: Option<DesignChoice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreatedProject {
    pub path: PathBuf,
    pub kind: ProjectKind,
    pub commit: String,
    pub template: Option<Template>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
pub enum CreateError {
    #[error("Gib dem Projekt einen Namen.")]
    EmptyName,
    #[error("Der Name darf keine dieser Zeichen enthalten: < > : \" / \\ | ? *")]
    InvalidName,
    #[error("Der Name ist zu lang (höchstens 100 Zeichen).")]
    NameTooLong,
    #[error("Der Speicherort existiert nicht: {0}")]
    MissingParent(String),
    #[error("Dort gibt es schon einen Ordner mit diesem Namen: {0}")]
    AlreadyExists(String),
    #[error("Für ein Spiel wird Git gebraucht. Installiere zuerst die fehlenden Werkzeuge.")]
    GitMissing,
    #[error("Die Spielvorlage konnte nicht geladen werden: {0}")]
    Template(String),
    #[error("Das Projekt konnte nicht angelegt werden: {0}")]
    Io(String),
    #[error("Das Repository konnte nicht angelegt werden: {0}")]
    Git(String),
}

impl From<std::io::Error> for CreateError {
    fn from(err: std::io::Error) -> Self {
        CreateError::Io(err.to_string())
    }
}

impl From<DesignError> for CreateError {
    fn from(err: DesignError) -> Self {
        CreateError::Io(err.to_string())
    }
}

impl From<git2::Error> for CreateError {
    fn from(err: git2::Error) -> Self {
        CreateError::Git(err.message().to_string())
    }
}

/// Prüft den Projektnamen und gibt ihn bereinigt zurück. Der Name wird auch
/// der Ordnername, deshalb gelten die Regeln aller drei Systeme.
pub fn validate_name(name: &str) -> Result<String, CreateError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CreateError::EmptyName);
    }
    if name.chars().count() > 100 {
        return Err(CreateError::NameTooLong);
    }
    let forbidden = |c: char| c.is_control() || "<>:\"/\\|?*".contains(c);
    if name.chars().any(forbidden) || name == "." || name == ".." || name.ends_with('.') {
        return Err(CreateError::InvalidName);
    }
    Ok(name.to_string())
}

/// Legt das Projekt an. `git` ist das Git-Programm aus der Voraussetzungsprüfung
/// (für Spiele nötig, für Apps nicht). Geht etwas schief, wird der neue Ordner
/// wieder entfernt.
pub fn create_project(
    request: &NewProject,
    runner: &impl DirRunner,
    git: Option<&str>,
    template: &Template,
) -> Result<CreatedProject, CreateError> {
    let name = validate_name(&request.name)?;
    if !request.parent.is_dir() {
        return Err(CreateError::MissingParent(
            request.parent.display().to_string(),
        ));
    }
    let path = request.parent.join(&name);
    if path.exists() {
        return Err(CreateError::AlreadyExists(path.display().to_string()));
    }
    if request.kind == ProjectKind::Game && git.is_none() {
        return Err(CreateError::GitMissing);
    }

    let result = fill_project(request, &name, &path, runner, git, template);
    if result.is_err() && path.exists() {
        // Nur der eben angelegte Ordner wird entfernt.
        let _ = fs::remove_dir_all(&path);
    }
    let commit = result?;
    Ok(CreatedProject {
        path,
        kind: request.kind,
        commit,
        template: (request.kind == ProjectKind::Game).then(|| template.clone()),
    })
}

fn fill_project(
    request: &NewProject,
    name: &str,
    path: &Path,
    runner: &impl DirRunner,
    git: Option<&str>,
    template: &Template,
) -> Result<String, CreateError> {
    let NewProject { kind, starter, .. } = *request;
    match kind {
        ProjectKind::App => {
            fs::create_dir(path)?;
            fs::write(path.join("README.md"), format!("# {name}\n"))?;
            fs::write(path.join(".gitignore"), APP_GITIGNORE)?;
            fs::write(path.join("AGENTS.md"), APP_AGENTS)?;
            write_starter(starter, name, path)?;
            let wanted = request.design.clone();
            if let Some(choice) = wanted.or_else(|| starter.has_ui().then(DesignChoice::default)) {
                design::write(path, &choice)?;
            }
        }
        ProjectKind::Game => {
            clone_template(path, runner, git.unwrap_or("git"), template)?;
            add_agents(path, GAME_AGENTS)?;
            import_agents_into_claude_md(path)?;
        }
    }
    write_marker(path, kind, starter, template)?;
    let message = match kind {
        ProjectKind::App => "chore: Projekt angelegt".to_string(),
        ProjectKind::Game => format!(
            "chore: Spielprojekt aus {} {} angelegt",
            template.name, template.version
        ),
    };
    initial_commit(path, &message)
}

fn clone_template(
    path: &Path,
    runner: &impl DirRunner,
    git: &str,
    template: &Template,
) -> Result<(), CreateError> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let target = path.display().to_string();
    let args = [
        "clone",
        "--quiet",
        "--depth",
        "1",
        "--branch",
        template.version.as_str(),
        "--",
        template.source.as_str(),
        target.as_str(),
    ];
    match runner.run_in(parent, git, &args) {
        Ok(output) if output.success => {}
        Ok(output) => {
            let text = output.stderr.trim();
            let text = if text.is_empty() {
                output.stdout.trim()
            } else {
                text
            };
            return Err(CreateError::Template(
                text.lines().last().unwrap_or("unbekannter Fehler").into(),
            ));
        }
        Err(RunError::NotFound(_)) => return Err(CreateError::GitMissing),
        Err(RunError::Io(message)) => return Err(CreateError::Template(message)),
    }
    if !path.join("CLAUDE.md").is_file() {
        return Err(CreateError::Template(
            "Die Vorlage enthält keine CLAUDE.md.".into(),
        ));
    }
    // Die Historie der Vorlage gehört nicht ins neue Spiel.
    fs::remove_dir_all(path.join(".git"))?;
    Ok(())
}

/// Schreibt die `AGENTS.md` oder hängt den Abschnitt an eine vorhandene an.
fn add_agents(path: &Path, text: &str) -> Result<(), CreateError> {
    let file = path.join("AGENTS.md");
    let content = match fs::read_to_string(&file) {
        Ok(existing) => format!("{}\n\n{text}", existing.trim_end()),
        Err(_) => text.to_string(),
    };
    fs::write(file, content)?;
    Ok(())
}

/// Bindet die `AGENTS.md` in die `CLAUDE.md` der Vorlage ein, damit Claude Code
/// die Zuständigkeiten auch außerhalb von Devwerft lädt.
fn import_agents_into_claude_md(path: &Path) -> Result<(), CreateError> {
    let file = path.join("CLAUDE.md");
    let existing = fs::read_to_string(&file)?;
    if existing.lines().any(|l| l.trim() == "@AGENTS.md") {
        return Ok(());
    }
    fs::write(
        file,
        format!(
            "{}\n\n## Working with ECC\n\nResponsibilities between this studio and ECC:\n\n@AGENTS.md\n",
            existing.trim_end()
        ),
    )?;
    Ok(())
}

#[derive(Serialize)]
struct Marker<'a> {
    schema: u32,
    kind: ProjectKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    starter: Option<StarterTemplate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    template: Option<&'a Template>,
}

fn write_marker(
    path: &Path,
    kind: ProjectKind,
    starter: StarterTemplate,
    template: &Template,
) -> Result<(), CreateError> {
    let dir = path.join(".devwerft");
    fs::create_dir_all(&dir)?;
    let marker = Marker {
        schema: 1,
        kind,
        starter: (kind == ProjectKind::App && starter != StarterTemplate::Blank).then_some(starter),
        template: (kind == ProjectKind::Game).then_some(template),
    };
    let json = serde_json::to_string_pretty(&marker).map_err(|e| CreateError::Io(e.to_string()))?;
    fs::write(dir.join("project.json"), json + "\n")?;
    Ok(())
}

/// Liest die Projektart aus `.devwerft/project.json`, falls vorhanden.
pub fn project_kind(path: &Path) -> Option<ProjectKind> {
    #[derive(Deserialize)]
    struct Partial {
        kind: ProjectKind,
    }
    let text = fs::read_to_string(path.join(".devwerft").join("project.json")).ok()?;
    serde_json::from_str::<Partial>(&text).ok().map(|p| p.kind)
}

fn initial_commit(path: &Path, message: &str) -> Result<String, CreateError> {
    let mut options = RepositoryInitOptions::new();
    options.initial_head("main");
    let repo = Repository::init_opts(path, &options)?;
    let mut index = repo.index()?;
    index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
    index.write()?;
    let tree = repo.find_tree(index.write_tree()?)?;
    // Ohne eingerichtete Git-Identität zeichnet Devwerft den ersten Commit selbst.
    let signature = repo
        .signature()
        .or_else(|_| Signature::now("DEVwerft", "devwerft@localhost"))?;
    let id = repo.commit(Some("HEAD"), &signature, &signature, message, &tree, &[])?;
    Ok(id.to_string())
}

const APP_GITIGNORE: &str = "\
# Abhängigkeiten und Build-Ausgaben
node_modules/
target/
dist/
build/
.venv/

# Lokale Geheimnisse
.env
.env.*

# Systemdateien
.DS_Store
Thumbs.db
";

const APP_AGENTS: &str = "\
# AGENTS.md

This project follows the Everything Claude Code (ECC) way of working.

1. Plan first: goal, phases, risks and acceptance criteria before editing code.
2. Search first: check the codebase and existing packages before writing new code.
3. Test-driven: RED, GREEN, REFACTOR. New code has at least 80 % test coverage.
4. Review your own diff and fix every CRITICAL or HIGH finding before finishing.
5. Verification loop before every hand-off: build, lint, type check, tests, secret scan.
6. Never commit secrets. Conventional commits, feature branches, pull requests against `main`.
";

const GAME_AGENTS: &str = "\
# AGENTS.md

This game was created by DEVwerft from Claude Code Game Studios (the studio).
Everything Claude Code (ECC) is installed for the user and always active. Both
apply; this file decides who leads where.

## The studio leads

Game idea, game design (GDDs, art bible, design system), engine choice and setup,
prototypes, assets, levels, narrative, balancing, playtests, game builds and game
releases. Use the studio's skills and agents in `.claude/` for this work and follow
its collaboration protocol in `CLAUDE.md`.

- `design-system`: always use the studio's version. Read
  `.claude/skills/design-system/SKILL.md` in this project, even if a user-level skill
  with the same name exists.

## ECC leads

Planning of code changes, search first, test-driven development, code review
(`code-review` means ECC's review), security checks, the verification loop
(build, lint, type check, tests, secret scan), Git workflow and repository care.

## When both apply

- The stricter rule wins.
- Hooks from both stay active. Neither side turns the other off.
- Questions to the user go at the end of your answer. The answer arrives when the
  session is continued; act on nothing that was not answered.
";
