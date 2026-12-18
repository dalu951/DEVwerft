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
         version: 2\nupdates:\n",
    );
    for (ecosystem, dir) in entries {
        content.push_str(&format!(
            "  - package-ecosystem: \"{ecosystem}\"\n    directory: \"{dir}\"\n    schedule:\n      interval: \"weekly\"\n    groups:\n      kleine-updates:\n        update-types: [\"minor\", \"patch\"]\n"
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
    }

    #[test]
    fn andere_dienste_bekommen_renovate() {
        let file = dependency_ci(&[project(Ecosystem::Go, "")], ForgeFlavor::Other, false);
        assert_eq!(file.path, "renovate.json");
        let json: serde_json::Value = serde_json::from_str(&file.content).unwrap();
        assert_eq!(json["extends"][0], "config:recommended");
    }
}
