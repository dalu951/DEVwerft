//! Python: uv, Poetry und `requirements.txt`.

use std::sync::LazyLock;

use regex::Regex;
use toml_edit::{DocumentMut, TableLike};

use super::Parsed;

/// Vergleichsform eines Namens nach PEP 503, wie OSV sie führt.
pub(in crate::care) fn normalize(name: &str) -> String {
    static RUNS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[-_.]+").expect("gültiges Muster"));
    RUNS.replace_all(name.trim(), "-").to_lowercase()
}

/// `uv.lock`: Die Herkunft steht an jedem Paket.
pub(super) fn uv(text: &str) -> Option<Parsed> {
    packages(text, |package, parsed, name, version| {
        let source = package.get("source").and_then(|s| s.as_table_like());
        let has = |key: &str| source.is_some_and(|s| s.contains_key(key));
        if ["virtual", "editable", "directory"].into_iter().any(has) {
            parsed.own.insert(name);
        } else if ["git", "url", "path"].into_iter().any(has) {
            parsed.foreign.insert(name);
        } else {
            parsed.add(&name, version);
        }
    })
}

/// `poetry.lock`: Ohne Angabe kommt ein Paket von PyPI, `legacy` ist ein
/// weiterer Paketindex.
pub(super) fn poetry(text: &str) -> Option<Parsed> {
    packages(text, |package, parsed, name, version| {
        let source = package
            .get("source")
            .and_then(|s| s.as_table_like())
            .and_then(|s| s.get("type"))
            .and_then(|t| t.as_str());
        match source {
            None | Some("legacy") => parsed.add(&name, version),
            Some("directory") => {
                parsed.own.insert(name);
            }
            Some(_) => {
                parsed.foreign.insert(name);
            }
        }
    })
}

fn packages(
    text: &str,
    mut take: impl FnMut(&dyn TableLike, &mut Parsed, String, &str),
) -> Option<Parsed> {
    let doc: DocumentMut = text.parse().ok()?;
    let mut parsed = Parsed::default();
    let Some(list) = doc.get("package") else {
        // Ohne Abhängigkeiten schreiben beide nur den Kopf.
        return (doc.contains_key("version") || doc.contains_key("metadata")).then_some(parsed);
    };
    // Poetry schreibt eine leere Liste als `package = []`.
    if list.as_array().is_some_and(|a| a.is_empty()) {
        return Some(parsed);
    }
    for package in list.as_array_of_tables()? {
        let name = normalize(package.get("name")?.as_str()?);
        // uv lässt die Version bei eigenen Paketen mit dynamischer Version weg.
        let version = package
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        take(package, &mut parsed, name, version);
    }
    Some(parsed)
}

/// `requirements.txt`: Nur Einträge mit genau einer Version sind prüfbar.
pub(super) fn requirements(text: &str) -> Parsed {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Za-z0-9](?:[\w.-]*[A-Za-z0-9])?)\s*(?:\[[^\]]*\])?\s*(@|[<>=!~(].*)?$")
            .expect("gültiges Muster")
    });
    static EXACT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^={2,3}\s*v?([0-9][0-9A-Za-z.!+_-]*)$").expect("gültiges Muster")
    });
    let mut parsed = Parsed::default();
    // Fortgesetzte Zeilen tragen meist nur Prüfsummen.
    let text = text.replace("\\\r\n", " ").replace("\\\n", " ");
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let line = line.split(" #").next().unwrap_or(line).trim();
        if let Some(option) = line.strip_prefix('-') {
            let option = option.trim_start_matches('-');
            let (key, value) = option
                .split_once([' ', '='])
                .map(|(key, value)| (key, value.trim()))
                .unwrap_or((option, ""));
            match key {
                "r" | "requirement" | "c" | "constraint" => parsed.includes.push(value.into()),
                "e" | "editable" if value.contains("://") => {
                    parsed.foreign.insert(value.into());
                }
                _ => {}
            }
            continue;
        }
        let spec = line.split(" --").next().unwrap_or(line);
        if spec.contains("://") {
            let name = spec.split(['@', ' ']).next().unwrap_or(spec);
            parsed.foreign.insert(normalize(name));
            continue;
        }
        let spec = spec.split(';').next().unwrap_or(spec).trim();
        let Some(found) = ENTRY.captures(spec) else {
            continue;
        };
        let name = normalize(&found[1]);
        let wanted = found.get(2).map_or("", |m| m.as_str().trim());
        match EXACT.captures(wanted) {
            Some(version) => {
                parsed.packages.insert((name, version[1].to_string()));
            }
            None => {
                parsed.unpinned.insert(name);
            }
        }
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements_unterscheidet_fest_lose_und_fremd() {
        let parsed = requirements(
            "Django[argon2]==4.2.0 ; python_version > '3'\nrequests>=2\n# kommentar\n\
             zope.interface==5.0 \\\n    --hash=sha256:abc \\\n    --hash=sha256:def\n\
             flask\nnumpy==1.*\ntorch==2.0,<3\ngabel @ git+https://example.org/g.git\n\
             -r weitere/basis.txt\n--constraint=c.txt\n-e .\n--index-url https://example.org/simple\n\
             Dies ist ein ganzer Satz.\n",
        );
        let exact: Vec<_> = parsed
            .packages
            .iter()
            .map(|(n, v)| format!("{n}@{v}"))
            .collect();
        assert_eq!(exact, ["django@4.2.0", "zope-interface@5.0"]);
        assert_eq!(
            parsed.unpinned,
            ["flask", "numpy", "requests", "torch"]
                .map(String::from)
                .into()
        );
        assert_eq!(parsed.foreign, ["gabel".to_string()].into());
        assert_eq!(parsed.includes, ["weitere/basis.txt", "c.txt"]);
    }

    #[test]
    fn uv_und_poetry_trennen_eigene_und_fremde_quellen() {
        let parsed = uv("version = 1\n[[package]]\nname = \"shop\"\nsource = { editable = \".\" }\n\
             [[package]]\nname = \"g\"\nversion = \"1.0\"\nsource = { git = \"https://x.org/g\" }\n\
             [[package]]\nname = \"Zope.Interface\"\nversion = \"5.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n")
        .unwrap();
        assert_eq!(
            parsed.packages,
            [("zope-interface".to_string(), "5.0".to_string())].into()
        );
        assert_eq!((parsed.own.len(), parsed.foreign.len()), (1, 1));

        let parsed = poetry(
            "[[package]]\nname = \"a\"\nversion = \"1.0\"\n[package.source]\ntype = \"legacy\"\n\
             [[package]]\nname = \"g\"\nversion = \"1.0\"\n[package.source]\ntype = \"git\"\n\
             [[package]]\nname = \"o\"\nversion = \"1.0\"\n[package.source]\ntype = \"directory\"\n",
        )
        .unwrap();
        assert_eq!(parsed.packages.len(), 1);
        assert_eq!((parsed.own.len(), parsed.foreign.len()), (1, 1));
        assert!(poetry("package = []\n[metadata]\nlock-version = \"2.1\"\n").is_some());
        assert!(uv("das ist kein toml").is_none());
        assert!(uv("[anderes]\nx = 1\n").is_none());
    }
}
