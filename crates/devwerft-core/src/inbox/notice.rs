//! Texte der Mitteilungen auf dem Rechner. Sie enthalten den Projektnamen, aber
//! keine Texte von Dritten (Titel von Pull Requests, Namen von Prüfungen).

use super::{Item, Reason};

/// Mehr einzelne Mitteilungen auf einmal wären nur Lärm.
const SINGLE: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Eine Mitteilung je Eintrag, bei vielen auf einmal eine gemeinsame.
pub fn notices(items: &[Item], language: &str) -> Vec<Notice> {
    let english = language == "en";
    if items.len() > SINGLE {
        return vec![Notice {
            title: "DEVwerft".into(),
            body: if english {
                format!("{} things are waiting for you.", items.len())
            } else {
                format!("{} Dinge warten auf dich.", items.len())
            },
        }];
    }
    items
        .iter()
        .map(|item| {
            let (de, en) = sentence(item.reason);
            Notice {
                title: if item.project_name.is_empty() {
                    "DEVwerft".into()
                } else {
                    item.project_name.clone()
                },
                body: if english { en } else { de }.into(),
            }
        })
        .collect()
}

fn sentence(reason: Reason) -> (&'static str, &'static str) {
    match reason {
        Reason::AgentAsks => (
            "Der Agent hat eine Frage und wartet auf deine Antwort.",
            "The agent has a question and is waiting for your answer.",
        ),
        Reason::AgentWantsPermission => (
            "Der Agent braucht deine Freigabe, um weiterzuarbeiten.",
            "The agent needs your permission to carry on.",
        ),
        Reason::Confirm => (
            "Schau dir an, was entstehen soll. Danach geht es von selbst weiter.",
            "See what is going to be built. After that it carries on by itself.",
        ),
        Reason::Stuck => (
            "Ein Schritt klappt so nicht. Du entscheidest, wie es weitergeht.",
            "One step does not work this way. You decide how to go on.",
        ),
        Reason::Agent => (
            "Der Agent muss neu angemeldet oder eingerichtet werden.",
            "The agent needs to be signed in or set up again.",
        ),
        Reason::Secrets => (
            "In deinen Dateien stehen Zugangsdaten.",
            "Your files contain credentials.",
        ),
        Reason::Keys => (
            "Dein Produkt braucht einen Zugangsschlüssel.",
            "Your product needs an access key.",
        ),
        Reason::Overslept => (
            "Der vorgemerkte Bau hat nicht begonnen. Du entscheidest, wann es losgeht.",
            "The scheduled build did not start. You decide when it begins.",
        ),
        Reason::Problem => ("Es gibt ein Problem.", "There is a problem."),
        Reason::Budget => (
            "Dein Budget ist aufgebraucht, Agenten warten.",
            "Your budget is used up, agents are waiting.",
        ),
        Reason::Damaged => (
            "Einstellungen waren beschädigt, Agenten warten auf dich.",
            "Settings were damaged, agents are waiting for you.",
        ),
        Reason::Trust => (
            "Im Projekt gibt es Neues, das du dir erst ansehen solltest.",
            "There is something new in the project you should look at first.",
        ),
        Reason::Account => (
            "Ein Agent arbeitet mit deiner Anmeldung nicht ohne dich.",
            "With your sign-in, an agent does not work without you.",
        ),
        Reason::CiRed => ("Die CI ist rot.", "The CI is red."),
        Reason::ReviewReady => (
            "Ein Pull Request ist geprüft. Das Ergebnis wartet auf dich.",
            "A pull request has been reviewed. The result is waiting for you.",
        ),
        Reason::RepliesReady => (
            "Die Kommentare zu einem Pull Request sind abgearbeitet. Gib die Antworten frei.",
            "The comments on a pull request have been worked through. Approve the replies.",
        ),
        Reason::Finished => (
            "Der Agent ist fertig. Du kannst es dir ansehen.",
            "The agent is done. You can take a look.",
        ),
        Reason::TidyReady => (
            "Ein kleiner Aufräumvorschlag für deinen Code liegt bereit.",
            "A small cleanup of your code is ready for you to look at.",
        ),
        Reason::Failed => (
            "Der Agent hat es nicht geschafft.",
            "The agent did not manage it.",
        ),
        Reason::LimitReached => (
            "Die Nutzungsgrenze ist erreicht. Du kannst später weitermachen lassen.",
            "The usage limit is reached. You can let it continue later.",
        ),
        Reason::ProductReady => (
            "Gebaut und getestet. Du kannst es dir jetzt ansehen.",
            "Built and tested. You can take a look now.",
        ),
        Reason::ModelReady => (
            "Dein lokales Modell ist eingerichtet und geprüft.",
            "Your local model is set up and checked.",
        ),
        Reason::ModelFailed => (
            "Das lokale Modell ist nicht einsatzbereit.",
            "The local model is not ready to use.",
        ),
        Reason::Interrupted => (
            "Eine Automation wurde unterbrochen, weil DEVwerft beendet wurde.",
            "An automation was interrupted because DEVwerft was closed.",
        ),
        Reason::CutOff => (
            "DEVwerft wurde beendet, bevor der Agent fertig war. Du kannst weitermachen lassen.",
            "DEVwerft was closed before the agent was done. You can let it continue.",
        ),
        Reason::Unanswered => (
            "Der Agent wartete auf deine Antwort, als DEVwerft beendet wurde.",
            "The agent was waiting for your answer when DEVwerft was closed.",
        ),
        Reason::SiteDown => (
            "Dein Produkt ist gerade nicht erreichbar.",
            "Your product cannot be reached right now.",
        ),
        Reason::SiteElsewhere => (
            "Unter der Adresse deines Produkts erscheint etwas anderes.",
            "Something else appears at the address of your product.",
        ),
        Reason::CertificateInvalid => (
            "Browser warnen vor deinem Produkt, weil das Zertifikat nicht gilt.",
            "Browsers warn about your product because its certificate is not valid.",
        ),
        Reason::CertificateSoon => (
            "Das Zertifikat deines Produkts läuft bald ab.",
            "Your product's certificate expires soon.",
        ),
        Reason::DomainSoon => (
            "Die Domain deines Produkts läuft bald ab.",
            "Your product's domain expires soon.",
        ),
        Reason::SiteFaults => (
            "In deinem Produkt sind Fehler aufgetreten.",
            "Errors have occurred in your product.",
        ),
        Reason::Repeated => (
            "Eine Automation könnte dir etwas abnehmen, das du oft aufträgst.",
            "An automation could take over something you often ask for.",
        ),
        Reason::FixReady => (
            "In deinem Produkt sind Fehler aufgetreten, die Korrektur liegt bereit.",
            "Errors have occurred in your product, the fix is ready.",
        ),
        Reason::GapReady => (
            "Dein Produkt im Netz hat eine bekannte Sicherheitslücke, die geprüfte Korrektur liegt bereit.",
            "Your product online has a known security gap, the checked fix is ready.",
        ),
        Reason::GapHarmful => (
            "In deinem Produkt im Netz steckt ein Baustein, der als Schadsoftware gemeldet ist.",
            "Your product online contains a building block reported as malware.",
        ),
        Reason::GapClosed => (
            "DEVwerft hat eine Sicherheitslücke in deinem Produkt im Netz geschlossen.",
            "DEVwerft has closed a security gap in your product online.",
        ),
        Reason::GapShaky => (
            "Eine Sicherheitskorrektur ist online, dein Produkt läuft dort aber nicht wie geprüft.",
            "A security fix is online, but your product does not run there as checked.",
        ),
        Reason::SiteReports => (
            "Jemand hat in deinem Produkt etwas gemeldet.",
            "Someone has reported something in your product.",
        ),
    }
}
