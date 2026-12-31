//! Titel und Text für den Vorschlag beim Git-Dienst, auf Deutsch wie alle von
//! der App.

use std::fmt::Write;

use super::tidy::title;
use super::{Kind, Sum, Target};

pub fn pull_request(target: &Target, after: &Sum) -> (String, String) {
    let mut body = String::from(
        "Von DEVwerft vorgeschlagen: ein kleiner Schritt, damit der Code \
         übersichtlich bleibt. Am Verhalten soll sich nichts ändern.\n\n",
    );
    match target.kind {
        Kind::Unused => {
            body.push_str("Im ganzen Projekt benutzte das niemand:\n");
            for find in &target.finds {
                let path = &find.places[0].path;
                let _ = match &find.name {
                    Some(name) => writeln!(body, "- `{name}` in `{path}`"),
                    None => writeln!(body, "- `{path}`"),
                };
            }
        }
        Kind::Double => {
            body.push_str("Das stand doppelt im Projekt:\n");
            for place in target.places() {
                let _ = writeln!(
                    body,
                    "- `{}`, Zeilen {} bis {}",
                    place.path, place.from, place.to
                );
            }
        }
        Kind::Long => {
            let _ = writeln!(
                body,
                "Ein Teil von `{}` hat jetzt eine eigene Datei.",
                target.finds[0].places[0].path
            );
        }
    }
    body.push_str("\n| Zeilen | vorher | nachher |\n|---|---|---|\n");
    let old = &target.before;
    for (name, before, after) in [
        ("Code insgesamt", old.lines, after.lines),
        ("Unbenutzt", old.dead, after.dead),
        ("Doppelt", old.doubled, after.doubled),
        ("Zu viel in langen Dateien", old.excess, after.excess),
    ] {
        let _ = writeln!(body, "| {name} | {before} | {after} |");
    }
    body.push_str(
        "\nAlle Prüfungen, die vorher grün waren, sind es noch, und kein Test wurde geändert. \
         Hat das Projekt aufgehobene Klickwege, klappen sie im Browser weiterhin. Prüfungen sehen \
         nicht alles, bitte sieh es dir vor dem Übernehmen an.\n",
    );
    (title(target.kind).to_string(), body)
}
