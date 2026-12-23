//! Konfiguration für die CI des Nutzers, damit Abhängigkeiten auch ohne
//! laufendes Devwerft aktuell bleiben. GitHub bringt Dependabot mit, für
//! Gitea/Forgejo, GitLab und Bitbucket ist Renovate der verbreitete Weg.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::ecosystem::{Ecosystem, Project};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForgeFlavor {
    GitHub,
    /// Gitea, Forgejo, GitLab, Bitbucket und andere: Renovate.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CiFile {
    /// Pfad relativ zur Repository-Wurzel.
    pub path: String,
    pub content: String,
}

/// Erzeugt die Konfiguration für wöchentliche Aktualisierungs-PRs.
pub fn dependency_ci(projects: &[Project], flavor: ForgeFlavor, has_workflows: bool) -> CiFile {
    match flavor {
        ForgeFlavor::GitHub => dependabot(projects, has_workflows),
        ForgeFlavor::Other => renovate(),
    }
}

/// CI-System für den Sicherheits-Scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CiSystem {
    /// GitHub Actions sowie Gitea und Forgejo Actions (gleiche Syntax, beide lesen `.github/workflows`).
    Actions,
    GitLab,
}

const OSV: &str = "go run github.com/google/osv-scanner/v2/cmd/osv-scanner@latest scan source -r .";
const GITLEAKS: &str = "go run github.com/zricethezav/gitleaks/v8@latest git --redact -v .";

/// Wöchentlicher und bei jedem PR laufender Sicherheits-Scan: Schwachstellen
/// mit OSV-Scanner, Geheimnisse im gesamten Verlauf mit gitleaks.
pub fn security_ci(system: CiSystem) -> CiFile {
    match system {
        CiSystem::Actions => CiFile {
            path: ".github/workflows/sicherheit.yml".to_string(),
            content: format!(
                "# Von Devwerft erzeugt: Sicherheits-Scan bei jedem PR und jeden Montag.\n\
                 name: Sicherheit\n\
                 on:\n  push:\n    branches: [main]\n  pull_request:\n  schedule:\n    - cron: \"0 5 * * 1\"\n\
                 permissions:\n  contents: read\n\
                 jobs:\n  scan:\n    runs-on: ubuntu-latest\n    steps:\n\
                 \x20     - uses: actions/checkout@v4\n        with:\n          fetch-depth: 0\n\
                 \x20     - uses: actions/setup-go@v5\n        with:\n          go-version: stable\n\
                 \x20     - name: Schwachstellen in Abhängigkeiten\n        run: {OSV}\n\
                 \x20     - name: Zugangsdaten im Verlauf\n        run: {GITLEAKS}\n"
            ),
        },
        CiSystem::GitLab => CiFile {
            path: ".gitlab/sicherheit.yml".to_string(),
            content: format!(
                "# Von Devwerft erzeugt. Einbinden in .gitlab-ci.yml mit:\n\
                 #   include:\n#     - local: .gitlab/sicherheit.yml\n\
                 sicherheit:\n  image: golang:latest\n  variables:\n    GIT_DEPTH: \"0\"\n\
                 \x20 rules:\n    - if: $CI_PIPELINE_SOURCE == \"merge_request_event\"\n\
                 \x20   - if: $CI_PIPELINE_SOURCE == \"schedule\"\n\
                 \x20   - if: $CI_COMMIT_BRANCH == $CI_DEFAULT_BRANCH\n\
                 \x20 script:\n    - {OSV}\n    - {GITLEAKS}\n"
            ),
        },
    }
}

fn dependabot(projects: &[Project], has_workflows: bool) -> CiFile {
    let mut entries: BTreeSet<(&str, String)> = projects
        .iter()
        .filter_map(|p| dependabot_name(p.ecosystem).map(|name| (name, format!("/{}", p.dir))))
        .collect();
    if has_workflows {
        entries.insert(("github-actions", "/".to_string()));
    }
    let mut content = String::from(
        "# Von Devwerft erzeugt: wöchentliche PRs für Abhängigkeiten.\n\
         # Kleine Aktualisierungen werden gebündelt, damit wenige PRs entstehen.\n\
         # Neue Versionen warten drei Tage, Sicherheitskorrekturen nicht.\n\
         version: 2\nupdates:\n",
    );
    for (ecosystem, dir) in entries {
        content.push_str(&format!(
            "  - package-ecosystem: \"{ecosystem}\"\n    directory: \"{dir}\"\n    schedule:\n      interval: \"weekly\"\n    cooldown:\n      default-days: 3\n    groups:\n      kleine-updates:\n        update-types: [\"minor\", \"patch\"]\n"
        ));
    }
    CiFile {
        path: ".github/dependabot.yml".to_string(),
        content,
    }
}

fn dependabot_name(ecosystem: Ecosystem) -> Option<&'static str> {
    Some(match ecosystem {
        Ecosystem::Cargo => "cargo",
        Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn => "npm",
        Ecosystem::Go => "gomod",
        Ecosystem::Python => "pip",
        Ecosystem::Composer => "composer",
        Ecosystem::Bundler => "bundler",
    })
}

fn renovate() -> CiFile {
    CiFile {
        path: "renovate.json".to_string(),
        content: r#"{
  "$schema": "https://docs.renovatebot.com/renovate-schema.json",
  "extends": ["config:recommended"],
  "schedule": ["before 6am on monday"],
  "minimumReleaseAge": "3 days",
  "packageRules": [
    {
      "groupName": "kleine Aktualisierungen",
      "matchUpdateTypes": ["minor", "patch"]
    }
  ]
}
"#
        .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(ecosystem: Ecosystem, dir: &str) -> Project {
        Project {
            ecosystem,
            dir: dir.to_string(),
        }
    }

    #[test]
    fn dependabot_enthaelt_jedes_oekosystem_einmal() {
        let file = dependency_ci(
            &[
                project(Ecosystem::Cargo, ""),
                project(Ecosystem::Npm, ""),
                project(Ecosystem::Pnpm, "web"),
            ],
            ForgeFlavor::GitHub,
            true,
        );
        assert_eq!(file.path, ".github/dependabot.yml");
        assert!(
            file.content
                .contains("package-ecosystem: \"cargo\"\n    directory: \"/\"")
        );
        assert!(
            file.content
                .contains("package-ecosystem: \"npm\"\n    directory: \"/web\"")
        );
        assert!(file.content.contains("github-actions"));
        assert_eq!(file.content.matches("package-ecosystem").count(), 4);
        assert_eq!(file.content.matches("default-days: 3").count(), 4);
    }

    #[test]
    fn sicherheits_workflow_fuer_actions() {
        let file = security_ci(CiSystem::Actions);
        assert_eq!(file.path, ".github/workflows/sicherheit.yml");
        assert!(file.content.contains("fetch-depth: 0"));
        assert!(file.content.contains("osv-scanner"));
        assert!(file.content.contains("gitleaks"));
        assert!(
            file.content
                .contains("\n      - uses: actions/checkout@v4\n")
        );
    }

    #[test]
    fn sicherheits_job_fuer_gitlab() {
        let file = security_ci(CiSystem::GitLab);
        assert_eq!(file.path, ".gitlab/sicherheit.yml");
        assert!(file.content.contains("\n  script:\n    - go run"));
        assert!(
            file.content
                .contains("\n    - if: $CI_PIPELINE_SOURCE == \"schedule\"\n")
        );
    }

    #[test]
    fn andere_dienste_bekommen_renovate() {
        let file = dependency_ci(&[project(Ecosystem::Go, "")], ForgeFlavor::Other, false);
        assert_eq!(file.path, "renovate.json");
        let json: serde_json::Value = serde_json::from_str(&file.content).unwrap();
        assert_eq!(json["extends"][0], "config:recommended");
        assert_eq!(json["minimumReleaseAge"], "3 days");
    }
}
