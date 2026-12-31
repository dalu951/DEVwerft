//! Gibt einer Kopie ihren neuen Namen (ADR-0145). Ersetzt wird nur, wo der alte
//! Name sicher das Produkt meint: Titel, Hauptüberschrift, Manifest, Paketname.
//! „Rezepte“ kann überall sonst auch einfach ein Wort sein.

use std::fs;
use std::io;
use std::path::Path;

use regex::{Captures, Regex, escape};

use crate::project::package_slug;

/// Größeres ist kein Quelltext, den jemand geschrieben hat.
const MAX_BYTES: u64 = 1024 * 1024;
/// Hier stehen Seiten, ihr Code und ihre Tests.
const PAGES: [&str; 14] = [
    "html",
    "htm",
    "js",
    "mjs",
    "cjs",
    "ts",
    "jsx",
    "tsx",
    "svelte",
    "vue",
    "astro",
    "py",
    "php",
    "webmanifest",
];

/// Ein Muster und wie der neue Name dort geschrieben wird. Die erste Gruppe
/// steht vor dem Namen, die zweite dahinter.
type Rule = (Regex, String);

fn rule(before: &str, name: &str, after: &str, new: &str) -> Option<Rule> {
    let pattern = format!("({before}){}({after})", escape(name));
    Some((Regex::new(&pattern).ok()?, new.to_string()))
}

/// Auch in Vorlagen wie JSX und Svelte darf der Name nur Text sein.
fn in_page(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\'' | '{' | '}' | '`' => out.push_str(&format!("&#{};", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

/// In Anführungszeichen, gleich welchen.
fn in_quotes(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '\'' | '`' | '$' => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

struct Names {
    pages: Vec<Rule>,
    json: Vec<Rule>,
    readme: Vec<Rule>,
    guide: Vec<Rule>,
    packages: Vec<Rule>,
    compose: Vec<Rule>,
}

impl Names {
    fn new(old: &[&str], new: &str) -> Self {
        const END: &str = r"[^\w-]";
        let slug = package_slug(new);
        let mut names = Self {
            pages: Vec::new(),
            json: Vec::new(),
            readme: Vec::new(),
            guide: Vec::new(),
            packages: Vec::new(),
            compose: Vec::new(),
        };
        for old in old {
            let shown = in_page(new);
            for written in [in_page(old), old.to_string()] {
                let titles = [
                    (r"(?i:<(?:title|h1)\b[^<>]*>)\s*", END),
                    (
                        r#"(?i:<meta\b[^<>]*(?:application-name|web-app-title|og:title|og:site_name)["'][^<>]*content=["'])"#,
                        r#"["']"#,
                    ),
                ];
                let titles = titles.iter();
                names
                    .pages
                    .extend(titles.filter_map(|(b, a)| rule(b, &written, a, &shown)));
            }
            // Ohne Leerzeichen vor dem `=` wäre es ein Attribut, etwa der Name eines Feldes.
            let field = r#"(?i:\b(?:(?:app|site|product|short)?_?(?:title|name)))(?:["']?\s*:|\s+=)\s*["'`]"#;
            names
                .pages
                .extend(rule(field, old, r#"["'`]"#, &in_quotes(new)));
            names.json.extend(rule(
                r#""(?:name|short_name|title)"\s*:\s*""#,
                old,
                "\"",
                new,
            ));
            names.readme.extend(rule(r"\A#\s+", old, r"\s|\z", new));
            names
                .guide
                .extend(rule(r"\A#\s+|\bworking on ", old, r"\W|\z", new));
            let old = package_slug(old);
            names
                .packages
                .extend(rule(r#""name"\s*:\s*""#, &old, "\"", &slug));
            names.compose.extend(rule(
                r#"(?m:^)name:\s*["']?"#,
                &old,
                r#"["']?\s*(?m:$)"#,
                &slug,
            ));
        }
        names
    }

    fn rules(&self, path: &str) -> Option<&[Rule]> {
        let file = path.rsplit('/').next().unwrap_or(path);
        Some(match file {
            _ if path.starts_with(".devwerft/") || path.contains("migrations/") => return None,
            "README.md" => &self.readme,
            "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" => &self.guide,
            "package.json" | "package-lock.json" | "npm-shrinkwrap.json" => &self.packages,
            "compose.yaml" | "compose.yml" | "docker-compose.yaml" | "docker-compose.yml" => {
                &self.compose
            }
            "manifest.json" => &self.json,
            _ => match file.rsplit_once('.') {
                Some((_, "webmanifest")) => &self.json,
                Some((_, ext)) if PAGES.contains(&ext) => &self.pages,
                _ => return None,
            },
        })
    }
}

/// Ersetzt die alten Namen in `files`, relativ zu `root` und mit `/`.
pub(super) fn rename<'a>(
    root: &Path,
    files: impl Iterator<Item = &'a str>,
    old: &[&str],
    new: &str,
) -> io::Result<()> {
    let names = Names::new(old, new);
    for path in files {
        let Some(rules) = names.rules(path) else {
            continue;
        };
        let file = root.join(path);
        // Ein Verweis könnte aus der Kopie ins Original führen.
        let meta = fs::symlink_metadata(&file)?;
        if !meta.is_file() || meta.len() > MAX_BYTES {
            continue;
        }
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let mut changed = text.clone();
        // Der neue Name kommt erst zum Schluss hinein. „Rezepte Kopie“ enthält den
        // alten und würde sonst von der nächsten Regel noch einmal ersetzt.
        let place = |i: usize| format!("\u{e000}{i}\u{e001}");
        for (i, (pattern, _)) in rules.iter().enumerate() {
            changed = pattern
                .replace_all(&changed, |found: &Captures| {
                    format!("{}{}{}", &found[1], place(i), &found[2])
                })
                .into_owned();
        }
        for (i, (_, name)) in rules.iter().enumerate() {
            changed = changed.replace(&place(i), name);
        }
        if changed != text {
            fs::write(&file, changed)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn renamed(path: &str, text: &str, old: &[&str], new: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        rename(dir.path(), [path].into_iter(), old, new).unwrap();
        fs::read_to_string(file).unwrap()
    }

    #[test]
    fn titel_und_ueberschrift_heissen_neu_der_rest_bleibt() {
        let page = "<title>Rezepte – Start</title><h1 class=\"a\">\n  Rezepte\n</h1>\
                    <h2>Rezepte</h2><button name=\"Rezepte\">Rezepte</button><h1>Rezepte-Archiv</h1>";
        assert_eq!(
            renamed("index.html", page, &["Rezepte"], "Backen"),
            "<title>Backen – Start</title><h1 class=\"a\">\n  Backen\n</h1>\
             <h2>Rezepte</h2><button name=\"Rezepte\">Rezepte</button><h1>Rezepte-Archiv</h1>"
        );
    }

    #[test]
    fn auch_im_code_und_in_dessen_tests() {
        let code = "document.title = 'Rezepte';\nconst APP_NAME = \"Rezepte\";\n\
                    const list = [\"Rezepte\"];\nassert.match(html, /<title>Rezepte<\\/title>/);\n";
        let out = renamed("src/app.js", code, &["Rezepte"], "Oma's");
        assert!(out.contains("title = 'Oma\\u0027s'"), "{out}");
        assert!(out.contains("APP_NAME = \"Oma\\u0027s\""));
        assert!(out.contains("[\"Rezepte\"]"));
        assert!(out.contains("<title>Oma&#39;s<\\/title>"));
        let jsx = renamed("App.tsx", "<h1>Rezepte</h1>", &["Rezepte"], "a{b}");
        assert_eq!(jsx, "<h1>a&#123;b&#125;</h1>");
    }

    #[test]
    fn beide_alten_namen_und_ihre_schreibweisen() {
        let page = "<title>Tom &amp; Co</title><h1>Liste</h1>\
                    <meta name=\"application-name\" content=\"Liste\">";
        assert_eq!(
            renamed("a.html", page, &["Liste", "Tom & Co"], "Chor"),
            "<title>Chor</title><h1>Chor</h1><meta name=\"application-name\" content=\"Chor\">"
        );
    }

    #[test]
    fn der_neue_name_darf_den_alten_enthalten() {
        let old = ["Liste", "Chor Liste"];
        let page =
            "<title>Liste</title><h1>Chor Liste</h1><script>const title = \"Liste\"</script>";
        assert_eq!(
            renamed("a.html", page, &old, "Liste Kopie"),
            "<title>Liste Kopie</title><h1>Liste Kopie</h1><script>const title = \"Liste Kopie\"</script>"
        );
        assert_eq!(
            renamed("README.md", "# Liste\n", &old, "Liste 2"),
            "# Liste 2\n"
        );
    }

    #[test]
    fn paket_manifest_und_server() {
        let lock = "{\"name\": \"rezepte\", \"packages\": {\"\": {\"name\": \"rezepte\"}, \
                    \"node_modules/rezepte-x\": {}}}";
        assert_eq!(
            renamed("package-lock.json", lock, &["Rezepte"], "Mein Chor"),
            lock.replace("\"rezepte\"", "\"mein-chor\"")
        );
        let manifest = "{\"short_name\": \"Rezepte\", \"id\": \"Rezepte\"}";
        assert_eq!(
            renamed("public/manifest.json", manifest, &["Rezepte"], "Chor"),
            "{\"short_name\": \"Chor\", \"id\": \"Rezepte\"}"
        );
        assert_eq!(
            renamed(
                "compose.yaml",
                "a: 1\nname: rezepte\nb: 2\n",
                &["Rezepte"],
                "Chor"
            ),
            "a: 1\nname: chor\nb: 2\n"
        );
        assert_eq!(
            renamed(
                "AGENTS.md",
                "model working on Rezepte. This",
                &["Rezepte"],
                "Chor"
            ),
            "model working on Chor. This"
        );
    }

    #[test]
    fn plan_und_datenbank_bleiben() {
        for path in [".devwerft/klickwege.json", "migrations/0001.js"] {
            let text = "name: \"Rezepte\"";
            assert_eq!(renamed(path, text, &["Rezepte"], "Chor"), text);
        }
    }
}
