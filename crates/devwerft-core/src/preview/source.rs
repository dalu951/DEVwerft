//! Findet die Stelle im Quelltext, die ein Element der Seite erzeugt, und
//! tauscht dort einen Text aus. Geändert wird nur, was eindeutig ist: Eine
//! falsch getroffene Stelle fiele jemandem, der keinen Code liest, erst spät auf.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use ignore::WalkBuilder;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::git::overlooked;
use crate::storage::{with_path_lock, write_atomic};

const MAX_FILES: usize = 5_000;
const MAX_BYTES: u64 = 512 * 1024;
const MAX_PLACES: usize = 3;
pub const MAX_TEXT: usize = 500;

/// Eine Stelle im Quelltext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub file: String,
    pub line: usize,
}

/// Was die Seite über das Element weiß.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clues {
    /// Der Text, der diesem Element allein gehört.
    pub text: Option<String>,
    pub tag: String,
    pub id: String,
    pub classes: Vec<String>,
    /// Das wievielte von `of` Elementen mit gleichem Text und gleicher Art.
    pub nth: usize,
    pub of: usize,
    /// Was das Framework im Entwicklungsmodus selbst über die Herkunft sagt.
    pub origin: Option<Place>,
}

/// Lässt sich der Text ohne Agent ändern?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direct {
    Ready,
    /// Der Text steht an mehreren Stellen.
    Several,
    /// Automatische Tests erwarten den Text in einer Form, die sich nicht
    /// sicher mitändern lässt.
    Tests,
    /// Der Text steht so nicht im Quelltext, etwa weil er zusammengesetzt ist.
    Missing,
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("Dieser Text lässt sich nicht direkt ändern. Hefte stattdessen einen Wunsch an.")]
    NotDirect,
    #[error("Der neue Text darf nicht leer sein und höchstens {MAX_TEXT} Zeichen haben.")]
    Length,
    #[error("Die Zeichen < und > gehen hier nicht. Hefte stattdessen einen Wunsch an.")]
    Characters,
    #[error("Der Text konnte nicht gespeichert werden: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    /// Zwischen Tags.
    Markup,
    /// In Anführungszeichen.
    Quoted(char),
    /// Wert eines Attributs, etwa `title="…"`.
    Attribute(char),
}

#[derive(Debug, Clone)]
struct Hit {
    file: String,
    range: Range<usize>,
    line: usize,
    setting: Setting,
    score: i32,
    test: bool,
}

struct SourceFile {
    name: String,
    text: String,
    test: bool,
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, ext)| ext)
}

/// Dateien, in denen Texte einer Oberfläche stehen können.
fn shows_text(name: &str) -> bool {
    matches!(
        extension(name).to_ascii_lowercase().as_str(),
        "html"
            | "htm"
            | "svelte"
            | "vue"
            | "astro"
            | "jsx"
            | "tsx"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "mts"
            | "json"
            | "py"
            | "rs"
            | "go"
            | "php"
            | "rb"
            | "java"
            | "kt"
            | "ejs"
            | "hbs"
            | "njk"
            | "j2"
            | "jinja"
            | "jinja2"
            | "tmpl"
            | "liquid"
    )
}

fn is_test(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let (folders, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
    folders
        .split('/')
        .any(|f| matches!(f, "test" | "tests" | "__tests__" | "e2e" | "spec" | "specs"))
        || file.contains(".test.")
        || file.contains(".spec.")
        || file.contains("_test.")
        || file.starts_with("test_")
}

const SKIP: [&str; 6] = [
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "coverage",
];

fn files(root: &Path) -> Vec<SourceFile> {
    let mut found: BTreeSet<PathBuf> = WalkBuilder::new(root)
        .require_git(false)
        .follow_links(false)
        .sort_by_file_name(std::ffi::OsStr::cmp)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !SKIP.contains(&name.as_ref()) && !(e.depth() == 1 && name == crate::design::DESIGN_DIR)
        })
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .take(MAX_FILES)
        .collect();
    let design = root.join(crate::design::DESIGN_DIR);
    let more = overlooked(root, &found, &SKIP).into_iter();
    found.extend(more.filter(|path| !path.starts_with(&design)));
    found
        .into_iter()
        .take(MAX_FILES)
        .filter(|path| path.metadata().is_ok_and(|m| m.len() <= MAX_BYTES))
        .filter_map(|path| {
            let name = path
                .strip_prefix(root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            if !shows_text(&name) || name.ends_with("package.json") || name.ends_with("-lock.json")
            {
                return None;
            }
            Some(SourceFile {
                text: fs::read_to_string(&path).ok()?,
                test: is_test(&name),
                name,
            })
        })
        .collect()
}

/// Derselbe Text, wie er im Quelltext stehen kann: umbrochen und mit den
/// üblichen Ersatzschreibweisen.
fn pattern(text: &str) -> Option<Regex> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            word.chars()
                .map(|c| match c {
                    '&' => "(?:&amp;|&)".to_string(),
                    '<' => "(?:&lt;|<)".into(),
                    '>' => "(?:&gt;|>)".into(),
                    '"' => "(?:&quot;|&#34;|\\\\?\")".into(),
                    '\'' => "(?:&#39;|&apos;|\\\\?')".into(),
                    '`' => "(?:&#96;|\\\\?`)".into(),
                    c => regex::escape(&c.to_string()),
                })
                .collect()
        })
        .collect();
    if words.is_empty() {
        return None;
    }
    Regex::new(&words.join(r"(?:\s|&nbsp;|\x{a0})+")).ok()
}

/// Wo der Text für sich allein steht, nicht als Teil eines längeren.
fn setting(text: &str, range: &Range<usize>) -> Option<Setting> {
    let before = text[..range.start].trim_end();
    let after = text[range.end..].trim_start();
    let (left, right) = (before.chars().next_back()?, after.chars().next()?);
    match (left, right) {
        ('>' | '}', '<' | '{' | '$') if !before.ends_with("=>") => Some(Setting::Markup),
        ('"' | '\'' | '`', _) if left == right => {
            let ahead = before[..before.len() - 1].chars().next_back();
            // `<a title="…"` ist ein Attribut, `text = "…"` eine Zuweisung.
            let in_tag = before.rfind('<') > before.rfind('>');
            Some(if in_tag && ahead == Some('=') {
                Setting::Attribute(left)
            } else {
                Setting::Quoted(left)
            })
        }
        _ => None,
    }
}

/// Wie gut passt das öffnende Tag vor dem Text zum Element?
fn likeness(text: &str, start: usize, clues: &Clues) -> i32 {
    let before = &text[..start];
    let Some(open) = before.rfind('<') else {
        return 0;
    };
    let tag = &before[open + 1..];
    let name: String = tag
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let mut score = 0;
    if !clues.tag.is_empty() && name.eq_ignore_ascii_case(&clues.tag) {
        score += 4;
    }
    let words: Vec<&str> = tag
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
        .collect();
    if !clues.id.is_empty() && words.contains(&clues.id.as_str()) {
        score += 4;
    }
    score
        + clues
            .classes
            .iter()
            .filter(|c| words.contains(&c.as_str()))
            .count()
            .min(3) as i32
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

struct Found {
    app: Vec<Hit>,
    tests: Vec<Hit>,
    /// Ein Test enthält den Text auch als Teil von etwas anderem.
    loose_test: bool,
}

fn find(files: &[SourceFile], clues: &Clues) -> Found {
    let mut found = Found {
        app: Vec::new(),
        tests: Vec::new(),
        loose_test: false,
    };
    let Some(pattern) = clues.text.as_deref().and_then(pattern) else {
        return found;
    };
    for file in files {
        for hit in pattern.find_iter(&file.text) {
            let Some(setting) = setting(&file.text, &hit.range()) else {
                found.loose_test |= file.test;
                continue;
            };
            let hit = Hit {
                file: file.name.clone(),
                line: line_of(&file.text, hit.start()),
                score: match setting {
                    Setting::Markup => 1 + likeness(&file.text, hit.start(), clues),
                    Setting::Quoted(_) => 0,
                    Setting::Attribute(_) => -2,
                },
                range: hit.range(),
                setting,
                test: file.test,
            };
            if hit.test {
                found.tests.push(hit);
            } else {
                found.app.push(hit);
            }
        }
    }
    found.app.sort_by_key(|h| std::cmp::Reverse(h.score));
    found
}

/// Die eine Stelle, die den Text zeigt, und die Tests, die ihn erwarten.
fn choose<'a>(found: &'a Found, clues: &Clues) -> Result<Vec<&'a Hit>, Direct> {
    let Some(best) = found.app.first() else {
        return Err(Direct::Missing);
    };
    let equal: Vec<&Hit> = found.app.iter().filter(|h| h.score == best.score).collect();
    let chosen = if equal.len() == 1 {
        best
    } else {
        // In einer reinen Seite stehen gleiche Texte in der Reihenfolge, in der
        // sie zu sehen sind. Code hält sich nicht daran.
        let page = equal
            .iter()
            .all(|h| h.file == best.file && matches!(extension(&h.file), "html" | "htm"));
        match clues.nth.checked_sub(1).and_then(|i| equal.get(i)) {
            Some(hit) if page && clues.of == equal.len() => hit,
            _ => return Err(Direct::Several),
        }
    };
    let others = || {
        found
            .app
            .iter()
            .filter(|h| h.range != chosen.range || h.file != chosen.file)
    };
    // Vergleicht oder setzt Code denselben Text, gehört er zusammen.
    if others().any(|h| matches!(h.setting, Setting::Quoted(_))) {
        return Err(Direct::Several);
    }
    if found.loose_test || (!found.tests.is_empty() && others().next().is_some()) {
        return Err(Direct::Tests);
    }
    Ok(std::iter::once(chosen).chain(&found.tests).collect())
}

/// Ob ein Text direkt geht, und wo das Element vermutlich entsteht.
pub fn locate(root: &Path, clues: &Clues) -> (Option<Direct>, Vec<Place>) {
    let files = files(root);
    let found = find(&files, clues);
    let direct = clues.text.as_ref().map(|_| match choose(&found, clues) {
        Ok(_) => Direct::Ready,
        Err(reason) => reason,
    });
    let mut places: Vec<Place> = clues.origin.iter().filter_map(|o| own(root, o)).collect();
    let mut add = |file: &str, line: usize| {
        let place = Place {
            file: file.to_string(),
            line,
        };
        if places.len() < MAX_PLACES && !places.contains(&place) {
            places.push(place);
        }
    };
    if let Ok(chosen) = choose(&found, clues) {
        add(&chosen[0].file, chosen[0].line);
    } else {
        for hit in found.app.iter().filter(|h| h.score >= 0) {
            add(&hit.file, hit.line);
        }
    }
    // Ohne eigenen Text helfen Kennung und Klassen, die seltenste zuerst.
    let mut names: Vec<Vec<(&str, usize)>> = std::iter::once(&clues.id)
        .chain(&clues.classes)
        .filter(|n| !n.is_empty())
        .map(|n| mentions(&files, n))
        .filter(|m| !m.is_empty())
        .collect();
    names.sort_by_key(Vec::len);
    if let Some(rarest) = names.first() {
        for (file, line) in rarest {
            add(file, *line);
        }
    }
    (direct, places)
}

/// Wo `name` in Markup als Kennung oder Klasse steht.
fn mentions<'a>(files: &'a [SourceFile], name: &str) -> Vec<(&'a str, usize)> {
    let name = regex::escape(name);
    let Ok(pattern) = Regex::new(&format!(
        r#"(?:id|class|className|class:list)\s*=\s*\{{?["'`](?:[^"'`]*\s)?{name}(?:\s[^"'`]*)?["'`]"#
    )) else {
        return Vec::new();
    };
    files
        .iter()
        .filter(|f| !f.test)
        .flat_map(|f| {
            pattern
                .find_iter(&f.text)
                .map(|m| (f.name.as_str(), line_of(&f.text, m.start())))
        })
        .collect()
}

/// Die Angabe eines Frameworks nennt einen Pfad in der Kopie. Gültig ist nur,
/// was es so auch im Projekt gibt.
fn own(root: &Path, origin: &Place) -> Option<Place> {
    let path = origin.file.replace('\\', "/");
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    (0..parts.len())
        .map(|i| parts[i..].join("/"))
        .find(|p| {
            Path::new(p)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
                && root.join(p).is_file()
        })
        .map(|file| Place {
            file,
            line: origin.line,
        })
}

/// Der neue Text in der Schreibweise seiner Stelle.
fn written(new: &str, hit: &Hit) -> Result<String, SourceError> {
    let ext = extension(&hit.file).to_ascii_lowercase();
    match hit.setting {
        Setting::Markup => {
            let page = matches!(ext.as_str(), "html" | "htm");
            let component = matches!(ext.as_str(), "svelte" | "vue" | "astro");
            Ok(new
                .chars()
                .map(|c| match c {
                    '&' => "&amp;".to_string(),
                    '<' => "&lt;".into(),
                    '>' => "&gt;".into(),
                    // In Code steht das Markup selbst in einer Zeichenkette, und
                    // geschweifte Klammern begännen einen Ausdruck.
                    '{' | '}' | '`' | '$' | '\\' if !page => format!("&#{};", c as u32),
                    '"' | '\'' if !page && !component => format!("&#{};", c as u32),
                    c => c.to_string(),
                })
                .collect())
        }
        Setting::Quoted(quote) | Setting::Attribute(quote) => {
            // Ob der Text später als HTML gelesen wird, ist hier nicht zu sehen.
            if new.contains(['<', '>']) {
                return Err(SourceError::Characters);
            }
            let attribute = matches!(hit.setting, Setting::Attribute(_));
            Ok(new
                .chars()
                .map(|c| match c {
                    '"' if attribute && quote == '"' => "&quot;".to_string(),
                    '\'' if attribute && quote == '\'' => "&#39;".into(),
                    c if attribute => c.to_string(),
                    '\\' => "\\\\".into(),
                    '$' if quote == '`' => "\\$".into(),
                    c if c == quote => format!("\\{c}"),
                    c => c.to_string(),
                })
                .collect())
        }
    }
}

/// Tauscht den Text aus und nennt die geänderten Dateien.
pub fn replace(root: &Path, clues: &Clues, new: &str) -> Result<Vec<String>, SourceError> {
    let new = new.split_whitespace().collect::<Vec<_>>().join(" ");
    if new.is_empty() || new.chars().count() > MAX_TEXT || new.chars().any(char::is_control) {
        return Err(SourceError::Length);
    }
    let mut files = files(root);
    let found = find(&files, clues);
    let mut hits = choose(&found, clues).map_err(|_| SourceError::NotDirect)?;
    // Von hinten nach vorn, damit frühere Stellen gültig bleiben.
    hits.sort_by_key(|h| std::cmp::Reverse(h.range.start));
    let mut changed: Vec<String> = Vec::new();
    for hit in hits {
        let text = written(&new, hit)?;
        if let Some(file) = files.iter_mut().find(|f| f.name == hit.file) {
            file.text.replace_range(hit.range.clone(), &text);
            if !changed.contains(&hit.file) {
                changed.push(hit.file.clone());
            }
        }
    }
    for file in files.iter().filter(|f| changed.contains(&f.name)) {
        let path = root.join(&file.name);
        with_path_lock(&path, || write_atomic(&path, file.text.as_bytes()))?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    fn clues(tag: &str, text: &str) -> Clues {
        Clues {
            text: Some(text.into()),
            tag: tag.into(),
            nth: 1,
            of: 1,
            ..Clues::default()
        }
    }

    fn read(dir: &tempfile::TempDir, file: &str) -> String {
        fs::read_to_string(dir.path().join(file)).unwrap()
    }

    #[test]
    fn aendert_genau_die_gemeinte_stelle() {
        let dir = project(&[(
            "index.html",
            "<title>Einkauf</title>\n<h1>\n  Einkauf\n</h1><a title=\"Einkauf\">Einkaufsliste</a>",
        )]);
        let found = locate(dir.path(), &clues("h1", "Einkauf"));
        assert_eq!(found.0, Some(Direct::Ready));
        assert_eq!(
            found.1,
            [Place {
                file: "index.html".into(),
                line: 3
            }]
        );
        let changed = replace(
            dir.path(),
            &clues("h1", "Einkauf"),
            " Obst &\n Gemüse {neu}",
        )
        .unwrap();
        assert_eq!(changed, ["index.html"]);
        assert_eq!(
            read(&dir, "index.html"),
            "<title>Einkauf</title>\n<h1>\n  Obst &amp; Gemüse {neu}\n</h1><a title=\"Einkauf\">Einkaufsliste</a>"
        );
    }

    #[test]
    fn gleiche_texte_nur_in_reinen_seiten_nach_reihenfolge() {
        let page = "<button>Los</button><button>Los</button>";
        let second = Clues {
            nth: 2,
            of: 2,
            ..clues("button", "Los")
        };
        let dir = project(&[("index.html", page)]);
        replace(dir.path(), &second, "Weiter").unwrap();
        assert_eq!(
            read(&dir, "index.html"),
            "<button>Los</button><button>Weiter</button>"
        );
        // Zeigt die Seite mehr davon, als im Quelltext steht, ist nichts sicher.
        let dir = project(&[("index.html", page)]);
        let third = Clues { of: 3, ..second };
        assert_eq!(locate(dir.path(), &third).0, Some(Direct::Several));
        let dir = project(&[("App.svelte", page)]);
        assert_eq!(locate(dir.path(), &third).0, Some(Direct::Several));
        assert!(matches!(
            replace(dir.path(), &third, "x"),
            Err(SourceError::NotDirect)
        ));
        assert_eq!(read(&dir, "App.svelte"), page);
    }

    #[test]
    fn code_der_denselben_text_benutzt_verhindert_die_direkte_aenderung() {
        let dir = project(&[
            ("index.html", "<button id=\"b\">Start</button>"),
            ("app.js", "b.textContent = an ? 'Stopp' : 'Start';"),
        ]);
        assert_eq!(
            locate(dir.path(), &clues("button", "Start")).0,
            Some(Direct::Several)
        );
        assert_eq!(
            locate(dir.path(), &clues("button", "3 offen")).0,
            Some(Direct::Missing)
        );
    }

    #[test]
    fn schreibt_in_der_schreibweise_der_stelle() {
        let dir = project(&[
            ("src/liste.js", "el.innerHTML = `<b class=\"x\">Neu</b>`;"),
            ("src/texte.json", "{\"leer\": \"Noch nichts da\"}"),
            ("src/App.svelte", "<p>Los geht&apos;s</p>"),
        ]);
        replace(dir.path(), &clues("b", "Neu"), "`${x}` & 'y'").unwrap();
        assert_eq!(
            read(&dir, "src/liste.js"),
            "el.innerHTML = `<b class=\"x\">&#96;&#36;&#123;x&#125;&#96; &amp; &#39;y&#39;</b>`;"
        );
        let empty = clues("p", "Noch nichts da");
        assert!(matches!(
            replace(dir.path(), &empty, "a <b>"),
            Err(SourceError::Characters)
        ));
        replace(dir.path(), &empty, "Alles \"leer\" \\o/").unwrap();
        assert_eq!(
            read(&dir, "src/texte.json"),
            r#"{"leer": "Alles \"leer\" \\o/"}"#
        );
        replace(dir.path(), &clues("p", "Los geht's"), "Auf geht's").unwrap();
        assert_eq!(read(&dir, "src/App.svelte"), "<p>Auf geht's</p>");
        for bad in ["", "  \n", &"x".repeat(MAX_TEXT + 1)] {
            assert!(matches!(
                replace(dir.path(), &clues("p", "Auf geht's"), bad),
                Err(SourceError::Length)
            ));
        }
    }

    #[test]
    fn tests_aendern_sich_nur_mit_wenn_es_eindeutig_ist() {
        let page = ("index.html", "<h1>Liste</h1>");
        let dir = project(&[page, ("test/a.test.js", "assert.equal(h1, 'Liste')")]);
        let mut changed = replace(dir.path(), &clues("h1", "Liste"), "Plan").unwrap();
        changed.sort();
        assert_eq!(changed, ["index.html", "test/a.test.js"]);
        assert_eq!(read(&dir, "test/a.test.js"), "assert.equal(h1, 'Plan')");

        let dir = project(&[page, ("test/a.test.js", "assert.match(h1, /Liste/)")]);
        assert_eq!(
            locate(dir.path(), &clues("h1", "Liste")).0,
            Some(Direct::Tests)
        );
    }

    #[test]
    fn versionierte_quellen_in_ignorierten_ordnern_zaehlen() {
        let page = "<h1>Liste</h1>";
        let dir = project(&[
            (".gitignore", "gen/\n"),
            ("gen/index.html", page),
            ("dist/index.html", page),
            ("design/index.html", page),
        ]);
        crate::git::track_all(dir.path());
        fs::write(dir.path().join("gen/lokal.html"), page).unwrap();
        fs::write(dir.path().join(".gitignore"), "gen/\ndesign/\n").unwrap();
        let names: Vec<String> = files(dir.path()).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["gen/index.html"]);
    }

    #[test]
    fn findet_elemente_ohne_text_ueber_kennung_klasse_und_framework() {
        let dir = project(&[
            (".gitignore", "aus/"),
            ("aus/index.html", "<div class=\"karte\">"),
            ("node_modules/x/index.html", "<div class=\"karte\">"),
            (
                "index.html",
                "<div class=\"rand\">\n<div class=\"rand karte\">",
            ),
        ]);
        let by_class = Clues {
            classes: vec!["rand".into(), "karte".into()],
            ..Clues::default()
        };
        assert_eq!(
            locate(dir.path(), &by_class),
            (
                None,
                vec![Place {
                    file: "index.html".into(),
                    line: 2
                }]
            )
        );
        let origin = |file: &str| Clues {
            origin: Some(Place {
                file: file.into(),
                line: 7,
            }),
            ..Clues::default()
        };
        let found = locate(dir.path(), &origin("/tmp/kopie/produkt/index.html")).1;
        assert_eq!(found[0].file, "index.html");
        assert_eq!(found[0].line, 7);
        assert!(locate(dir.path(), &origin("../../etc/passwd")).1.is_empty());
    }
}
