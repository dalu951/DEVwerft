//! Offline-Startervorlagen für neue Projekte (ADR-0037). Erzeugt rein lokal
//! minimale, sofort testbare Grundgerüste ohne Netzwerkzugriff.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::blocks::{Block, write_block};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StarterTemplate {
    #[default]
    Blank,
    RustCli,
    NodeTs,
    PythonPkg,
    GoApp,
    WebStatic,
    /// Baustein „Daten“ (ADR-0064).
    WebData,
    /// Baustein „Anmeldung“ (ADR-0064).
    WebLogin,
}

impl StarterTemplate {
    /// Vorlagen, aus denen etwas mit Oberfläche entsteht. Sie starten mit einem
    /// wandelbaren Design (ADR-0041).
    pub fn has_ui(self) -> bool {
        matches!(
            self,
            Self::Blank | Self::WebStatic | Self::WebData | Self::WebLogin
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StarterInfo {
    /// Bekommt beim Anlegen ein Design.
    pub has_ui: bool,
    pub id: StarterTemplate,
    pub label: &'static str,
    pub summary: &'static str,
    pub stack: &'static str,
    pub files: &'static [&'static str],
}

/// Alle verfügbaren Offline-Vorlagen in fester Anzeigereihenfolge.
pub fn starter_infos() -> Vec<StarterInfo> {
    vec![
        StarterInfo {
            id: StarterTemplate::Blank,
            has_ui: StarterTemplate::Blank.has_ui(),
            label: "Leer",
            summary: "Nur README, .gitignore und Arbeitsregeln.",
            stack: "Basis",
            files: &["README.md", ".gitignore", "AGENTS.md"],
        },
        StarterInfo {
            id: StarterTemplate::RustCli,
            has_ui: StarterTemplate::RustCli.has_ui(),
            label: "Rust CLI",
            summary: "Schlankes Rust-Programm mit Unit-Test.",
            stack: "Rust 2024",
            files: &["Cargo.toml", "src/main.rs", "README.md"],
        },
        StarterInfo {
            id: StarterTemplate::NodeTs,
            has_ui: StarterTemplate::NodeTs.has_ui(),
            label: "Node & TypeScript",
            summary: "ESM-Paket mit tsconfig und node:test.",
            stack: "Node.js",
            files: &[
                "package.json",
                "tsconfig.json",
                "src/index.ts",
                "test/index.test.ts",
                "README.md",
            ],
        },
        StarterInfo {
            id: StarterTemplate::PythonPkg,
            has_ui: StarterTemplate::PythonPkg.has_ui(),
            label: "Python-Paket",
            summary: "src-Layout mit pyproject.toml und unittest.",
            stack: "Python 3",
            files: &[
                "pyproject.toml",
                "src/<paket>/__init__.py",
                "tests/test_basic.py",
                "README.md",
            ],
        },
        StarterInfo {
            id: StarterTemplate::GoApp,
            has_ui: StarterTemplate::GoApp.has_ui(),
            label: "Go-Anwendung",
            summary: "go.mod, Einstiegspunkt und Go-Test.",
            stack: "Go",
            files: &["go.mod", "main.go", "main_test.go", "README.md"],
        },
        StarterInfo {
            id: StarterTemplate::WebStatic,
            has_ui: StarterTemplate::WebStatic.has_ui(),
            label: "Statische Webseite",
            summary: "HTML, CSS und JavaScript ohne Build-Schritt.",
            stack: "HTML/CSS/JS",
            files: &["index.html", "styles.css", "app.js", "README.md"],
        },
        StarterInfo {
            id: StarterTemplate::WebData,
            has_ui: StarterTemplate::WebData.has_ui(),
            label: "Web-App mit Daten",
            summary: "Eigene Datenbank ohne Konto bei einem Anbieter. Läuft nur auf deinem Rechner, mit Node.js ab 22.13.",
            stack: "SQLite",
            files: &["server/", "public/", "migrations/", "test/", "README.md"],
        },
        StarterInfo {
            id: StarterTemplate::WebLogin,
            has_ui: StarterTemplate::WebLogin.has_ui(),
            label: "Web-App mit Anmeldung",
            summary: "Eigene Konten und Datenbank. Einträge bleiben privat oder werden mit Eingeladenen geteilt. Braucht Node.js ab 22.13.",
            stack: "SQLite",
            files: &[
                "server/",
                "public/",
                "migrations/",
                "test/",
                "compose.yaml",
                "README.md",
            ],
        },
    ]
}

/// Erzeugt einen sicheren ASCII-Paketnamen (z. B. für Cargo, npm, Go, Python).
pub fn package_slug(name: &str) -> String {
    let mut raw = String::new();
    let mut prev_dash = false;
    for ch in name.trim().to_lowercase().chars() {
        let mapped = match ch {
            'ä' => {
                raw.push_str("ae");
                prev_dash = false;
                continue;
            }
            'ö' => {
                raw.push_str("oe");
                prev_dash = false;
                continue;
            }
            'ü' => {
                raw.push_str("ue");
                prev_dash = false;
                continue;
            }
            'ß' => {
                raw.push_str("ss");
                prev_dash = false;
                continue;
            }
            c if c.is_ascii_alphanumeric() => Some(c),
            _ => None,
        };
        match mapped {
            Some(c) => {
                raw.push(c);
                prev_dash = false;
            }
            None if !raw.is_empty() && !prev_dash => {
                raw.push('-');
                prev_dash = true;
            }
            None => {}
        }
    }
    let slug = raw.trim_matches('-').to_string();
    if slug.is_empty() {
        "app".into()
    } else if slug.starts_with(|c: char| c.is_ascii_digit()) {
        format!("p-{slug}")
    } else {
        slug
    }
}

pub(super) fn write_file(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)
}

/// Schreibt die Dateien der gewählten Vorlage in `root`. `Blank` ändert nichts.
pub fn write_starter(starter: StarterTemplate, name: &str, root: &Path) -> io::Result<()> {
    let slug = package_slug(name);
    match starter {
        StarterTemplate::Blank => Ok(()),
        StarterTemplate::WebData => write_block(Block::Data, name, root),
        StarterTemplate::WebLogin => write_block(Block::Login, name, root),
        StarterTemplate::RustCli => {
            write_file(
                &root.join("Cargo.toml"),
                &format!("[package]\nname = \"{slug}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
            )?;
            write_file(
                &root.join("src/main.rs"),
                &format!(
                    "fn greeting(name: &str) -> String {{\n    format!(\"Hallo von {{name}}!\")\n}}\n\nfn main() {{\n    println!(\"{{}}\", greeting(\"{slug}\"));\n}}\n\n#[cfg(test)]\nmod tests {{\n    use super::*;\n\n    #[test]\n    fn greeting_contains_name() {{\n        assert_eq!(greeting(\"{slug}\"), \"Hallo von {slug}!\");\n    }}\n}}\n"
                ),
            )?;
            write_file(
                &root.join("README.md"),
                &format!("# {name}\n\n```sh\ncargo test\ncargo run\n```\n"),
            )
        }
        StarterTemplate::NodeTs => {
            write_file(
                &root.join("package.json"),
                &format!(
                    "{{\n  \"name\": \"{slug}\",\n  \"version\": \"0.1.0\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": {{\n    \"build\": \"tsc\",\n    \"test\": \"node --test test/*.test.ts\"\n  }},\n  \"devDependencies\": {{\n    \"typescript\": \"~6.0.3\"\n  }}\n}}\n"
                ),
            )?;
            write_file(
                &root.join("tsconfig.json"),
                "{\n  \"compilerOptions\": {\n    \"target\": \"ES2022\",\n    \"module\": \"NodeNext\",\n    \"moduleResolution\": \"NodeNext\",\n    \"strict\": true,\n    \"outDir\": \"dist\",\n    \"rootDir\": \"src\"\n  },\n  \"include\": [\"src\"]\n}\n",
            )?;
            write_file(
                &root.join("src/index.ts"),
                &format!(
                    "export function greeting(name = \"{slug}\"): string {{\n  return `Hallo von ${{name}}!`;\n}}\n"
                ),
            )?;
            write_file(
                &root.join("test/index.test.ts"),
                &format!(
                    "import assert from \"node:assert/strict\";\nimport test from \"node:test\";\nimport {{ greeting }} from \"../src/index.ts\";\n\ntest(\"greeting returns project name\", () => {{\n  assert.equal(greeting(), \"Hallo von {slug}!\");\n}});\n"
                ),
            )?;
            write_file(
                &root.join("README.md"),
                &format!("# {name}\n\n```sh\nnpm install\nnpm test\nnpm run build\n```\n"),
            )
        }
        StarterTemplate::PythonPkg => {
            let module = slug.replace('-', "_");
            write_file(
                &root.join("pyproject.toml"),
                &format!(
                    "[project]\nname = \"{slug}\"\nversion = \"0.1.0\"\nrequires-python = \">=3.11\"\n\n[build-system]\nrequires = [\"setuptools>=68\"]\nbuild-backend = \"setuptools.build_meta\"\n\n[tool.setuptools.packages.find]\nwhere = [\"src\"]\n\n[tool.pytest.ini_options]\npythonpath = [\"src\"]\n"
                ),
            )?;
            write_file(
                &root.join(format!("src/{module}/__init__.py")),
                &format!(
                    "def greeting(name: str = \"{slug}\") -> str:\n    return f\"Hallo von {{name}}!\"\n"
                ),
            )?;
            write_file(
                &root.join("tests/test_basic.py"),
                &format!(
                    "import unittest\nfrom {module} import greeting\n\n\nclass BasicTest(unittest.TestCase):\n    def test_greeting(self) -> None:\n        self.assertEqual(greeting(), \"Hallo von {slug}!\")\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n"
                ),
            )?;
            write_file(
                &root.join("README.md"),
                &format!(
                    "# {name}\n\n```sh\nPYTHONPATH=src python3 -m unittest discover -s tests\n```\n"
                ),
            )
        }
        StarterTemplate::GoApp => {
            write_file(&root.join("go.mod"), &format!("module {slug}\n\ngo 1.22\n"))?;
            write_file(
                &root.join("main.go"),
                &format!(
                    "package main\n\nimport \"fmt\"\n\nfunc greeting(name string) string {{\n\treturn fmt.Sprintf(\"Hallo von %s!\", name)\n}}\n\nfunc main() {{\n\tfmt.Println(greeting(\"{slug}\"))\n}}\n"
                ),
            )?;
            write_file(
                &root.join("main_test.go"),
                &format!(
                    "package main\n\nimport \"testing\"\n\nfunc TestGreeting(t *testing.T) {{\n\tgot := greeting(\"{slug}\")\n\twant := \"Hallo von {slug}!\"\n\tif got != want {{\n\t\tt.Fatalf(\"got %q, want %q\", got, want)\n\t}}\n}}\n"
                ),
            )?;
            write_file(
                &root.join("README.md"),
                &format!("# {name}\n\n```sh\ngo test ./...\ngo run .\n```\n"),
            )
        }
        StarterTemplate::WebStatic => {
            let escaped = escape_html(name);
            write_file(
                &root.join("index.html"),
                &format!(
                    "<!doctype html>\n<html lang=\"de\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{escaped}</title>\n  <link rel=\"stylesheet\" href=\"design/tokens.css\">\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <main class=\"card\">\n    <h1>{escaped}</h1>\n    <p id=\"status\">Bereit.</p>\n  </main>\n  <script src=\"app.js\"></script>\n</body>\n</html>\n"
                ),
            )?;
            write_file(&root.join("styles.css"), WEB_STYLES)?;
            write_file(
                &root.join("app.js"),
                "const status = document.getElementById(\"status\");\nif (status) status.textContent = \"App geladen.\";\n",
            )?;
            write_file(
                &root.join("README.md"),
                &format!(
                    "# {name}\n\nÖffne `index.html` direkt im Browser oder starte einen lokalen Static-Server.\n"
                ),
            )
        }
    }
}

/// Nennt nur Variablen aus `design/tokens.css`, keine festen Werte.
const WEB_STYLES: &str = "\
body {
  margin: 0;
  min-height: 100vh;
  display: grid;
  place-items: center;
  font-family: var(--font-body);
  font-size: var(--text-md);
  color: var(--color-text);
  background: var(--color-bg);
}

h1 {
  margin: 0 0 var(--space-3);
  font-family: var(--font-heading);
  font-size: var(--text-2xl);
}

.card {
  padding: var(--space-6);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
  box-shadow: var(--shadow-md);
  text-align: center;
}

#status {
  margin: 0;
  color: var(--color-text-muted);
}
";

pub(super) fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
