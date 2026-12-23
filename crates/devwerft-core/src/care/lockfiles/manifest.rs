//! Woran man erkennt, dass etwas ungeprüft bleibt: Manifeste mit
//! Abhängigkeiten und Dateien von Paketverwaltungen, die DEVwerft nicht liest.

use std::collections::BTreeSet;

use toml_edit::{DocumentMut, Item, TableLike};

use super::python::normalize;
use super::{FORMATS, Family};

/// Was ein Manifest an festgeschriebenen Versionen braucht.
pub(super) struct Need {
    pub family: Family,
    /// Namen, die eine Sperrdatei kennen muss, um das Manifest abzudecken.
    pub names: BTreeSet<String>,
    /// Name dieses Pakets, wenn andere im Projekt es ohne Version nutzen können.
    pub member: Option<String>,
    /// Eine Sperrdatei weiter oben kann mit gelten.
    pub shared: bool,
    /// Wurzel eines Arbeitsbereichs, dessen Mitglieder keine eigene Sperrdatei haben.
    pub workspace: bool,
}

/// Liest ein bekanntes Manifest, `None` ohne Abhängigkeiten.
pub(super) fn needs(file: &str, read: impl FnOnce() -> Option<String>) -> Option<Need> {
    match file {
        "package.json" => package_json(&read()?),
        "Cargo.toml" => cargo_toml(&read()?),
        "pyproject.toml" => pyproject(&read()?),
        "Pipfile" => simple(Family::Python, read()?.contains("[packages]")),
        "setup.py" | "setup.cfg" => simple(Family::Python, read()?.contains("install_requires")),
        "composer.json" => composer_json(&read()?),
        "Gemfile" | "gems.rb" => simple(
            Family::Ruby,
            read()?.lines().any(|l| {
                let line = l.trim_start();
                line.starts_with("gem ") || line.starts_with("gem(") || line.starts_with("gemspec")
            }),
        ),
        _ => None,
    }
}

/// Manifest, dessen Paketnamen sich nicht ohne Weiteres lesen lassen: Nur eine
/// Sperrdatei im selben Ordner deckt es ab.
fn simple(family: Family, used: bool) -> Option<Need> {
    used.then(|| Need {
        family,
        names: ["*".to_string()].into(),
        member: None,
        shared: false,
        workspace: false,
    })
}

fn package_json(text: &str) -> Option<Need> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let local = ["workspace:", "file:", "link:", "portal:", "jsr:"];
    let names = ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|key| json[key].as_object())
        .flatten()
        .filter_map(|(name, range)| {
            let range = range.as_str().unwrap_or_default();
            if local.iter().any(|start| range.starts_with(start)) {
                return None;
            }
            let real = range.strip_prefix("npm:").map(|alias| {
                super::split_spec(alias)
                    .map_or(alias, |(real, _)| real)
                    .to_string()
            });
            Some(real.unwrap_or_else(|| name.clone()))
        })
        .collect();
    Some(Need {
        family: Family::Node,
        names,
        member: json["name"].as_str().map(Into::into),
        shared: true,
        workspace: json.get("workspaces").is_some(),
    })
}

fn cargo_toml(text: &str) -> Option<Need> {
    let doc: DocumentMut = text.parse().ok()?;
    let workspace = doc.contains_key("workspace");
    let uses = |table: &dyn TableLike| {
        ["dependencies", "dev-dependencies", "build-dependencies"]
            .iter()
            .any(|key| filled(table.get(key)))
    };
    let targets = doc
        .get("target")
        .and_then(Item::as_table_like)
        .is_some_and(|t| t.iter().any(|(_, v)| v.as_table_like().is_some_and(uses)));
    if !workspace && !targets && !uses(doc.as_table()) {
        return None;
    }
    // Mitglieder stehen selbst in der gemeinsamen Cargo.lock.
    let name = doc.get("package").and_then(|p| p.get("name"));
    Some(Need {
        family: Family::Cargo,
        names: name
            .and_then(Item::as_str)
            .map(Into::into)
            .into_iter()
            .collect(),
        member: None,
        shared: true,
        workspace,
    })
}

fn pyproject(text: &str) -> Option<Need> {
    let doc: DocumentMut = text.parse().ok()?;
    let mut names = BTreeSet::new();
    let mut take = |list: Option<&Item>| {
        for entry in list.and_then(Item::as_array).into_iter().flatten() {
            let Some(text) = entry.as_str() else { continue };
            let name: String = text
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
                .collect();
            names.insert(normalize(&name));
        }
    };
    let project = doc.get("project");
    take(project.and_then(|p| p.get("dependencies")));
    for groups in [
        project.and_then(|p| p.get("optional-dependencies")),
        doc.get("dependency-groups"),
    ] {
        for (_, list) in entries(groups) {
            take(Some(list));
        }
    }
    let tool = doc.get("tool");
    let poetry = tool.and_then(|t| t.get("poetry"));
    let mut tables = vec![poetry.and_then(|p| p.get("dependencies"))];
    for (_, group) in entries(poetry.and_then(|p| p.get("group"))) {
        tables.push(group.get("dependencies"));
    }
    for table in tables {
        for (name, _) in entries(table).filter(|(name, _)| *name != "python") {
            names.insert(normalize(name));
        }
    }
    let workspace = tool
        .and_then(|t| t.get("uv"))
        .is_some_and(|uv| uv.get("workspace").is_some());
    // Verweise auf andere Mitglieder des Arbeitsbereichs sind keine Pakete.
    for (name, source) in entries(
        tool.and_then(|t| t.get("uv"))
            .and_then(|uv| uv.get("sources")),
    ) {
        if source.get("workspace").is_some() || source.get("path").is_some() {
            names.remove(&normalize(name));
        }
    }
    Some(Need {
        family: Family::Python,
        names,
        member: None,
        shared: true,
        workspace,
    })
}

fn composer_json(text: &str) -> Option<Need> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    // Ohne Schrägstrich sind es PHP selbst und seine Erweiterungen.
    let names: BTreeSet<String> = ["require", "require-dev"]
        .iter()
        .filter_map(|key| json[key].as_object())
        .flat_map(|list| list.keys())
        .filter(|name| name.contains('/'))
        .cloned()
        .collect();
    (!names.is_empty()).then_some(Need {
        family: Family::Php,
        names,
        member: None,
        shared: false,
        workspace: false,
    })
}

fn filled(item: Option<&Item>) -> bool {
    item.and_then(Item::as_table_like)
        .is_some_and(|t| !t.is_empty())
}

fn entries(item: Option<&Item>) -> impl Iterator<Item = (&str, &Item)> {
    item.and_then(Item::as_table_like)
        .into_iter()
        .flat_map(|t| t.iter())
}

/// Eine Sperrdatei, die kein Leser kennt. Bewusst nach Muster statt nach
/// Liste, damit auch künftige Formate auffallen.
pub(super) fn unknown_lock(file: &str) -> bool {
    if FORMATS.iter().any(|(name, ..)| *name == file) {
        return false;
    }
    let name = file.to_ascii_lowercase();
    [".lock", ".lockb", ".lockfile"]
        .iter()
        .any(|end| name.ends_with(end))
        || ["-lock.json", "-lock.yaml", "-lock.yml", "-lock.toml"]
            .iter()
            .any(|end| name.ends_with(end))
        || [
            "package.resolved",
            "packages.lock.json",
            "pylock.toml",
            "cabal.project.freeze",
        ]
        .contains(&name.as_str())
}

/// Zu welchen Paketen eine ungelesene Sperrdatei gehört, damit das Manifest
/// daneben nicht zusätzlich als „ohne Sperrdatei“ gilt.
pub(super) fn lock_family(file: &str) -> Option<Family> {
    match file {
        "bun.lockb" | "deno.lock" => Some(Family::Node),
        "Pipfile.lock" | "pdm.lock" | "pylock.toml" | "pixi.lock" => Some(Family::Python),
        _ => None,
    }
}

/// Manifeste anderer Paketverwaltungen, wenn sie Abhängigkeiten nennen.
pub(super) fn unknown_manifest(file: &str, read: impl FnOnce() -> Option<String>) -> bool {
    let marker = match file {
        "pom.xml" => "<dependency>",
        "build.gradle" | "build.gradle.kts" => "dependencies",
        "pubspec.yaml" => "dependencies:",
        "mix.exs" => "deps",
        "Package.swift" => ".package(",
        "Podfile" => "pod ",
        "environment.yml" | "environment.yaml" => "dependencies:",
        "packages.config" => "<package ",
        _ if [".csproj", ".fsproj", ".vbproj"]
            .iter()
            .any(|end| file.ends_with(end)) =>
        {
            "PackageReference"
        }
        _ => return false,
    };
    read().is_some_and(|text| text.contains(marker))
}
