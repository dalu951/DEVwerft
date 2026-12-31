//! Was DEVwerft nach der Suche in den Vorschlag schreibt (ADR-0156), deutsch
//! wie alle Texte an den Git-Dienst.

use super::mend::{Search, missing};

pub(super) const NOTHING_LEFT: &str =
    "Mehr war in diesem Vorschlag nicht, deshalb ist er geschlossen.";
pub(super) const OUTDATED: &str = "Vom DEVwerft-Autopiloten geschlossen: Auf dem neuesten Stand des \
                                   Hauptzweigs bleibt nichts mehr zu aktualisieren.";

/// Namen stehen als Code da: `@firma/paket` würde sonst jemanden anschreiben.
fn code(text: &str) -> String {
    format!("`{}`", text.replace(['`', '\n', '\r'], " "))
}

pub(super) fn verdict(search: &Search) -> String {
    let mut text = String::from("Vom DEVwerft-Autopiloten geprüft.\n\n");
    if search.culprits.is_empty() {
        text.push_str(
            "Die CI war mit allen Updates zusammen rot. Dieser Vorschlag enthält jetzt nur die, mit denen \
             sie grün war. Welches der übrigen stört, blieb innerhalb der erlaubten CI-Läufe offen.",
        );
        return text;
    }
    text.push_str("Zurückgelegt, weil die CI damit rot wird:\n");
    for step in &search.culprits {
        text.push_str(&format!(
            "- {} {} → {}\n",
            code(&step.name),
            code(&step.from.join(", ")),
            code(&step.to.join(", "))
        ));
    }
    if !search.checks.is_empty() {
        let names: Vec<String> = search.checks.iter().map(|c| code(c)).collect();
        text.push_str(&format!("\nRote Prüfungen: {}\n", names.join(", ")));
    }
    text.push_str("\nDEVwerft versucht es wieder, sobald eine andere Version erscheint.");
    let open = missing(&missing(&search.whole, &search.culprits), &search.good);
    if !open.is_empty() {
        let names: Vec<String> = open.iter().map(|s| code(&s.name)).collect();
        text.push_str(&format!(
            "\n\nIn diesem Vorschlag fehlen außerdem, weil sie sich nicht mehr prüfen ließen: {}",
            names.join(", ")
        ));
    }
    text
}
