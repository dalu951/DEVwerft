//! Ein Blick auf eine veröffentlichte Seite (ADR-0136): Zeigt sie etwas, und
//! klappt ein Klickweg dort? Anders als im Probelauf ist das Produkt schon in
//! Benutzung, deshalb schickt der Besuch nie etwas ab.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use super::browser::{Broken, Manners};
use super::find::find_browser;
use super::model::{Failure, FailureKind};
use super::page;
use super::route::{Route, Step};
use super::visit::{COMPUTER, first_working, locale};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// Mindestens die Startseite zeigt etwas. `walked`: Auch der Klickweg klappt.
    Works {
        walked: bool,
    },
    Status(u16),
    Blank,
    Failed(Failure),
    /// Ein Server war nicht zu erreichen, das Urteil wäre geraten.
    Disturbed,
    /// Die Seite bleibt leer, wollte aber etwas abschicken und durfte nicht.
    Unsure,
    /// Es gibt keinen Browser, oder er selbst versagt.
    NoBrowser,
    Cancelled,
}

/// Öffnet `url` als neuer Besucher und geht `route`.
pub(crate) fn look_at(
    url: &str,
    route: Option<&Route>,
    language: &str,
    own: Option<&Path>,
    cancel: &AtomicBool,
) -> Seen {
    let Ok(mut browser) = first_working(find_browser(own), cancel) else {
        return if cancel.load(Ordering::Relaxed) {
            Seen::Cancelled
        } else {
            Seen::NoBrowser
        };
    };
    let acts = route.is_some_and(|r| r.steps.iter().any(Step::acts));
    browser.manners = Some(if acts { Manners::Act } else { Manners::Read });
    let mut look = || {
        browser.open(url, COMPUTER, locale(language))?;
        let empty = page::stays_empty(&mut browser)?;
        let status = browser.noise.status.unwrap_or(200);
        if status >= 400 {
            return Ok(Seen::Status(u16::try_from(status).unwrap_or(500)));
        }
        if empty {
            return Ok(match &browser.noise {
                noise if noise.cut => Seen::Disturbed,
                noise if noise.held => Seen::Unsure,
                _ => Seen::Blank,
            });
        }
        let Some(route) = route else {
            return Ok(Seen::Works { walked: false });
        };
        let failure = page::walk(&mut browser, route, &mut |_| Ok(()))?;
        Ok(match failure {
            None => Seen::Works { walked: true },
            // Das sagt etwas über den Klickweg oder den Browser, nicht über die Seite.
            Some(Failure {
                kind: FailureKind::ProvesNothing | FailureKind::Page,
                ..
            }) => Seen::Works { walked: false },
            Some(_) if browser.noise.held => Seen::Works { walked: false },
            Some(_) if browser.noise.cut => Seen::Disturbed,
            Some(failure) => Seen::Failed(failure),
        })
    };
    match look() {
        Ok(seen) => seen,
        Err(Broken::Cancelled) => Seen::Cancelled,
        Err(Broken::Refused(_)) => Seen::Disturbed,
        Err(Broken::Lost(_)) => Seen::NoBrowser,
    }
}
