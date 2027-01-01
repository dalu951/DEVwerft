//! Eine Fassung gegen die nächste tauschen (ADR-0136): übertragen, an der echten
//! Adresse nachsehen und notfalls die vorige zurückholen. Zurück kommt nur eine
//! Fassung, die der Mensch früher selbst veröffentlicht hat und die unmittelbar
//! vorher noch lief.

use serde::Serialize;

use super::host::{Before, Host, PublishError};
use super::live::{Doubt, Eyes, Sight, Wanted, settle};
use super::model::{Kept, Publication, Setback};
use super::prepare::{Site, routes_at};
use crate::trial::{Route, Step};

/// So oft wird die vorige und die neue Fassung höchstens angesehen.
const ROUNDS_BEFORE: u32 = 2;
const ROUNDS_AFTER: u32 = 4;
const RESTORE_TRIES: usize = 3;

/// Was gerade geschieht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Läuft die jetzige Fassung?
    CheckingOld,
    Uploading {
        done: usize,
        total: usize,
    },
    CheckingNew,
    Returning,
}

/// Wozu der Mensch Ja gesagt hat und wann.
#[derive(Debug, Clone, Copy, Default)]
pub struct Consent {
    /// Fremde Dateien ersetzen.
    pub replace: bool,
    /// Die Fassung bleibt online, auch wenn die Prüfung scheitert.
    pub stay: bool,
    /// Suchmaschinen sind gebeten, die Seite nicht aufzunehmen (ADR-0158).
    pub hidden: bool,
    pub at: i64,
}

/// Wie es ausging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum Outcome {
    Fine {
        /// Diese Funktion klappte auch online.
        feature: Option<String>,
    },
    /// Läuft, aber ein Verweis der Startseite führt ins Leere.
    Incomplete,
    /// Bleibt online, ein Urteil war nicht möglich.
    Unclear { doubt: Doubt },
    /// Scheiterte. Einzelheiten und welche Fassung nun online ist, stehen in
    /// [`Publication::setback`].
    Setback,
}

/// Der wichtigste Klickweg: der erste, den der Probelauf aufgehoben hat. Speichert
/// das Produkt außerhalb des Browsers, kommt nur einer infrage, der bloß nachsieht.
pub(super) fn main_route(routes: Vec<Route>, only_look: bool) -> Option<Route> {
    let acts = |route: &Route| route.steps.iter().any(Step::acts);
    let at = routes.iter().position(|r| acts(r) != only_look);
    let at = at.or((!only_look && !routes.is_empty()).then_some(0))?;
    routes.into_iter().nth(at)
}

/// Spricht die Seite mit einem Server, könnte ein Klickweg dort echte Einträge anlegen.
pub(super) fn stores_elsewhere(site: &Site) -> bool {
    let report = &site.survey.report;
    site.server || site.needs_server || report.shared || !report.doubts.is_empty()
}

/// Überträgt `site` und sorgt dafür, dass danach etwas online ist, das läuft.
pub fn go_live(
    host: &dyn Host,
    eyes: &dyn Eyes,
    site: &Site,
    entry: &mut Publication,
    consent: Consent,
    stage: &mut dyn FnMut(Stage),
    saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
) -> Result<Outcome, PublishError> {
    // Das Bild zum Teilen nennt die Adresse, deshalb steht sie vor dem Übertragen fest.
    let address = host.address(entry, saved)?;
    let site = &site.finished(address.as_deref(), consent.hidden)?;
    let previous = entry.clone();
    let only_look = stores_elsewhere(site);
    let mut old = None;
    let way_back = if consent.stay {
        Err(Kept::Chosen)
    } else {
        stage(Stage::CheckingOld);
        way_back(host, eyes, site, &previous, only_look, &mut old)
    };

    host.upload(
        site,
        entry,
        consent.replace,
        &mut |done, total| stage(Stage::Uploading { done, total }),
        saved,
    )?;
    entry.released(consent.at, &site.commit);
    entry.title = site.title();
    entry.app = site.app;
    entry.offline = site.offline;
    entry.hidden = consent.hidden;
    entry.setback = None;
    saved(entry)?;

    stage(Stage::CheckingNew);
    let route = main_route(routes_at(&entry.project, &site.commit), only_look);
    let wanted = Wanted {
        site: Some(site),
        route: route.as_ref(),
        old: old.as_deref(),
    };
    let url = entry.url.clone().unwrap_or_default();
    let flaw = match settle(eyes, &url, &wanted, ROUNDS_AFTER) {
        Sight::Works { gaps: true, .. } => return Ok(Outcome::Incomplete),
        Sight::Works { feature, .. } => return Ok(Outcome::Fine { feature }),
        Sight::Unclear(doubt) => return Ok(Outcome::Unclear { doubt }),
        Sight::Broken(flaw) => flaw,
    };

    let kept = match way_back {
        Err(kept) => Some(kept),
        Ok(before) => {
            stage(Stage::Returning);
            match put_back(host, &before, entry, saved) {
                Ok(()) => {
                    *entry = Publication {
                        uploaded: std::mem::take(&mut entry.uploaded),
                        ..previous
                    };
                    None
                }
                Err(err) => Some(Kept::Failed {
                    message: err.to_string(),
                }),
            }
        }
    };
    entry.setback = Some(Setback {
        at: consent.at,
        commit: site.commit.clone(),
        flaw,
        kept,
    });
    saved(entry)?;
    Ok(Outcome::Setback)
}

/// Hebt die jetzige Fassung auf, wenn sie nachweislich läuft. Sonst steht da, warum
/// es kein Zurück gibt.
fn way_back(
    host: &dyn Host,
    eyes: &dyn Eyes,
    site: &Site,
    previous: &Publication,
    only_look: bool,
    old: &mut Option<String>,
) -> Result<Before, Kept> {
    let (true, Some(url), Some(release)) =
        (previous.online, &previous.url, previous.releases.first())
    else {
        return Err(Kept::First);
    };
    *old = eyes.page(url);
    let route = main_route(routes_at(&previous.project, &release.commit), only_look);
    let wanted = Wanted {
        site: None,
        route: route.as_ref(),
        old: None,
    };
    if !matches!(
        settle(eyes, url, &wanted, ROUNDS_BEFORE),
        Sight::Works { .. }
    ) {
        return Err(Kept::Shaky);
    }
    // Lässt sich nichts aufheben, ist das kein Grund, nicht zu veröffentlichen.
    host.before(site, previous)
        .ok()
        .flatten()
        .ok_or(Kept::NoWayBack)
}

fn put_back(
    host: &dyn Host,
    before: &Before,
    entry: &mut Publication,
    saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
) -> Result<(), PublishError> {
    let mut result = Ok(());
    for _ in 0..RESTORE_TRIES {
        result = host.restore(before, entry, saved);
        if result.is_ok() {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mit_server_wird_nur_nachgesehen() {
        let route = |feature: &str, acts: bool| {
            let mut steps = vec![Step::Expect { text: "x".into() }];
            if acts {
                steps.insert(0, Step::Click { on: "x".into() });
            }
            Route {
                feature: feature.into(),
                steps,
            }
        };
        let all = vec![route("zeigen", false), route("eintragen", true)];
        let name = |routes, only_look| main_route(routes, only_look).map(|r| r.feature);
        assert_eq!(name(all.clone(), false).unwrap(), "eintragen");
        assert_eq!(name(all.clone(), true).unwrap(), "zeigen");
        assert_eq!(name(all[..1].to_vec(), false).unwrap(), "zeigen");
        assert_eq!(name(all[1..].to_vec(), true), None);
        assert_eq!(name(vec![], false), None);
    }
}
