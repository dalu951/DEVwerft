//! Bestandene Klickwege als dauerhafte Tests im Projekt (ADR-0125). Die Datei
//! gehört zum Code: Sie steht in Git und geht beim Zurückgehen mit. Schreiben
//! darf sie nur DEVwerft, nie der Agent, den sie prüft.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

use super::route::{Route, sound};
use crate::storage::write_atomic;

/// Relativ zur Wurzel des Projekts, mit `/` auch unter Windows.
pub const KEPT: &str = ".devwerft/klickwege.json";
/// Mehr hat DEVwerft nie geschrieben.
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct File {
    routes: Vec<Route>,
}

/// Die aufgehobenen Klickwege. Ohne Datei gibt es keine; eine unlesbare ist
/// ein Fehler, damit niemand sie für leer hält.
pub fn kept(project: &Path) -> Result<Vec<Route>, String> {
    let path = project.join(KEPT);
    let meta = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err.to_string()),
    };
    // Ein Verweis könnte aus dem Projekt hinausführen.
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(format!("{KEPT}: keine gewöhnliche Datei"));
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("{KEPT}: {e}"))?;
    parse(&text)
}

pub(crate) fn parse(text: &str) -> Result<Vec<Route>, String> {
    let file: File = serde_json::from_str(text).map_err(|e| format!("{KEPT}: {e}"))?;
    match file.routes.iter().find(|r| !sound(&r.steps)) {
        Some(route) => Err(format!("{KEPT}: „{}“ beweist nichts", route.feature)),
        None => Ok(file.routes),
    }
}

/// Schreibt die Klickwege, je Schritt eine Zeile. `false`, wenn sie schon so
/// dastehen.
pub fn keep(project: &Path, routes: &[Route], language: &str) -> io::Result<bool> {
    let path = project.join(KEPT);
    let is_file = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
    if kept(project).is_ok_and(|now| now == routes) && (is_file || routes.is_empty()) {
        return Ok(false);
    }
    write_atomic(&path, render(routes, language)?.as_bytes())?;
    Ok(true)
}

fn render(routes: &[Route], language: &str) -> io::Result<String> {
    let about = if language == "en" {
        "DEVwerft plays these steps in the browser after every change. It updates this file itself."
    } else {
        "Diese Schritte spielt DEVwerft nach jeder Änderung im Browser nach. Die Datei pflegt es selbst."
    };
    let mut list = Vec::new();
    for route in routes {
        let steps = route
            .steps
            .iter()
            .map(|s| Ok(format!("        {}", serde_json::to_string(s)?)))
            .collect::<io::Result<Vec<_>>>()?;
        list.push(format!(
            "    {{\n      \"feature\": {},\n      \"steps\": [\n{}\n      ]\n    }}",
            serde_json::to_string(&route.feature)?,
            steps.join(",\n")
        ));
    }
    Ok(format!(
        "{{\n  \"about\": {},\n  \"routes\": [\n{}\n  ]\n}}\n",
        serde_json::to_string(about)?,
        list.join(",\n")
    ))
}

/// Zieht einen Text nach, den der Mensch selbst geändert hat. `true`, wenn die
/// Datei jetzt anders ist.
pub fn follow(project: &Path, old: &str, new: &str, language: &str) -> Result<bool, String> {
    let mut routes = kept(project)?;
    routes.iter_mut().for_each(|r| r.follow(old, new));
    keep(project, &routes, language).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::Step;

    fn route(feature: &str, text: &str) -> Route {
        Route {
            feature: feature.into(),
            steps: vec![
                Step::Click { on: "Plus".into() },
                Step::Expect { text: text.into() },
            ],
        }
    }

    #[test]
    fn schreibt_lesbar_und_liest_dasselbe() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(kept(dir.path()), Ok(vec![]));
        assert!(!keep(dir.path(), &[], "de").unwrap());
        assert!(!dir.path().join(KEPT).exists());

        let routes = [
            route("„Zählen“ \"x\"", "1"),
            route("Suchen", "zwei\nZeilen"),
        ];
        assert!(keep(dir.path(), &routes, "de").unwrap());
        assert_eq!(kept(dir.path()).unwrap(), routes);
        assert!(!keep(dir.path(), &routes, "de").unwrap(), "unverändert");
        let text = fs::read_to_string(dir.path().join(KEPT)).unwrap();
        assert!(text.contains("\n        {\"do\":\"click\",\"on\":\"Plus\"},\n"));
        assert!(
            render(&routes, "en")
                .unwrap()
                .contains("after every change")
        );

        assert!(follow(dir.path(), "plus", "Mehr", "de").unwrap());
        assert!(!follow(dir.path(), "plus", "Mehr", "de").unwrap());
        let on = Step::Click { on: "Mehr".into() };
        assert_eq!(kept(dir.path()).unwrap()[1].steps[0], on);
        // Der letzte Weg kann wegfallen.
        assert!(keep(dir.path(), &[], "de").unwrap());
        assert_eq!(kept(dir.path()), Ok(vec![]));
    }

    #[test]
    fn unlesbares_gilt_nicht_als_leer() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".devwerft")).unwrap();
        for bad in [
            "<<<<<<< HEAD",
            r#"{"routes":[{"feature":"x","steps":[{"do":"reload"}]}]}"#,
        ] {
            fs::write(dir.path().join(KEPT), bad).unwrap();
            assert!(kept(dir.path()).is_err(), "{bad}");
        }
        assert!(keep(dir.path(), &[route("a", "1")], "de").unwrap());
        assert_eq!(kept(dir.path()).unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn folgt_keinem_verweis() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        fs::create_dir(dir.path().join(".devwerft")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(KEPT)).unwrap();
        assert!(kept(dir.path()).is_err());
        assert!(keep(dir.path(), &[route("a", "1")], "de").unwrap());
        assert_eq!(fs::read_to_string(outside.path()).unwrap(), "");
        assert_eq!(kept(dir.path()).unwrap().len(), 1);
    }

    #[test]
    fn erfundene_passwoerter_gelten_nicht_als_zugangsdaten() {
        let steps = [
            "Passwort",
            "password",
            "Password",
            "API key",
            "Token",
            "css:input[name=password]",
        ]
        .map(|on| Step::Type {
            on: on.into(),
            text: "Sommerwiese!2027xY".into(),
        });
        let route = Route {
            feature: "Anmelden mit password: geheim".into(),
            steps: steps.to_vec(),
        };
        let text = render(&[route], "en").unwrap();
        assert_eq!(crate::care::scan_secrets(KEPT, &text), []);
    }
}
