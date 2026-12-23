//! Cargo, Go, Composer und Bundler.

use serde::Deserialize;
use toml_edit::DocumentMut;

use super::Parsed;

pub(super) fn cargo(text: &str) -> Option<Parsed> {
    let doc: DocumentMut = text.parse().ok()?;
    let mut parsed = Parsed::default();
    let Some(list) = doc.get("package") else {
        return doc.contains_key("version").then_some(parsed);
    };
    for package in list.as_array_of_tables()? {
        let field = |key: &str| package.get(key).and_then(|v| v.as_str());
        let name = field("name")?;
        match field("source") {
            // Die eigenen Crates des Arbeitsbereichs.
            None => {
                parsed.own.insert(name.into());
            }
            Some(source) if source.starts_with("registry+") => parsed.add(name, field("version")?),
            Some(_) => {
                parsed.foreign.insert(name.into());
            }
        }
    }
    Some(parsed)
}

pub(super) fn go_mod(text: &str) -> Option<Parsed> {
    let mut parsed = Parsed::default();
    let mut in_block = false;
    let mut module = false;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or_default().trim();
        module |= line.starts_with("module ");
        let spec = if line.starts_with("require (") {
            in_block = true;
            continue;
        } else if in_block && line == ")" {
            in_block = false;
            continue;
        } else if in_block {
            line
        } else if let Some(rest) = line.strip_prefix("require ") {
            rest
        } else {
            continue;
        };
        let mut parts = spec.split_whitespace();
        if let (Some(name), Some(version)) = (parts.next(), parts.next()) {
            parsed.add(name, version.trim_start_matches('v'));
        }
    }
    module.then_some(parsed)
}

pub(super) fn composer(text: &str) -> Option<Parsed> {
    #[derive(Deserialize)]
    struct Lock {
        packages: Vec<Package>,
        #[serde(default, rename = "packages-dev")]
        dev: Option<Vec<Package>>,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
        version: String,
        dist: Option<Dist>,
    }
    #[derive(Deserialize)]
    struct Dist {
        #[serde(rename = "type")]
        kind: String,
    }
    let lock: Lock = serde_json::from_str(text).ok()?;
    let mut parsed = Parsed::default();
    for package in lock
        .packages
        .into_iter()
        .chain(lock.dev.unwrap_or_default())
    {
        let name = package.name.to_lowercase();
        if package.dist.is_some_and(|d| d.kind == "path") {
            parsed.own.insert(name);
        } else {
            // Zweige wie `dev-main` landen bei den fremden Quellen.
            parsed.add(&name, package.version.trim_start_matches('v'));
        }
    }
    Some(parsed)
}

/// `Gemfile.lock`: Pakete stehen mit vier Leerzeichen unter `specs:`, ihre
/// Abhängigkeiten mit sechs.
pub(super) fn bundler(text: &str) -> Option<Parsed> {
    let mut parsed = Parsed::default();
    let mut section = "";
    let mut known = false;
    for line in text.lines() {
        if !line.starts_with(' ') {
            section = line.trim();
            known |= matches!(section, "GEM" | "DEPENDENCIES");
            continue;
        }
        let Some(spec) = line.strip_prefix("    ").filter(|s| !s.starts_with(' ')) else {
            continue;
        };
        let Some((name, version)) = spec.trim().split_once(" (") else {
            continue;
        };
        match section {
            // Hinter dem Bindestrich steht die Plattform, `1.13.0-x86_64-linux`.
            "GEM" => {
                let version = version.trim_end_matches(')');
                parsed.add(name, version.split('-').next().unwrap_or(version));
            }
            "PATH" => {
                parsed.own.insert(name.into());
            }
            "GIT" | "PLUGIN SOURCE" => {
                parsed.foreign.insert(name.into());
            }
            _ => {}
        }
    }
    known.then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_trennt_registry_eigenes_und_git() {
        let parsed = cargo(
            "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n\n\
             [[package]]\nname = \"serde\"\nversion = \"1.0.200\"\n\
             source = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n\
             [[package]]\nname = \"g\"\nversion = \"1.0.0\"\nsource = \"git+https://x.org/g#abc\"\n",
        )
        .unwrap();
        assert_eq!(
            parsed.packages,
            [("serde".to_string(), "1.0.200".to_string())].into()
        );
        assert_eq!((parsed.own.len(), parsed.foreign.len()), (1, 1));
        assert!(cargo("").is_none());
    }

    #[test]
    fn go_mod_einzeln_und_im_block() {
        let parsed = go_mod(
            "module x\n\nrequire golang.org/x/net v0.1.0\nrequire (\n\tgithub.com/a/b v1.2.3 // indirect\n)\n",
        )
        .unwrap();
        assert_eq!(parsed.packages.len(), 2);
        assert!(
            parsed
                .packages
                .contains(&("github.com/a/b".into(), "1.2.3".into()))
        );
    }

    #[test]
    fn composer_mit_zweig_und_eigenem_ordner() {
        let parsed = composer(
            r#"{"packages": [{"name": "Twig/Twig", "version": "v2.14.0"},
                {"name": "a/zweig", "version": "dev-main"},
                {"name": "a/eigen", "version": "1.0.0", "dist": {"type": "path"}}],
                "packages-dev": [{"name": "b/test", "version": "1.0.0"}]}"#,
        )
        .unwrap();
        assert_eq!(parsed.packages.len(), 2);
        assert!(
            parsed
                .packages
                .contains(&("twig/twig".into(), "2.14.0".into()))
        );
        assert_eq!((parsed.own.len(), parsed.foreign.len()), (1, 1));
        assert!(composer("{}").is_none());
    }

    #[test]
    fn bundler_mit_plattform_git_und_pfad() {
        let parsed = bundler(
            "GIT\n  remote: https://x.org/g\n  specs:\n    g (1.0)\n      rack\n\nPATH\n  remote: .\n  \
             specs:\n    eigen (0.1)\n\nGEM\n  remote: https://rubygems.org/\n  specs:\n    \
             nokogiri (1.13.0-x86_64-linux)\n      racc (~> 1.4)\n\nCHECKSUMS\n  x (1)\n",
        )
        .unwrap();
        assert_eq!(
            parsed.packages,
            [("nokogiri".to_string(), "1.13.0".to_string())].into()
        );
        assert_eq!((parsed.own.len(), parsed.foreign.len()), (1, 1));
        assert!(bundler("irgendwas").is_none());
    }
}
