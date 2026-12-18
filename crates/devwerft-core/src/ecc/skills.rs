//! Skill-Browser: listet die Skills aus dem ECC-Katalog, zeigt, welche in einem
//! Harness installiert sind, und installiert oder entfernt sie. Alles läuft über
//! die offiziellen Befehle von `ecc-universal` (ADR-0003, ADR-0007). Devwerft
//! kopiert und löscht selbst keine ECC-Dateien.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::runner::{CommandOutput, CommandRunner, RunError};

/// Harnesses, deren ECC-Installation im Benutzerverzeichnis liegt. Projektbezogene
/// Ziele (z. B. `claude-project`, `cursor`) hängen vom Arbeitsverzeichnis ab und
/// kommen mit der Repo-Ansicht.
pub const HOME_TARGETS: &[&str] = &["claude", "codex", "opencode", "qwen", "hermes", "openclaw"];

/// Module, die ECC bei jeder Installation selbst ergänzt.
const AUTO_MODULES: &[&str] = &["platform-configs"];

const HOOK_RUNTIME_MODULE: &str = "hooks-runtime";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skill {
    /// Katalog-ID, z. B. `skill:api-design`.
    pub id: String,
    /// Verzeichnisname, z. B. `api-design`.
    pub name: String,
    pub description: String,
    /// Herkunft laut `SKILL.md` (`metadata.origin`), meist `ECC`.
    pub origin: Option<String>,
    pub module_ids: Vec<String>,
    pub installed: bool,
    /// Andere Skills im selben ECC-Modul. Sie werden gemeinsam installiert und
    /// entfernt.
    pub bundled_with: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillOverview {
    pub target: String,
    /// ECC-Version der vorhandenen Installation in diesem Harness.
    pub ecc_version: Option<String>,
    pub skills: Vec<Skill>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RemovalPlan {
    pub target: String,
    pub skill: String,
    pub removed_modules: Vec<String>,
    /// Weitere Skills, die mit dem Modul verschwinden.
    pub also_removed: Vec<String>,
    /// Module, die nach dem Entfernen neu installiert werden.
    pub remaining_modules: Vec<String>,
    pub hooks_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SkillError {
    #[error("ECC ist nicht installiert oder der Befehl `ecc` wurde nicht gefunden")]
    EccMissing,
    #[error("Unbekanntes Harness: {0}")]
    InvalidTarget(String),
    #[error("Skill nicht im ECC-Katalog: {0}")]
    UnknownSkill(String),
    #[error("Skill ist nicht installiert: {0}")]
    NotInstalled(String),
    #[error("{what} war nicht lesbar: {reason}")]
    Unreadable { what: String, reason: String },
    #[error("{step} ist fehlgeschlagen: {message}")]
    Failed { step: String, message: String },
}

pub struct SkillBrowser<'a, R: CommandRunner> {
    runner: &'a R,
    package_root: Option<PathBuf>,
}

impl<'a, R: CommandRunner> SkillBrowser<'a, R> {
    pub fn new(runner: &'a R) -> Self {
        Self {
            runner,
            package_root: None,
        }
    }

    /// Verzeichnis des installierten `ecc-universal`-Pakets. Daraus werden die
    /// Beschreibungen aus `skills/<name>/SKILL.md` gelesen.
    pub fn with_package_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.package_root = Some(root.into());
        self
    }

    pub fn overview(&self, target: &str) -> Result<SkillOverview, SkillError> {
        let target = checked_target(target)?;
        let catalog = self.catalog()?;
        let state = self.installed(target)?;
        let skills = build_skills(&catalog, target, &state, self.package_root.as_deref());
        Ok(SkillOverview {
            target: target.to_string(),
            ecc_version: state.version,
            skills,
        })
    }

    pub fn install(&self, target: &str, skill_id: &str) -> Result<(), SkillError> {
        let target = checked_target(target)?;
        let catalog = self.catalog()?;
        let entry = find_skill(&catalog, target, skill_id)?;
        let name = skill_name(&entry.id).to_string();
        self.run_ecc(
            "ecc install",
            &["install", "--target", target, "--skills", &name, "--json"],
        )
    }

    pub fn removal_plan(&self, target: &str, skill_id: &str) -> Result<RemovalPlan, SkillError> {
        let target = checked_target(target)?;
        let catalog = self.catalog()?;
        let state = self.installed(target)?;
        let entry = find_skill(&catalog, target, skill_id)?;
        if !is_installed(entry, &state.modules) {
            return Err(SkillError::NotInstalled(skill_id.to_string()));
        }
        let removed: BTreeSet<&str> = entry.module_ids.iter().map(String::as_str).collect();
        let mut also_removed: Vec<String> = catalog
            .iter()
            .filter(|c| c.id != entry.id && c.targets.iter().any(|t| t == target))
            .filter(|c| c.module_ids.iter().any(|m| removed.contains(m.as_str())))
            .filter(|c| is_installed(c, &state.modules))
            .map(|c| skill_name(&c.id).to_string())
            .collect();
        also_removed.sort();
        let remaining_modules: Vec<String> = state
            .modules
            .iter()
            .filter(|m| !removed.contains(m.as_str()))
            .cloned()
            .collect();
        let hooks_enabled = remaining_modules.iter().any(|m| m == HOOK_RUNTIME_MODULE);
        Ok(RemovalPlan {
            target: target.to_string(),
            skill: entry.id.clone(),
            removed_modules: removed.into_iter().map(String::from).collect(),
            also_removed,
            remaining_modules,
            hooks_enabled,
        })
    }

    /// ECC kann einzelne Skills nicht deinstallieren. Deshalb: Restinstallation
    /// trocken prüfen, Harness über ECC deinstallieren, Rest neu installieren.
    pub fn remove(&self, target: &str, skill_id: &str) -> Result<RemovalPlan, SkillError> {
        let plan = self.removal_plan(target, skill_id)?;
        let target = plan.target.as_str();
        let modules = plan
            .remaining_modules
            .iter()
            .filter(|m| !AUTO_MODULES.contains(&m.as_str()))
            .count();
        let reinstall = (modules > 0).then(|| reinstall_args(&plan));

        if let Some(args) = &reinstall {
            let mut dry: Vec<&str> = args.iter().map(String::as_str).collect();
            dry.push("--dry-run");
            dry.push("--json");
            self.run_ecc("ecc install (Probelauf)", &dry)?;
        }

        self.run_ecc(
            "ecc uninstall",
            &["uninstall", "--target", target, "--json"],
        )?;

        if let Some(args) = &reinstall {
            let mut real: Vec<&str> = args.iter().map(String::as_str).collect();
            real.push("--json");
            self.run_ecc("ecc install", &real).map_err(|err| match err {
                SkillError::Failed { step, message } => SkillError::Failed {
                    step,
                    message: format!(
                        "{message}\nDie übrigen ECC-Inhalte fehlen jetzt. Nachholen mit: ecc {}",
                        args.join(" ")
                    ),
                },
                other => other,
            })?;
        }
        Ok(plan)
    }

    fn catalog(&self) -> Result<Vec<CatalogComponent>, SkillError> {
        let output = self.run_json(
            "ecc catalog",
            &["catalog", "components", "--family", "skill", "--json"],
        )?;
        serde_json::from_str::<Catalog>(&output.stdout)
            .map(|c| c.components)
            .map_err(|err| SkillError::Unreadable {
                what: "Der ECC-Katalog".into(),
                reason: err.to_string(),
            })
    }

    fn installed(&self, target: &str) -> Result<InstalledState, SkillError> {
        let output = self.run_json(
            "ecc list-installed",
            &["list-installed", "--target", target, "--json"],
        )?;
        parse_installed(&output.stdout).map_err(|err| SkillError::Unreadable {
            what: "Der Installationsstand".into(),
            reason: err.to_string(),
        })
    }

    fn run_json(&self, step: &str, args: &[&str]) -> Result<CommandOutput, SkillError> {
        let output = self.runner.run("ecc", args).map_err(|err| match err {
            RunError::NotFound(_) => SkillError::EccMissing,
            RunError::Io(message) => SkillError::Failed {
                step: step.into(),
                message,
            },
        })?;
        if output.success {
            Ok(output)
        } else {
            Err(SkillError::Failed {
                step: step.into(),
                message: failure_message(&output),
            })
        }
    }

    fn run_ecc(&self, step: &str, args: &[&str]) -> Result<(), SkillError> {
        self.run_json(step, args).map(|_| ())
    }
}

/// Findet das global installierte `ecc-universal`-Paket über `npm root -g`.
/// Ohne Treffer zeigt der Browser die kürzeren Katalogbeschreibungen.
pub fn locate_package_root<R: CommandRunner>(runner: &R) -> Option<PathBuf> {
    let output = runner.run("npm", &["root", "-g"]).ok()?;
    if !output.success {
        return None;
    }
    let root = PathBuf::from(output.stdout.trim()).join("ecc-universal");
    root.join("skills").is_dir().then_some(root)
}

fn reinstall_args(plan: &RemovalPlan) -> Vec<String> {
    vec![
        "install".into(),
        "--target".into(),
        plan.target.clone(),
        "--modules".into(),
        plan.remaining_modules.join(","),
        if plan.hooks_enabled {
            "--enable-hooks".into()
        } else {
            "--no-hooks".into()
        },
    ]
}

fn failure_message(output: &CommandOutput) -> String {
    let text = if output.stderr.trim().is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    let text = text.trim();
    if text.is_empty() {
        "ECC hat ohne Meldung abgebrochen.".into()
    } else {
        text.to_string()
    }
}

fn checked_target(target: &str) -> Result<&str, SkillError> {
    HOME_TARGETS
        .iter()
        .copied()
        .find(|t| *t == target)
        .ok_or_else(|| SkillError::InvalidTarget(target.to_string()))
}

fn find_skill<'c>(
    catalog: &'c [CatalogComponent],
    target: &str,
    skill_id: &str,
) -> Result<&'c CatalogComponent, SkillError> {
    catalog
        .iter()
        .find(|c| c.id == skill_id && c.targets.iter().any(|t| t == target))
        .filter(|c| is_safe_name(skill_name(&c.id)))
        .ok_or_else(|| SkillError::UnknownSkill(skill_id.to_string()))
}

/// Skill-Namen werden als Argument übergeben. Nur Kleinbuchstaben, Ziffern und
/// Bindestriche, damit ein Katalogeintrag nie als Option gelesen wird.
fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn skill_name(id: &str) -> &str {
    id.strip_prefix("skill:").unwrap_or(id)
}

fn is_installed(entry: &CatalogComponent, modules: &BTreeSet<String>) -> bool {
    !entry.module_ids.is_empty() && entry.module_ids.iter().all(|m| modules.contains(m))
}

fn build_skills(
    catalog: &[CatalogComponent],
    target: &str,
    state: &InstalledState,
    package_root: Option<&Path>,
) -> Vec<Skill> {
    let available: Vec<&CatalogComponent> = catalog
        .iter()
        .filter(|c| c.targets.iter().any(|t| t == target))
        .filter(|c| is_safe_name(skill_name(&c.id)))
        .collect();

    let mut by_module: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in &available {
        for m in &c.module_ids {
            by_module.entry(m).or_default().push(skill_name(&c.id));
        }
    }

    let mut skills: Vec<Skill> = available
        .iter()
        .map(|c| {
            let name = skill_name(&c.id);
            let doc = package_root.and_then(|root| read_skill_doc(root, name));
            let bundled: BTreeSet<&str> = c
                .module_ids
                .iter()
                .flat_map(|m| by_module.get(m.as_str()).into_iter().flatten())
                .copied()
                .filter(|other| *other != name)
                .collect();
            Skill {
                id: c.id.clone(),
                name: name.to_string(),
                description: doc
                    .as_ref()
                    .and_then(|d| d.description.clone())
                    .unwrap_or_else(|| c.description.clone()),
                origin: doc.and_then(|d| d.origin),
                module_ids: c.module_ids.clone(),
                installed: is_installed(c, &state.modules),
                bundled_with: bundled.into_iter().map(String::from).collect(),
            }
        })
        .collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills
}

// ---------- Datenformate von ecc-universal 2.2.x ----------

#[derive(Debug, Deserialize)]
struct Catalog {
    #[serde(default)]
    components: Vec<CatalogComponent>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogComponent {
    id: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    module_ids: Vec<String>,
    #[serde(default)]
    targets: Vec<String>,
}

#[derive(Debug, Default)]
struct InstalledState {
    modules: BTreeSet<String>,
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct InstalledList {
    #[serde(default)]
    records: Vec<InstalledRecord>,
}

#[derive(Debug, Deserialize)]
struct InstalledRecord {
    #[serde(default)]
    exists: bool,
    #[serde(default)]
    state: Option<InstallState>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallState {
    #[serde(default)]
    source: Option<InstallSource>,
    #[serde(default)]
    operations: Vec<InstallOperation>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallSource {
    #[serde(default)]
    repo_version: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallOperation {
    #[serde(default)]
    module_id: String,
}

fn parse_installed(json: &str) -> Result<InstalledState, serde_json::Error> {
    let list: InstalledList = serde_json::from_str(json)?;
    let mut state = InstalledState::default();
    for record in list.records.into_iter().filter(|r| r.exists) {
        let Some(install) = record.state else {
            continue;
        };
        if state.version.is_none() {
            state.version = install.source.and_then(|s| s.repo_version);
        }
        state.modules.extend(
            install
                .operations
                .into_iter()
                .map(|o| o.module_id)
                .filter(|m| !m.is_empty()),
        );
    }
    Ok(state)
}

// ---------- SKILL.md ----------

#[derive(Debug, Default, PartialEq, Eq)]
struct SkillDoc {
    description: Option<String>,
    origin: Option<String>,
}

fn read_skill_doc(package_root: &Path, name: &str) -> Option<SkillDoc> {
    let path = package_root.join("skills").join(name).join("SKILL.md");
    let text = std::fs::read_to_string(path).ok()?;
    Some(parse_front_matter(&text))
}

/// Liest die zwei Felder, die der Browser braucht, aus dem YAML-Kopf. Bewusst
/// ohne YAML-Bibliothek: ECC schreibt beide Felder einzeilig.
fn parse_front_matter(text: &str) -> SkillDoc {
    let mut doc = SkillDoc::default();
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return doc;
    }
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix("description:") {
            doc.description = clean_value(value);
        } else if let Some(value) = line.trim_start().strip_prefix("origin:")
            && line.starts_with(' ')
        {
            doc.origin = clean_value(value);
        }
    }
    doc
}

fn clean_value(raw: &str) -> Option<String> {
    let value = raw.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value)
        .trim();
    (!value.is_empty() && value != ">" && value != "|").then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_mit_und_ohne_anfuehrungszeichen() {
        let doc = parse_front_matter(
            "---\nname: x\ndescription: \"Mit: Doppelpunkt\"\nmetadata:\n  origin: ECC\n---\n# Titel\ndescription: nicht hier\n",
        );
        assert_eq!(doc.description.as_deref(), Some("Mit: Doppelpunkt"));
        assert_eq!(doc.origin.as_deref(), Some("ECC"));

        let doc = parse_front_matter("---\ndescription: 'einfach'\n---\n");
        assert_eq!(doc.description.as_deref(), Some("einfach"));
        assert_eq!(doc.origin, None);
    }

    #[test]
    fn ohne_front_matter_oder_mit_blockwert_bleibt_leer() {
        assert_eq!(parse_front_matter("# Nur Text"), SkillDoc::default());
        assert_eq!(
            parse_front_matter("---\ndescription: >\n  lang\n---\n").description,
            None
        );
    }

    #[test]
    fn origin_auf_oberster_ebene_wird_ignoriert() {
        let doc = parse_front_matter("---\norigin: fremd\n---\n");
        assert_eq!(doc.origin, None);
    }

    #[test]
    fn unsichere_namen_werden_erkannt() {
        assert!(is_safe_name("api-design"));
        assert!(is_safe_name("continuous-learning-v2"));
        assert!(!is_safe_name("--help"));
        assert!(!is_safe_name("a b"));
        assert!(!is_safe_name("../x"));
        assert!(!is_safe_name(""));
    }

    #[test]
    fn fehlermeldung_faellt_auf_stdout_und_standardtext_zurueck() {
        let out = |stdout: &str, stderr: &str| CommandOutput {
            success: false,
            stdout: stdout.into(),
            stderr: stderr.into(),
        };
        assert_eq!(failure_message(&out("aus stdout\n", "  ")), "aus stdout");
        assert_eq!(
            failure_message(&out("", "")),
            "ECC hat ohne Meldung abgebrochen."
        );
    }

    #[test]
    fn nicht_vorhandene_eintraege_zaehlen_nicht() {
        let state = parse_installed(
            r#"{"records":[{"exists":false,"state":{"operations":[{"moduleId":"x"}]}},{"exists":true}]}"#,
        )
        .unwrap();
        assert!(state.modules.is_empty());
        assert_eq!(state.version, None);
    }
}
