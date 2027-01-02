//! Der Probelauf im echten Browser als Teil der Endkontrolle (ADR-0063).
//! Klickwege vom letzten Mal laufen ohne Modell. Der Agent wird nur gefragt,
//! wenn sich am Produkt etwas geändert hat und ein Weg fehlt oder scheitert.
//!
//! Ein bestandener Weg wird zum dauerhaften Test im Projekt (ADR-0125). Danach
//! ändert ihn nur noch ein Wunsch, der genau diese Funktion betrifft.

use std::path::Path;

use super::drive::Problem;
use super::keys::standing;
use super::model::{Journey, LogKind};
use super::picture::language_name;
use super::trouble::Trouble;
use super::workshop::{CrewEvent, Workshop, failed as trouble, git};
use crate::care::DirRunner;
use crate::ciwatch::FailedCheck;
use crate::diagnostics;
use crate::foreign::{Source, clean};
use crate::publish::changed_since;
use crate::takeover::survey;
use crate::trial::sight::{of, put_aside};
use crate::trial::{
    Answer, BarrierKind, DIR, FailureKind, Fault, FaultKind, Guarded, KEPT, Look, Proposal, Report,
    Route, Shot, Shown, Tried, Unseen, Usability, Visit, ask_again, ask_routes, keep, kept,
    parse_routes, save,
};

/// So viele Wünsche werden zusätzlich zu den Funktionen vorgeführt.
const MAX_WISHES: usize = 8;
/// So viele Wünsche kommen höchstens als Grund für einen neuen Weg infrage.
const MAX_REASONS: usize = 20;
/// So viel von einem Wunsch steht im Verlauf.
const MAX_WISH: usize = 160;

/// Name des Arbeitsschritts für die laufende Anzeige.
const TOOL: &str = "browser";

/// Was die Vorführung ergab.
pub(super) struct Shows {
    pub report: Report,
    pub problems: Vec<Problem>,
    pub barriers: Vec<FailedCheck>,
    pub rerouted: Vec<String>,
    pub recorded: Option<String>,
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
        // Klickwege in einem Produkt mit echten Einträgen legten dort welche an.
        let found = if journey.taken.is_some() {
            survey(&journey.project)
        } else {
            Default::default()
        };
        let hands_off = hands_off(&journey.language);
        let before = journey.trial.as_ref();
        let known = |feature: &str| {
            before
                .and_then(|b| b.features.iter().find(|s| s.feature == feature))
                .cloned()
        };
        let mut book = Book::open(journey);
        let mut list = features(journey);
        // Was einmal ging, bleibt dabei, auch wenn der Wunsch dazu lange her ist.
        for route in &book.routes {
            if !list.contains(&route.feature) {
                list.push(route.feature.clone());
            }
        }
        let mut shown: Vec<Shown> = list
            .into_iter()
            .map(|feature| {
                let old = known(&feature).unwrap_or_default();
                if found.is_live() {
                    // Auch ein aufgehobener Weg legte dort Einträge an.
                    return Shown {
                        feature,
                        skip: Some(hands_off.into()),
                        ..Shown::default()
                    };
                }
                let test = book.of(&feature).cloned();
                let kept = test.is_some();
                // Ein auf Wunsch geänderter Weg gilt hier schon, im Projekt noch nicht.
                let wish = old.wish.filter(|_| kept && old.route.is_some());
                Shown {
                    feature,
                    route: test.filter(|_| wish.is_none()).or(old.route),
                    skip: old.skip.filter(|reason| !kept && reason != hands_off),
                    kept,
                    wish,
                    seen: old.seen,
                    ..Shown::default()
                }
            })
            .collect();

        let routes: Vec<Route> = shown.iter().filter_map(|s| s.route.clone()).collect();
        // Verglichen wird mit dem Stand, der zuletzt fertig war, nicht mit dem
        // vor der letzten Reparatur (ADR-0138).
        let earlier = match before {
            Some(b) if b.settled => put_aside(&journey.project, &b.shots, &b.earlier, b.at),
            Some(b) => b.earlier.clone(),
            None => Vec::new(),
        };
        // Ohne neuen Code sieht höchstens etwas anders aus, das sich von selbst
        // ändert. Dann gilt das letzte Ergebnis weiter.
        let same = before.filter(|b| {
            let shot = b.shots.first();
            shot.is_some_and(|s| !changed_since(&journey.project, &s.commit, commit))
        });
        let compare: &[Shot] = if same.is_some() { &[] } else { &earlier };
        let mut first = self.watch(journey, &journey.project, &routes, compare)?;
        if !found.missing.is_empty() {
            excuse(&mut first);
        }
        let mut leaked = first.leaked;
        let mut faults = first.faults;
        let mut usability = first.usability;
        let mut walked = enter(&mut shown, first.tried);
        // Ohne neuen Code gibt es keine neuen Klickwege. Sonst kostete jede
        // tägliche Pflege Tokens für dieselbe Antwort. Ohne Stand hat der Mensch
        // selbst um einen neuen Probelauf gebeten.
        let changed = before.is_none_or(|b| {
            b.unseen.is_some()
                || b.commit.is_empty()
                || changed_since(&journey.project, &b.commit, commit)
        });
        let usable = first.unseen.is_none() && !faults.iter().any(|f| f.kind.blocking());
        if leaked {
            // Bei einem verratenen Schlüssel dürfen weder Seiteninhalt noch
            // Fehlermeldungen in die nächste Nachricht an den Agenten gelangen.
            first.outline.clear();
            faults.clear();
            clear_failure_details(&mut shown);
        }
        if usable && changed {
            let asked = self.learn(journey, &mut shown, &mut book, &first.outline)?;
            if !asked.is_empty() && !leaked {
                let second = self.watch(journey, &journey.project, &asked, &[])?;
                leaked |= second.leaked;
                walked.extend(enter(&mut shown, second.tried));
                merge(&mut faults, second.faults);
                if let Some(more) = second.usability {
                    usability.get_or_insert_default().merge(more);
                }
                if second.leaked {
                    faults.clear();
                    clear_failure_details(&mut shown);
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
                    kept: entry.kept,
                    seen: entry.seen,
                    ..Shown::default()
                };
            }
        }
        let now = chrono::Utc::now().timestamp();
        if first.unseen.is_none() {
            for entry in &mut shown {
                // Ohne Bild und ohne Fehler war niemand dort.
                if !walked.contains(&entry.feature) || entry.failure.is_some() {
                    continue;
                }
                if let Some(route) = &entry.route {
                    book.passed(route, entry.wish.take());
                    entry.kept = true;
                    entry.seen = now;
                }
            }
        }
        let recorded = self.record(journey, &book, commit);
        let since = reasons(journey, 0);

        let mut shots = first.shots;
        for shot in &mut shots {
            shot.commit = commit.to_string();
        }
        let same = same.filter(|_| !shots.is_empty());
        let earlier = same.map_or(earlier, |b| b.earlier.clone());
        faults.extend(overlap_fault(&shots, &earlier));

        // Wie beim Aussehen: Was schwer war und blieb, wird nie zum Maßstab.
        let weighed = before.and_then(|b| {
            let now = b.weight.clone();
            now.filter(|_| b.settled && same.is_none() && !b.heavy())
                .or(b.weighed.clone())
        });
        // Ohne Maßstab wird nur geurteilt, was hier gerade zum ersten Mal entsteht.
        // Ein Produkt aus der Zeit vor dieser Messung und ein übernommenes
        // bekommen erst einmal nur einen.
        let fresh =
            journey.taken.is_none() && (earlier.is_empty() || before.is_some_and(Report::heavy));
        let judged = same.is_none_or(Report::heavy) && (weighed.is_some() || fresh);
        if let Some(weight) = first.weight.as_ref().filter(|_| judged)
            && weight.burdens(weighed.as_ref())
        {
            faults.push(Fault {
                kind: FaultKind::Heavy,
                detail: weight.order(weighed.as_ref()),
            });
        }

        let state = standing(&self.keys());
        let mut problems: Vec<Problem> = faults
            .iter()
            .map(|f| fault_problem(f, &journey.language))
            .chain(
                shown
                    .iter()
                    .filter_map(|s| shown_problem(s, &since, &journey.language)),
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
            at: now,
            commit: commit.to_string(),
            unseen: first.unseen,
            faults,
            pictures: first.pictures,
            features: shown,
            usability,
            changed: same.map_or(first.changed, |b| b.changed.clone()),
            settled: same.is_some_and(|b| b.settled),
            shots,
            earlier,
            weight: first.weight,
            weighed,
        };
        if let Err(err) = save(&journey.project, &report) {
            diagnostics::fault("Probelauf nicht abgelegt", err);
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
            rerouted: book.changed,
            recorded,
        }))
    }

    /// Hebt die Klickwege im Projekt auf. Gibt den neuen Stand zurück, wenn er
    /// sich vom letzten geprüften nur darin unterscheidet.
    fn record(&self, journey: &Journey, book: &Book, commit: &str) -> Option<String> {
        let root = &journey.project;
        match keep(root, &book.routes, &journey.language) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(err) => {
                diagnostics::fault("Klickwege nicht aufgehoben", err);
                return None;
            }
        }
        let message = if book.changed.is_empty() {
            "test: Klickwege aufgehoben".into()
        } else {
            format!(
                "test: Klickwege auf Wunsch geändert\n\n{}",
                book.changed.join("\n")
            )
        };
        // Nur diese Datei: Der Mensch kann nebenher etwas geändert haben.
        let saved = self.repo().and_then(|repo| {
            repo.stage(&[KEPT]).map_err(trouble)?;
            repo.commit(&message).map_err(trouble)?;
            git(root, &["rev-parse", "HEAD"])
        });
        match saved {
            Ok(made) => {
                let last = journey.savepoints.first()?;
                (!changed_since(root, &last.commit, commit)).then_some(made)
            }
            // Die Datei liegt schon da, der nächste Schritt sichert sie mit.
            Err(err) => {
                diagnostics::fault("Klickwege nicht gesichert", err);
                None
            }
        }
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
        let after = self.watch(journey, &journey.project, &routes, &[])?;
        let harm = harm(&before.faults, &after);
        let broken: Vec<String> = harm
            .details
            .into_iter()
            .chain(harm.faults)
            .chain(
                overlap_fault(&after.shots, &before.shots)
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

    /// Führt vor, was in `project` liegt: das Produkt selbst oder eine Kopie.
    pub(super) fn watch(
        &mut self,
        journey: &Journey,
        project: &Path,
        routes: &[Route],
        earlier: &[Shot],
    ) -> Result<Visit, Trouble> {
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
                    project,
                    language: &journey.language,
                    routes,
                    earlier,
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
        book: &mut Book,
        outline: &str,
    ) -> Result<Vec<Route>, Trouble> {
        let open: Vec<String> = shown
            .iter()
            .filter(|s| {
                if guarded(s) {
                    // Ohne neuen Wunsch ist nicht der Test schuld.
                    s.failure.is_some() && !reasons(journey, s.seen).is_empty()
                } else {
                    s.failure.is_some() || (s.route.is_none() && s.skip.is_none())
                }
            })
            .map(|s| s.feature.clone())
            .collect();
        if open.is_empty() {
            return Ok(Vec::new());
        }
        // Die Seite kann Texte von Fremden zeigen, die zu ihr gehören.
        let page = |text: &str| clean(Source::Page, text).text;
        let (mut failed, mut tests) = (Vec::new(), Vec::new());
        for s in shown.iter().filter(|s| open.contains(&s.feature)) {
            let (Some(route), Some(mut failure)) = (s.route.clone(), s.failure.clone()) else {
                continue;
            };
            failure.detail = page(&failure.detail);
            if guarded(s) {
                tests.push(Guarded {
                    route,
                    failure,
                    wishes: reasons(journey, s.seen),
                });
            } else {
                failed.push((route, failure));
            }
        }
        let language = language_name(&journey.language);
        let prompt = ask_routes(
            &(journey.goal() + &standing(&self.keys())),
            language,
            &open,
            &wishes(journey),
            &page(outline),
            &failed,
            &tests,
        );
        let answer = self.ask(
            journey,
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
        let now = chrono::Utc::now().timestamp();
        let mut routes = Vec::new();
        for Proposal {
            feature,
            answer,
            wish,
        } in found
        {
            let Some(entry) = shown.iter_mut().find(|s| s.feature == feature) else {
                continue;
            };
            let same = matches!(&answer, Answer::Route(r) if entry.route.as_ref() == Some(r));
            if guarded(entry) {
                let wish = wish
                    .and_then(|nr| nr.checked_sub(1))
                    .and_then(|i| reasons(journey, entry.seen).into_iter().nth(i))
                    .filter(|_| !same && answer != Answer::Keep);
                if wish.is_none() {
                    // Der Test bleibt, das Produkt muss wieder zu ihm passen.
                    entry.seen = now;
                    continue;
                }
                entry.wish = wish;
            }
            match answer {
                Answer::Route(_) if same => {}
                Answer::Route(route) => routes.push(route),
                Answer::Skip(reason) => {
                    if let Some(wish) = entry.wish.take() {
                        book.dropped(&feature, &wish);
                    }
                    *entry = Shown {
                        feature,
                        skip: Some(reason),
                        ..Shown::default()
                    };
                }
                Answer::Keep => {}
            }
        }
        Ok(routes)
    }
}

/// Was nach einer Änderung schlechter ist als davor.
pub(super) struct Harm {
    /// Funktionen, die nicht mehr klappen.
    pub features: Vec<String>,
    /// Dazu je ein Satz für den Agenten.
    details: Vec<String>,
    /// Fehler einer Art, die es vorher nicht gab.
    pub faults: Vec<String>,
}

pub(super) fn harm(before: &[Fault], after: &Visit) -> Harm {
    let failures = || {
        let tried = after.tried.iter();
        tried.filter_map(|t| Some((&t.route.feature, t.failure.as_ref()?)))
    };
    Harm {
        features: failures().map(|(feature, _)| feature.clone()).collect(),
        details: failures()
            .map(|(feature, failure)| {
                let detail = clean(Source::Page, &failure.detail).text;
                format!("„{feature}“ stopped working. {detail}")
            })
            .collect(),
        faults: after
            .faults
            .iter()
            .filter(|f| before.iter().all(|b| b.kind != f.kind))
            .map(|f| clean(Source::Page, &f.detail).text)
            .collect(),
    }
}

fn hands_off(language: &str) -> &'static str {
    if language == "en" {
        "Not tried out, because this works with your real entries."
    } else {
        "Nicht ausprobiert, weil es mit deinen echten Einträgen arbeitet."
    }
}

/// Ohne die nötigen Angaben kann das Produkt nicht laufen. Das ist kein Fehler
/// darin, und kein Agent könnte ihn beheben.
fn excuse(visit: &mut Visit) {
    if visit.faults.iter().any(|f| f.kind.blocking()) {
        visit.unseen = Some(Unseen::NeedsSetup);
        visit.pictures.clear();
        // Eine Fehlerseite taugt nicht zum Vergleich (ADR-0138).
        visit.shots.clear();
        visit.changed.clear();
        visit.weight = None;
        visit.usability = None;
        visit.faults.clear();
    }
    visit.faults.retain(|f| f.kind != FaultKind::Errors);
}

/// Die aufgehobenen Klickwege während eines Probelaufs.
#[derive(Default)]
struct Book {
    routes: Vec<Route>,
    /// Was sich auf Wunsch geändert hat, für den Verlauf.
    changed: Vec<String>,
}

impl Book {
    fn open(journey: &Journey) -> Self {
        let routes = kept(&journey.project).unwrap_or_else(|err| {
            // Beschädigt, etwa nach einem Konflikt: Der letzte Probelauf kennt
            // sie noch. Die alte Datei steht in Git.
            diagnostics::fault("Klickwege nicht lesbar", err);
            let last = journey.trial.iter().flat_map(|t| &t.features);
            last.filter(|s| s.kept && s.wish.is_none())
                .filter_map(|s| s.route.clone())
                .collect()
        });
        Self {
            routes,
            ..Self::default()
        }
    }

    fn of(&self, feature: &str) -> Option<&Route> {
        self.routes.iter().find(|r| r.feature == feature)
    }

    fn passed(&mut self, route: &Route, wish: Option<String>) {
        match self.routes.iter_mut().find(|r| r.feature == route.feature) {
            Some(old) if old == route => return,
            Some(old) => *old = route.clone(),
            None => self.routes.push(route.clone()),
        }
        if let Some(wish) = wish {
            self.note(&route.feature, &wish);
        }
    }

    fn dropped(&mut self, feature: &str, wish: &str) {
        self.routes.retain(|r| r.feature != feature);
        self.note(feature, wish);
    }

    fn note(&mut self, feature: &str, wish: &str) {
        let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let wish = line(wish);
        let mut short: String = wish.chars().take(MAX_WISH).collect();
        if short.len() < wish.len() {
            short.push('…');
        }
        self.changed.push(format!("{} ({short})", line(feature)));
    }
}

/// Gilt für diese Funktion ein aufgehobener Weg, den kein Wunsch geändert hat?
fn guarded(shown: &Shown) -> bool {
    shown.kept && shown.wish.is_none()
}

/// Wünsche seit `since`, die eine Funktion geändert haben könnten, neuester zuerst.
fn reasons(journey: &Journey, since: i64) -> Vec<String> {
    journey
        .log
        .iter()
        .filter(|e| matches!(e.kind, LogKind::WishPlanned | LogKind::MarksPlanned))
        .filter(|e| e.at >= since)
        .take(MAX_REASONS)
        .map(|e| e.detail.trim().to_string())
        .collect()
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

/// Trägt Begangenes ein und nennt die Funktionen.
fn enter(shown: &mut [Shown], tried: Vec<Tried>) -> Vec<String> {
    let mut walked = Vec::new();
    for t in tried {
        walked.push(t.route.feature.clone());
        if let Some(entry) = shown.iter_mut().find(|s| s.feature == t.route.feature) {
            entry.route = Some(t.route);
            entry.failure = t.failure;
            entry.skip = None;
            entry.before = t.before;
            entry.after = t.after;
        }
    }
    walked
}

fn clear_failure_details(shown: &mut [Shown]) {
    for entry in shown {
        if let Some(failure) = &mut entry.failure {
            failure.detail.clear();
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

/// Texte, die seit `earlier` übereinanderliegen. Was schon immer so war, kann
/// Absicht sein.
fn overlap_fault(shots: &[Shot], earlier: &[Shot]) -> Option<Fault> {
    let places: Vec<String> = shots
        .iter()
        .filter_map(|shot| {
            let old = of(earlier, shot.view)?;
            let texts: Vec<&str> = shot.broken_since(old).map(String::as_str).collect();
            let width = shot.view.width();
            (!texts.is_empty()).then(|| {
                format!(
                    "- {width} pixels wide: {}. Screenshots before and now: {DIR}/{}, {DIR}/{}",
                    texts.join(", "),
                    old.picture,
                    shot.picture
                )
            })
        })
        .collect();
    (!places.is_empty()).then(|| Fault {
        kind: FaultKind::Overlap,
        detail: format!(
            "Since the last change, texts on the start page lie on top of each other and cannot be \
             read. Repair the layout there and leave everything else as it is, including what the \
             user wished for.\n{}",
            places.join("\n")
        ),
    })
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
        FaultKind::Overlap => (
            "Texte liegen übereinander",
            "Texts lie on top of each other",
        ),
        FaultKind::Heavy => (
            "Die Startseite lädt zu viel",
            "The start page loads too much",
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
fn shown_problem(shown: &Shown, wishes: &[String], language: &str) -> Option<Problem> {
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
    let test = if guarded(shown) {
        let wishes: String = wishes.iter().map(|w| format!("- {w}\n")).collect();
        let fulfilled = if wishes.is_empty() {
            String::new()
        } else {
            format!("These wishes of the user stay fulfilled:\n{wishes}")
        };
        format!(
            "This worked before a later change. Bring exactly this way of using it back, with the \
             same visible names. `{KEPT}` records it as a test, never edit that file.\n{fulfilled}"
        )
    } else {
        String::new()
    };
    let excerpt = format!(
        "Devwerft used this feature in a real browser like a visitor would, and it did not \
         work.\nSteps: {steps}\n{test}{}\nScreenshots before and after, if you can read pictures: {}",
        failure.detail,
        pictures.join(", ")
    );
    Some(problem(name, excerpt, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::{Failure, Step};

    #[test]
    fn nur_echte_aenderungen_stehen_im_verlauf() {
        let route = |text: &str| Route {
            feature: "Zählen".into(),
            steps: vec![Step::Expect { text: text.into() }],
        };
        let mut book = Book::default();
        book.passed(&route("1"), None);
        book.passed(&route("1"), Some("anders".into()));
        assert!(book.changed.is_empty());
        let long = "in  Zweierschritten\n".repeat(20);
        book.passed(&route("2"), Some(long));
        assert_eq!(book.of("Zählen"), Some(&route("2")));
        assert!(book.changed[0].starts_with("Zählen (in Zweierschritten in"));
        assert!(book.changed[0].ends_with("…)"), "{:?}", book.changed);
        book.dropped("Zählen", "weg damit");
        assert!(book.routes.is_empty());
        assert_eq!(book.changed[1], "Zählen (weg damit)");
    }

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
        let found = shown_problem(&shown, &[], "de").unwrap();
        assert!(!found.blocking);
        assert!(
            found
                .check
                .excerpt
                .unwrap()
                .contains(".devwerft/probelauf/a.png")
        );
        assert!(shown_problem(&Shown::default(), &[], "de").is_none());
    }
}
