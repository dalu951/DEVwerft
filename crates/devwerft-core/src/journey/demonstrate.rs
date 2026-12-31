//! Der Probelauf im echten Browser als Teil der Endkontrolle (ADR-0063).
//! Klickwege vom letzten Mal laufen ohne Modell. Der Agent wird nur gefragt,
//! wenn sich am Produkt etwas geändert hat und ein Weg fehlt oder scheitert.

use super::drive::Problem;
use super::keys::standing;
use super::model::{Journey, LogKind};
use super::picture::language_name;
use super::trouble::Trouble;
use super::workshop::{CrewEvent, Workshop};
use crate::care::DirRunner;
use crate::ciwatch::FailedCheck;
use crate::foreign::{Source, clean};
use crate::publish::changed_since;
use crate::trial::{
    BarrierKind, DIR, Failure, FailureKind, Fault, FaultKind, Look, Report, Route, Shown, Tried,
    Usability, Visit, ask_again, ask_routes, parse_routes, save,
};

/// So viele Wünsche werden zusätzlich zu den Funktionen vorgeführt.
const MAX_WISHES: usize = 8;

/// Name des Arbeitsschritts für die laufende Anzeige.
const TOOL: &str = "browser";

/// Was die Vorführung ergab.
pub(super) struct Shows {
    pub report: Report,
    pub problems: Vec<Problem>,
    pub barriers: Vec<FailedCheck>,
}

impl<R: DirRunner + Clone> Workshop<'_, R> {
    /// Führt das Produkt vor. `None`, wenn hier kein Probelauf vorgesehen ist.
    pub(super) fn demonstrate(
        &mut self,
        journey: &Journey,
        commit: &str,
    ) -> Result<Option<Shows>, Trouble> {
        if self.supplies.show.is_none() {
            return Ok(None);
        }
        let before = journey.trial.as_ref();
        let known = |feature: &str| {
            before
                .and_then(|b| b.features.iter().find(|s| s.feature == feature))
                .cloned()
        };
        let mut shown: Vec<Shown> = features(journey)
            .into_iter()
            .map(|feature| {
                let old = known(&feature).unwrap_or_default();
                Shown {
                    feature,
                    route: old.route,
                    skip: old.skip,
                    ..Shown::default()
                }
            })
            .collect();

        let routes: Vec<Route> = shown.iter().filter_map(|s| s.route.clone()).collect();
        let first = self.watch(journey, &routes)?;
        let mut leaked = first.leaked;
        let mut faults = first.faults;
        let mut usability = first.usability;
        enter(&mut shown, first.tried);
        // Ohne neuen Code gibt es keine neuen Klickwege. Sonst kostete jede
        // tägliche Pflege Tokens für dieselbe Antwort. Ohne Stand hat der Mensch
        // selbst um einen neuen Probelauf gebeten.
        let changed = before.is_none_or(|b| {
            b.unseen.is_some()
                || b.commit.is_empty()
                || changed_since(&journey.project, &b.commit, commit)
        });
        let usable = first.unseen.is_none() && !faults.iter().any(|f| f.kind.blocking());
        if usable && changed {
            let asked = self.learn(journey, &mut shown, &first.outline)?;
            if !asked.is_empty() {
                let second = self.watch(journey, &asked)?;
                leaked |= second.leaked;
                enter(&mut shown, second.tried);
                merge(&mut faults, second.faults);
                if let Some(more) = second.usability {
                    usability.get_or_insert_default().merge(more);
                }
            }
        }
        for entry in &mut shown {
            // Ein Weg, der nichts beweist, sagt nichts über das Produkt.
            if entry
                .failure
                .as_ref()
                .is_some_and(|f| f.kind == FailureKind::ProvesNothing)
            {
                *entry = Shown {
                    feature: std::mem::take(&mut entry.feature),
                    ..Shown::default()
                };
            }
        }

        let state = standing(&self.keys());
        let mut problems: Vec<Problem> = faults
            .iter()
            .map(|f| fault_problem(f, &journey.language))
            .chain(
                shown
                    .iter()
                    .filter_map(|s| shown_problem(s, &journey.language)),
            )
            .collect();
        if !state.is_empty() {
            for problem in &mut problems {
                problem
                    .check
                    .excerpt
                    .get_or_insert_default()
                    .push_str(&state);
            }
        }
        if leaked {
            problems.push(leaked_key(&journey.language));
        }
        let report = Report {
            at: chrono::Utc::now().timestamp(),
            commit: commit.to_string(),
            unseen: first.unseen,
            faults,
            pictures: first.pictures,
            features: shown,
            usability,
        };
        if let Err(err) = save(&journey.project, &report) {
            crate::diagnostics::fault("Probelauf nicht abgelegt", err);
        }
        let barriers = report
            .usability
            .as_ref()
            .map(|u| barrier_checks(u, &journey.language))
            .unwrap_or_default();
        Ok(Some(Shows {
            report,
            problems,
            barriers,
        }))
    }

    /// Prüft eine Nachbesserung an der Bedienbarkeit, bevor sie in den
    /// Hauptstand kommt: Jede Funktion klappt noch, und es ist besser als vorher.
    pub(super) fn still_works(&mut self, journey: &Journey) -> Result<(), Trouble> {
        let Some(before) = &journey.trial else {
            return Ok(());
        };
        let routes: Vec<Route> = before
            .features
            .iter()
            .filter(|s| s.failure.is_none())
            .filter_map(|s| s.route.clone())
            .collect();
        let after = self.watch(journey, &routes)?;
        let broken: Vec<String> = after
            .tried
            .iter()
            .filter_map(|t| {
                let failure = t.failure.as_ref()?;
                let detail = clean(Source::Page, &failure.detail).text;
                Some(format!("„{}“ stopped working. {detail}", t.route.feature))
            })
            .chain(
                after
                    .faults
                    .iter()
                    .filter(|f| before.faults.iter().all(|b| b.kind != f.kind))
                    .map(|f| clean(Source::Page, &f.detail).text),
            )
            .collect();
        if after.leaked {
            return Err(Trouble::Failed(
                "The change sends an access key to the browser.".into(),
            ));
        }
        if !broken.is_empty() {
            return Err(Trouble::Failed(broken.join("\n")));
        }
        let places = |u: &Option<Usability>| u.as_ref().map(Usability::places);
        match (places(&before.usability), places(&after.usability)) {
            (Some(old), Some(new)) if new < old => Ok(()),
            (_, None) => Err(Trouble::Failed(
                "The browser could not measure the page afterwards.".into(),
            )),
            _ => Err(Trouble::Failed(
                "The measurement afterwards found just as many barriers.".into(),
            )),
        }
    }

    fn watch(&mut self, journey: &Journey, routes: &[Route]) -> Result<Visit, Trouble> {
        self.stopped()?;
        (self.emit)(CrewEvent::Activity {
            tool: TOOL.into(),
            detail: String::new(),
        });
        let visit = self
            .supplies
            .show
            .map(|show| {
                show(&Look {
                    project: &journey.project,
                    language: &journey.language,
                    routes,
                })
            })
            .unwrap_or_default();
        self.stopped()?;
        if visit.cancelled {
            return Err(Trouble::Cancelled);
        }
        Ok(visit)
    }

    /// Fragt nach fehlenden und gescheiterten Klickwegen. Gibt die neuen
    /// zurück; ein unveränderter gilt als bestätigt und wird nicht wiederholt.
    fn learn(
        &mut self,
        journey: &Journey,
        shown: &mut [Shown],
        outline: &str,
    ) -> Result<Vec<Route>, Trouble> {
        let open: Vec<String> = shown
            .iter()
            .filter(|s| s.failure.is_some() || (s.route.is_none() && s.skip.is_none()))
            .map(|s| s.feature.clone())
            .collect();
        if open.is_empty() {
            return Ok(Vec::new());
        }
        // Die Seite kann Texte von Fremden zeigen, die zu ihr gehören.
        let page = |text: &str| clean(Source::Page, text).text;
        let failed: Vec<(Route, Failure)> = shown
            .iter()
            .filter_map(|s| {
                let mut failure = s.failure.clone()?;
                failure.detail = page(&failure.detail);
                Some((s.route.clone()?, failure))
            })
            .collect();
        let language = language_name(&journey.language);
        let prompt = ask_routes(
            &(journey.goal() + &standing(&self.keys())),
            language,
            &open,
            &wishes(journey),
            &page(outline),
            &failed,
        );
        let answer = self.ask(
            prompt,
            |text| parse_routes(text, &open),
            |reason| ask_again(reason, language),
        );
        let found = match answer {
            Ok(found) => found,
            // Ohne brauchbare Antwort bleibt offen, was offen war. Das hält
            // ein fertiges Produkt nicht auf.
            Err(Trouble::Failed(_)) => return Ok(Vec::new()),
            Err(other) => return Err(other),
        };
        let mut routes = Vec::new();
        for (feature, answer) in found {
            let Some(entry) = shown.iter_mut().find(|s| s.feature == feature) else {
                continue;
            };
            match answer {
                Ok(route) if entry.route.as_ref() == Some(&route) => {}
                Ok(route) => routes.push(route),
                Err(reason) => {
                    *entry = Shown {
                        feature,
                        skip: Some(reason),
                        ..Shown::default()
                    };
                }
            }
        }
        Ok(routes)
    }
}

/// Was vorgeführt wird: die bestätigten Funktionen und eingebaute Wünsche.
fn features(journey: &Journey) -> Vec<String> {
    let mut list: Vec<String> = journey
        .picture
        .iter()
        .flat_map(|p| &p.features)
        .map(|f| f.title.trim().to_string())
        .collect();
    list.extend(wishes(journey));
    let mut seen = std::collections::BTreeSet::new();
    list.retain(|f| !f.is_empty() && seen.insert(f.clone()));
    list
}

fn wishes(journey: &Journey) -> Vec<String> {
    let mut list: Vec<String> = journey
        .log
        .iter()
        .filter(|e| e.kind == LogKind::WishPlanned)
        .take(MAX_WISHES)
        .map(|e| e.detail.trim().to_string())
        .collect();
    list.reverse();
    list
}

fn enter(shown: &mut [Shown], tried: Vec<Tried>) {
    for t in tried {
        if let Some(entry) = shown.iter_mut().find(|s| s.feature == t.route.feature) {
            *entry = Shown {
                feature: t.route.feature.clone(),
                route: Some(t.route),
                failure: t.failure,
                skip: None,
                before: t.before,
                after: t.after,
            };
        }
    }
}

fn merge(faults: &mut Vec<Fault>, more: Vec<Fault>) {
    for fault in more {
        if !faults.iter().any(|f| f.kind == fault.kind) {
            faults.push(fault);
        }
    }
}

fn problem(name: String, excerpt: String, blocking: bool) -> Problem {
    Problem {
        check: FailedCheck {
            name,
            excerpt: Some(clean(Source::Page, &excerpt).text),
            own: true,
            ..Default::default()
        },
        blocking,
    }
}

/// Je Art der Hürde ein Befund, damit bekannte Lücken einzeln bekannt bleiben.
fn barrier_checks(usability: &Usability, language: &str) -> Vec<FailedCheck> {
    let mut kinds: Vec<BarrierKind> = usability.barriers.iter().map(|b| b.kind).collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
        .into_iter()
        .map(|kind| {
            let parts: Vec<String> = usability
                .barriers
                .iter()
                .filter(|b| b.kind == kind)
                .map(|b| b.brief())
                .collect();
            problem(barrier_name(kind, language).into(), parts.join("\n"), false).check
        })
        .collect()
}

fn barrier_name(kind: BarrierKind, language: &str) -> &'static str {
    let (de, en) = match kind {
        BarrierKind::Contrast => ("Schrift ist schwer zu lesen", "Text is hard to read"),
        BarrierKind::Names => (
            "Knöpfe oder Felder ohne Namen",
            "Buttons or fields without a name",
        ),
        BarrierKind::Pictures => ("Bilder ohne Beschreibung", "Pictures without a description"),
        BarrierKind::Keyboard => (
            "Nicht alles geht ohne Maus",
            "Not everything works without a mouse",
        ),
        BarrierKind::Focus => (
            "Ohne Maus sieht man nicht, wo man ist",
            "Without a mouse you cannot see where you are",
        ),
        BarrierKind::Touch => (
            "Knöpfe sind zu klein für Finger",
            "Buttons are too small for fingers",
        ),
        BarrierKind::Zoom => ("Vergrößern ist gesperrt", "Zooming is blocked"),
        BarrierKind::Language => (
            "Sprache oder Titel der Seite fehlt",
            "The page has no language or title",
        ),
        BarrierKind::Structure => (
            "Vorleseprogramme verstehen Teile falsch",
            "Screen readers misunderstand parts",
        ),
    };
    if language == "en" { en } else { de }
}

/// Der Browser hat einen Zugangsschlüssel bekommen (ADR-0129).
fn leaked_key(language: &str) -> Problem {
    problem(
        if language == "en" {
            "Visitors could read an access key"
        } else {
            "Besucher könnten einen Zugangsschlüssel lesen"
        }
        .into(),
        "Devwerft opened the finished product in a real browser, and an access key of the user \
         reached it: in a file, an answer of the server or an address the page called. Keep the \
         key on the server. The page asks the own server, that calls the service and passes on \
         only the result."
            .into(),
        true,
    )
}

fn fault_problem(fault: &Fault, language: &str) -> Problem {
    let (de, en) = match fault.kind {
        FaultKind::Start => ("Das Produkt startet nicht", "The product does not start"),
        FaultKind::Load => ("Die Seite lädt nicht", "The page does not load"),
        FaultKind::Blank => ("Die Seite bleibt leer", "The page stays empty"),
        FaultKind::Errors => ("Fehler im Browser", "Errors in the browser"),
        FaultKind::Missing => ("Dateien der Seite fehlen", "Files of the page are missing"),
        FaultKind::Phone => (
            "Die Seite passt nicht aufs Handy",
            "The page does not fit on a phone",
        ),
    };
    problem(
        if language == "en" { en } else { de }.into(),
        format!(
            "Devwerft opened the finished product in a real browser.\n{}",
            fault.detail
        ),
        fault.kind.blocking(),
    )
}

/// Eine Funktion, die im Browser nicht klappt. Hält das Produkt nicht auf,
/// denn auch der Klickweg kann irren; sie wird aber offen genannt.
fn shown_problem(shown: &Shown, language: &str) -> Option<Problem> {
    let failure = shown.failure.as_ref()?;
    let name = if language == "en" {
        format!("“{}” does not work in the browser", shown.feature)
    } else {
        format!("„{}“ klappt im Browser nicht", shown.feature)
    };
    let steps = shown
        .route
        .as_ref()
        .and_then(|r| serde_json::to_string(&r.steps).ok())
        .unwrap_or_default();
    let pictures: Vec<String> = [&shown.before, &shown.after]
        .into_iter()
        .flatten()
        .map(|p| format!("{DIR}/{p}"))
        .collect();
    let excerpt = format!(
        "Devwerft used this feature in a real browser like a visitor would, and it did not \
         work.\nSteps: {steps}\n{}\nScreenshots before and after, if you can read pictures: {}",
        failure.detail,
        pictures.join(", ")
    );
    Some(problem(name, excerpt, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benennt_probleme_in_der_sprache_des_menschen() {
        let fault = Fault {
            kind: FaultKind::Blank,
            detail: "leer".into(),
        };
        let blank = fault_problem(&fault, "de");
        assert!(blank.blocking && blank.check.name == "Die Seite bleibt leer");
        assert_eq!(
            fault_problem(&fault, "en").check.name,
            "The page stays empty"
        );
        let shown = Shown {
            feature: "Suchen".into(),
            failure: Some(Failure {
                step: 1,
                kind: FailureKind::NotFound,
                what: "Los".into(),
                detail: "no element".into(),
            }),
            after: Some("a.png".into()),
            ..Shown::default()
        };
        let found = shown_problem(&shown, "de").unwrap();
        assert!(!found.blocking);
        assert!(
            found
                .check
                .excerpt
                .unwrap()
                .contains(".devwerft/probelauf/a.png")
        );
        assert!(shown_problem(&Shown::default(), "de").is_none());
    }
}
