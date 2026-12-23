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

/// Was ein Manifest beim Namen nennt.
pub(super) struct Declared {
    pub family: Family,
    /// Name und genaue Version, leer ohne feste Angabe.
    pub packages: BTreeSet<(String, String)>,
    pub member: Option<String>,
}

/// Pakete aus einem Manifest, die aus dem öffentlichen Verzeichnis kommen
/// sollen. Eigene Ordner, Git und Adressen zählen nicht.
pub(super) fn declared(
    file: &str,
    requirements_folder: bool,
    read: impl FnOnce() -> Option<String>,
) -> Option<Declared> {
    let loose = |need: Need| Declared {
        family: need.family,
        packages: need
            .names
            .into_iter()
            .map(|name| (name, String::new()))
            .collect(),
        member: None,
    };
    match file {
        "package.json" => declared_node(&read()?),
        "Cargo.toml" => declared_cargo(&read()?),
        "pyproject.toml" => pyproject(&read()?).map(loose),
        "composer.json" => composer_json(&read()?).map(loose),
        "Gemfile" | "gems.rb" => Some(declared_ruby(&read()?)),
        _ if file.ends_with(".txt")
            && (requirements_folder || file.starts_with("requirements")) =>
        {
            let parsed = super::python::requirements(&read()?);
            Some(Declared {
                family: Family::Python,
                packages: parsed
                    .unpinned
                    .into_iter()
                    .map(|name| (name, String::new()))
                    .chain(parsed.packages)
                    .collect(),
                member: None,
            })
        }
        _ => None,
    }
}

/// Die genaue Version einer Angabe wie `1.2.3` oder `=1.2.3`, sonst leer.
fn exact(range: &str) -> String {
    let version = range.trim().trim_start_matches('=').trim();
    let numbers = version.split(['-', '+']).next().unwrap_or_default();
    let full = numbers.split('.').count() == 3
        && numbers
            .split('.')
            .all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if full { version.into() } else { String::new() }
}

fn declared_node(text: &str) -> Option<Declared> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let packages = ["dependencies", "devDependencies", "optionalDependencies"]
        .iter()
        .filter_map(|key| json[key].as_object())
        .flatten()
        .filter_map(|(name, range)| {
            let range = range.as_str().unwrap_or_default();
            if let Some(alias) = range.strip_prefix("npm:") {
                let (real, range) = super::split_spec(alias).unwrap_or((alias, ""));
                return Some((real.to_string(), exact(range)));
            }
            // Ordner, Git, Adressen und `nutzer/projekt` auf GitHub.
            (!range.contains([':', '/'])).then(|| (name.clone(), exact(range)))
        })
        .collect();
    Some(Declared {
        family: Family::Node,
        packages,
        member: json["name"].as_str().map(Into::into),
    })
}

fn declared_cargo(text: &str) -> Option<Declared> {
    let doc: DocumentMut = text.parse().ok()?;
    let mut packages = BTreeSet::new();
    let mut take = |table: &dyn TableLike| {
        for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
            for (name, spec) in entries(table.get(key)) {
                let field = |key: &str| spec.get(key).and_then(Item::as_str);
                let elsewhere = ["path", "git", "workspace", "registry"]
                    .iter()
                    .any(|key| spec.get(key).is_some());
                if elsewhere {
                    continue;
                }
                let range = spec.as_str().or(field("version")).unwrap_or_default();
                // Ohne Gleichheitszeichen ist `1.2.3` bei Cargo nur die Untergrenze.
                let version = if range.trim().starts_with('=') {
                    exact(range)
                } else {
                    String::new()
                };
                packages.insert((field("package").unwrap_or(name).to_string(), version));
            }
        }
    };
    take(doc.as_table());
    if let Some(workspace) = doc.get("workspace").and_then(Item::as_table_like) {
        take(workspace);
    }
    for (_, target) in entries(doc.get("target")) {
        if let Some(target) = target.as_table_like() {
            take(target);
        }
    }
    Some(Declared {
        family: Family::Cargo,
        packages,
        member: None,
    })
}

fn declared_ruby(text: &str) -> Declared {
    let packages = text
        .lines()
        .map(str::trim_start)
        .filter(|line| {
            !["git:", "github:", "path:", "source:"]
                .iter()
                .any(|key| line.contains(key))
        })
        .filter_map(|line| {
            let rest = line.strip_prefix("gem")?.trim_start_matches([' ', '(']);
            let quote = rest.chars().next().filter(|c| "\"'".contains(*c))?;
            let name = rest[1..].split(quote).next()?;
            (!name.is_empty()).then(|| (name.to_string(), String::new()))
        })
        .collect();
    Declared {
        family: Family::Ruby,
        packages,
        member: None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn names(file: &str, text: &str) -> Vec<(String, String)> {
        declared(file, false, || Some(text.into()))
            .unwrap()
            .packages
            .into_iter()
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn genannte_pakete_ohne_eigene_ordner_und_fremde_quellen() {
        assert_eq!(
            names(
                "package.json",
                r#"{"dependencies":{"a":"^1.0.0","b":"1.2.3","c":"file:../c","d":"nutzer/projekt",
                    "e":"npm:echt@2.0.0"},"devDependencies":{"@x/y":"*"}}"#
            ),
            pairs(&[("@x/y", ""), ("a", ""), ("b", "1.2.3"), ("echt", "2.0.0")])
        );
        assert_eq!(
            names(
                "Cargo.toml",
                "[package]\nname='x'\n[dependencies]\nserde='1.0.1'\nfest='=1.2.3'\n\
                 eigen={path='../e'}\nneu={package='alt',version='2'}\n\
                 [target.'cfg(unix)'.dependencies]\nnix='0.29'\n[workspace.dependencies]\nw='1'\n"
            ),
            pairs(&[
                ("alt", ""),
                ("fest", "1.2.3"),
                ("nix", ""),
                ("serde", ""),
                ("w", "")
            ])
        );
        assert_eq!(
            names("requirements.txt", "Flask\nrequests==2.0.0\n"),
            pairs(&[("flask", ""), ("requests", "2.0.0")])
        );
        assert_eq!(
            names(
                "Gemfile",
                "source 'https://rubygems.org'\ngem 'rails', '~> 8'\ngem(\"puma\")\ngem 'g', git: 'x'\ngemspec\n"
            ),
            pairs(&[("puma", ""), ("rails", "")])
        );
    }
}
