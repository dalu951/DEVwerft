//! Erkenntnisse aus ECC lesen und für alle Projekte freigeben.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::ecc::{CommandOutput, CommandRunner, RunError};

/// Für ein Projekt oder für alle Projekte gelernt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InsightScope {
    Project,
    Global,
}

/// Eine gelernte Erkenntnis: wann sie gilt und was der Agent dann tut.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Insight {
    pub id: String,
    /// Wann die Erkenntnis greift (z. B. „when writing new functions“).
    pub trigger: String,
    /// Was der Agent dann tun soll.
    pub action: String,
    /// Sicherheit zwischen 0 und 1.
    pub confidence: f32,
    pub domain: Option<String>,
    pub scope: InsightScope,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LearningError {
    #[error(
        "Das Lernen ist auf diesem Rechner noch nicht eingerichtet. Starte einmal eine Sitzung, dann richtet Devwerft es ein."
    )]
    NotInstalled,
    #[error("Python 3 fehlt. Das Lernen braucht Python 3.")]
    NoPython,
    #[error("{0}")]
    Failed(String),
}

/// Zugang zu den Erkenntnissen über `instinct-cli.py` von ECC.
pub struct Learning<'a, R: CommandRunner> {
    runner: &'a R,
    script: Option<PathBuf>,
}

impl<'a, R: CommandRunner> Learning<'a, R> {
    /// `script` ist das Werkzeug von ECC (siehe [`Learning::locate_script`]).
    pub fn new(runner: &'a R, script: Option<PathBuf>) -> Self {
        Self { runner, script }
    }

    /// Sucht `instinct-cli.py` im global installierten ECC-Paket und in den
    /// Skills von Claude Code.
    pub fn locate_script(package_root: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
        let tail = Path::new("skills/continuous-learning-v2/scripts/instinct-cli.py");
        let candidates = package_root
            .map(|root| root.join(tail))
            .into_iter()
            .chain(home.map(|home| home.join(".claude").join(tail)));
        candidates.into_iter().find(|path| path.is_file())
    }

    /// Alle Erkenntnisse, die für `project` gelten (eigene und allgemeine).
    pub fn insights(&self, project: &Path) -> Result<Vec<Insight>, LearningError> {
        let output = self.cli(project, &["export", "--scope", "all"])?;
        if !output.success {
            // „No instincts to export.“ endet mit Code 1: noch nichts gelernt.
            if output.stdout.contains("No instincts") {
                return Ok(Vec::new());
            }
            return Err(failure(&output));
        }
        Ok(parse_export(&output.stdout))
    }

    /// Gibt eine Projekt-Erkenntnis für alle Projekte frei.
    pub fn promote(&self, project: &Path, id: &str) -> Result<(), LearningError> {
        if id.is_empty() || id.starts_with('-') {
            return Err(LearningError::Failed("Ungültige Erkenntnis.".into()));
        }
        let output = self.cli(project, &["promote", id, "--force"])?;
        if output.success {
            Ok(())
        } else {
            Err(failure(&output))
        }
    }

    fn cli(&self, project: &Path, args: &[&str]) -> Result<CommandOutput, LearningError> {
        let script = self.script.as_ref().ok_or(LearningError::NotInstalled)?;
        let script = script.to_string_lossy();
        let mut full = vec![script.as_ref()];
        full.extend_from_slice(args);
        // ECC ordnet Erkenntnisse über CLAUDE_PROJECT_DIR dem Projekt zu,
        // genauso wie die Hooks in einer Sitzung.
        let project_dir = project.to_string_lossy();
        let env = [("CLAUDE_PROJECT_DIR", project_dir.as_ref())];
        self.runner
            .run_env(Some(project), &env, python(), &full)
            .map_err(|err| match err {
                RunError::NotFound(_) => LearningError::NoPython,
                RunError::Io(message) | RunError::TimedOut(message) => {
                    LearningError::Failed(message)
                }
            })
    }
}

fn python() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

fn failure(output: &CommandOutput) -> LearningError {
    let text = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    LearningError::Failed(if text.is_empty() {
        "Die Erkenntnisse konnten nicht gelesen werden.".into()
    } else {
        text.to_string()
    })
}

/// Liest die Ausgabe von `instinct-cli.py export`: je Erkenntnis ein Kopf
/// zwischen zwei `---`-Zeilen, danach der Text mit dem Abschnitt `## Action`.
pub fn parse_export(text: &str) -> Vec<Insight> {
    let mut insights = Vec::new();
    let mut head: Vec<&str> = Vec::new();
    let mut body: Vec<&str> = Vec::new();
    let mut in_head = false;
    let mut started = false;

    for line in text.lines() {
        if line.trim() == "---" {
            if in_head {
                in_head = false;
            } else {
                if started {
                    insights.extend(build(&head, &body));
                }
                started = true;
                in_head = true;
                head.clear();
                body.clear();
            }
        } else if in_head {
            head.push(line);
        } else if started {
            body.push(line);
        }
    }
    if started {
        insights.extend(build(&head, &body));
    }
    insights
}

fn build(head: &[&str], body: &[&str]) -> Option<Insight> {
    let field = |name: &str| {
        head.iter().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key.trim() == name).then(|| unquote(value.trim()))
        })
    };
    let id = field("id").filter(|id| !id.is_empty())?;
    let trigger = field("trigger").unwrap_or_default();
    let confidence = field("confidence")
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    let scope = match field("scope").as_deref() {
        Some("global") => InsightScope::Global,
        _ => InsightScope::Project,
    };
    let action = action_text(body);
    Some(Insight {
        action: if action.is_empty() {
            id.replace('-', " ")
        } else {
            action
        },
        id,
        trigger,
        confidence,
        domain: field("domain").filter(|d| !d.is_empty()),
        scope,
    })
}

fn unquote(value: &str) -> String {
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        value[1..value.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else if value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'') {
        value[1..value.len() - 1].replace("''", "'")
    } else {
        value.to_string()
    }
}

/// Der Text unter `## Action`, sonst der erste Absatz ohne Überschrift.
fn action_text(body: &[&str]) -> String {
    let mut in_action = false;
    let mut action = Vec::new();
    for line in body {
        let trimmed = line.trim();
        if let Some(heading) = trimmed.strip_prefix("## ") {
            if in_action {
                break;
            }
            in_action = heading.trim().eq_ignore_ascii_case("action");
        } else if in_action && !trimmed.is_empty() {
            action.push(trimmed);
        }
    }
    if action.is_empty() {
        action = body
            .iter()
            .map(|line| line.trim())
            .skip_while(|line| line.is_empty() || line.starts_with('#'))
            .take_while(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
    }
    action.join(" ")
}
