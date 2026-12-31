//! Große Umstellungen eines fertigen Produkts (ADR-0141): welche DEVwerft wann
//! vorschlägt, was „Später“ heißt und was nach einem Fehlschlag gilt. Wie
//! umgestellt wird, steht in [`super::annex`].

use serde::{Deserialize, Serialize};

use super::effort::{Billing, Effort, Span};
use super::report::Gap;
use super::{Journey, Stage, Status};
use crate::upgrade::Jump;

const DAY: i64 = 24 * 60 * 60;
/// Höchstens ein Vorschlag im Monat, auch im längsten.
pub const OFFER_EVERY: i64 = 31 * DAY;
/// So lange gilt „Später“: drei Monate, auch die längsten.
pub const LATER: i64 = 92 * DAY;

/// Was eine Umstellung voraussichtlich braucht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guess {
    pub billing: Billing,
    pub minutes: Span,
    /// `None`, wenn Geld keine Rolle spielt oder es keinen Anhalt gibt.
    pub cents: Option<Span>,
}

/// Ein Vorschlag, über den der Mensch entscheidet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub jump: Jump,
    /// Bekannte Lücken der jetzigen Version, für die es eine Korrektur gibt.
    pub holes: Vec<String>,
    #[serde(default)]
    pub guess: Option<Guess>,
    pub at: i64,
}

/// Der Mensch hat zugestimmt, die Umstellung steht an oder läuft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub jump: Jump,
    /// So oft brach sie an einer Nutzungsgrenze oder ohne Netz ab.
    #[serde(default)]
    pub breaks: u32,
}

/// Bis dahin ruht ein Vorschlag, außer es kommt eine neue Lücke hinzu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rest {
    /// Ordner und Name des Bausteins.
    pub block: String,
    pub until: i64,
    /// Lücken, die beim Aufschieben schon bekannt waren.
    pub holes: Vec<String>,
}

impl Rest {
    fn news(&self, holes: &[String]) -> bool {
        holes.iter().any(|id| !self.holes.contains(id))
    }
}

/// Die letzte Umstellung hat nicht geklappt, das Produkt ist wie zuvor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub jump: Jump,
    pub reason: String,
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overhaul {
    pub offer: Option<Suggestion>,
    /// Wann zuletzt etwas vorgeschlagen wurde.
    pub asked: Option<i64>,
    /// „Später“ gilt für alle Umstellungen.
    pub later: Option<Rest>,
    /// Gescheiterte Umstellungen, je Baustein.
    pub rests: Vec<Rest>,
    pub wanted: Option<Wanted>,
    pub failed: Option<Failure>,
    /// Was die letzte geglückte gebraucht hat, für die nächste Schätzung.
    pub spent: Option<Effort>,
}

fn block(jump: &Jump) -> String {
    format!("{}:{}", jump.project.dir, jump.name)
}

/// Lücken in genau der Version, von der es weggehen soll.
fn holes(jump: &Jump, gaps: &[Gap]) -> Vec<String> {
    gaps.iter()
        .filter(|g| g.fixable && g.block == jump.name && g.versions.contains(&jump.current))
        .flat_map(|g| g.ids.clone())
        .collect()
}

fn known(gaps: &[Gap]) -> Vec<String> {
    let fixable = gaps.iter().filter(|g| g.fixable);
    fixable.flat_map(|g| g.ids.clone()).collect()
}

/// Um wie viele Hauptversionen es weitergeht. Unter 1.0 zählt jeder Sprung eins.
fn distance(jump: &Jump) -> u64 {
    let major = |v: &str| v.split('.').next().and_then(|n| n.parse::<u64>().ok());
    match (major(&jump.current), major(&jump.target)) {
        (Some(from), Some(to)) => to.saturating_sub(from).max(1),
        _ => 1,
    }
}

impl Overhaul {
    fn month_over(&self, now: i64) -> bool {
        self.asked.is_none_or(|at| now - at >= OFFER_EVERY)
    }

    /// Lohnt es sich, nach neuen Hauptversionen zu sehen? Sonst spart sich die
    /// tägliche Pflege die Anfragen.
    pub(super) fn looks(&self, now: i64, gaps: &[Gap]) -> bool {
        self.offer.is_some()
            || self.month_over(now)
            || self.later.as_ref().is_some_and(|l| l.news(&known(gaps)))
    }

    fn allows(&self, now: i64, jump: &Jump, holes: &[String]) -> bool {
        let block = block(jump);
        let failed = self.rests.iter().find(|r| r.block == block);
        if failed.is_some_and(|r| r.until > now && !r.news(holes)) {
            return false;
        }
        match self.later.as_ref().filter(|l| l.until > now) {
            // Eine neue Lücke holt den aufgeschobenen Vorschlag gleich zurück.
            // Ein anderer wartet trotzdem, bis der Monat um ist.
            Some(later) => later.news(holes) && (later.block == block || self.month_over(now)),
            None => self.month_over(now),
        }
    }

    /// Gleicht den offenen Vorschlag mit dem ab, was jetzt neu ist, oder macht
    /// einen neuen. `true`, wenn er neu ist.
    pub(super) fn consider(&mut self, now: i64, jumps: Vec<Jump>, gaps: &[Gap]) -> bool {
        if let Some(offer) = &mut self.offer {
            if let Some(jump) = jumps.iter().find(|j| block(j) == block(&offer.jump)) {
                offer.holes = holes(jump, gaps);
                offer.jump = jump.clone();
                return false;
            }
            self.offer = None;
        }
        let best = jumps
            .into_iter()
            .map(|jump| (holes(&jump, gaps), jump))
            .filter(|(holes, jump)| self.allows(now, jump, holes))
            .min_by_key(|(holes, jump)| {
                let far = std::cmp::Reverse(distance(jump));
                (holes.is_empty(), far, jump.name.clone())
            });
        let Some((holes, jump)) = best else {
            return false;
        };
        self.asked = Some(now);
        self.failed = None;
        self.offer = Some(Suggestion {
            jump,
            holes,
            guess: None,
            at: now,
        });
        true
    }

    /// Der Mensch will umstellen, oder es nach einem Fehlschlag noch einmal
    /// versuchen. `false`, wenn nichts mehr offen ist.
    fn accept(&mut self) -> bool {
        let offered = self.offer.take().map(|o| o.jump);
        let Some(jump) = offered.or_else(|| self.failed.take().map(|f| f.jump)) else {
            return false;
        };
        self.failed = None;
        self.wanted = Some(Wanted { jump, breaks: 0 });
        true
    }

    /// „Später“, auch noch nach dem Ja, oder die Nachricht über einen Fehlschlag
    /// ist gelesen.
    fn decline(&mut self, now: i64, gaps: &[Gap]) {
        self.failed = None;
        let offered = self.offer.take().map(|o| o.jump);
        if let Some(jump) = offered.or_else(|| self.wanted.take().map(|w| w.jump)) {
            self.later = Some(Rest {
                block: block(&jump),
                until: now + LATER,
                holes: known(gaps),
            });
        }
    }

    pub(super) fn done(&mut self, spent: Effort) {
        if let Some(wanted) = self.wanted.take() {
            let block = block(&wanted.jump);
            self.rests.retain(|r| r.block != block);
        }
        self.spent = Some(spent);
    }

    pub(super) fn failed(&mut self, now: i64, reason: String, gaps: &[Gap]) {
        let Some(Wanted { jump, .. }) = self.wanted.take() else {
            return;
        };
        let block = block(&jump);
        self.rests.retain(|r| r.block != block && r.until > now);
        self.rests.push(Rest {
            holes: holes(&jump, gaps),
            until: now + LATER,
            block,
        });
        self.failed = Some(Failure {
            jump,
            reason,
            at: now,
        });
    }

    /// Nach dem Zurückgehen gilt ein anderer Stand. Was der Mensch aufgeschoben
    /// hat, bleibt aufgeschoben.
    pub(super) fn reset(&mut self) {
        self.offer = None;
        self.wanted = None;
        self.failed = None;
    }
}

impl Journey {
    /// Ließe sich nach einer Umstellung zeigen, dass noch alles geht? Dafür muss
    /// es aufgehobene Klickwege geben, und alle müssen jetzt klappen. Hängt ein
    /// übernommenes Produkt an echten Einträgen, geht es nicht: Seine
    /// Zugangsdaten kommen in keine Kopie, an der ein Agent arbeitet.
    pub(super) fn provable(&self) -> bool {
        if self.taken.as_ref().is_some_and(|found| found.is_live()) {
            return false;
        }
        self.trial.as_ref().is_some_and(|trial| {
            let mut kept = trial.features.iter().filter(|s| s.kept).peekable();
            trial.unseen.is_none()
                && trial.faults.iter().all(|f| !f.kind.blocking())
                && kept.peek().is_some()
                && kept.all(|s| s.failure.is_none())
        })
    }

    /// Entscheidet über den Vorschlag. `false`, wenn es keinen mehr gibt.
    pub fn answer_overhaul(&mut self, yes: bool, now: i64) -> bool {
        if yes {
            let accepted = self.overhaul.accept();
            if accepted {
                self.resume();
            }
            return accepted;
        }
        let gaps = self.care.as_ref().map_or(&[][..], |c| &c.gaps);
        let halted = self.overhaul.wanted.is_some();
        self.overhaul.decline(now, gaps);
        // Angehalten war das fertige Produkt nur dafür.
        if halted && self.stage == Stage::Live && self.wishes.is_empty() {
            self.status = Status::Idle;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::{Ecosystem, Project, Severity};

    fn jump(name: &str, current: &str, target: &str) -> Jump {
        Jump {
            project: Project {
                ecosystem: Ecosystem::Npm,
                dir: String::new(),
            },
            name: name.into(),
            current: current.into(),
            target: target.into(),
        }
    }

    fn gap(block: &str, version: &str, id: &str, fixable: bool) -> Gap {
        Gap {
            block: block.into(),
            versions: vec![version.into()],
            ids: vec![id.into()],
            severity: Severity::High,
            fixable,
            harmful: false,
        }
    }

    fn both() -> Vec<Jump> {
        vec![jump("a", "1.0.0", "2.0.0"), jump("b", "3.0.0", "6.0.0")]
    }

    fn offered(o: &Overhaul) -> Option<&str> {
        o.offer.as_ref().map(|s| s.jump.name.as_str())
    }

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn eine_luecke_geht_vor_dann_der_groesste_rueckstand() {
        let mut o = Overhaul::default();
        assert!(o.consider(NOW, both(), &[]));
        assert_eq!(offered(&o), Some("b"));
        let mut o = Overhaul::default();
        assert!(o.consider(NOW, both(), &[gap("a", "1.0.0", "G-1", true)]));
        assert_eq!(offered(&o), Some("a"));
        assert_eq!(o.offer.unwrap().holes, ["G-1"]);
        // Ohne Korrektur oder in einer anderen Version hilft die Umstellung nicht.
        for other in [
            gap("a", "1.0.0", "G-1", false),
            gap("a", "0.9.0", "G-1", true),
        ] {
            let mut o = Overhaul::default();
            o.consider(NOW, both(), &[other]);
            assert_eq!(offered(&o), Some("b"));
        }
    }

    #[test]
    fn hoechstens_ein_vorschlag_im_monat() {
        let mut o = Overhaul::default();
        assert!(o.looks(NOW, &[]));
        o.consider(NOW, both(), &[]);
        assert!(o.accept());
        o.done(Effort::default());
        let rest = || vec![jump("a", "1.0.0", "2.0.0")];
        let hole = [gap("a", "1.0.0", "G-1", true)];
        let early = NOW + OFFER_EVERY - 1;
        assert!(!o.looks(early, &hole));
        assert!(!o.consider(early, rest(), &hole));
        assert!(o.looks(NOW + OFFER_EVERY, &[]));
        assert!(o.consider(NOW + OFFER_EVERY, rest(), &[]));
    }

    #[test]
    fn ein_offener_vorschlag_bleibt_aktuell_und_verschwindet_wenn_er_erledigt_ist() {
        let mut o = Overhaul::default();
        o.consider(NOW, both(), &[]);
        let next = vec![jump("b", "3.0.0", "7.0.0")];
        assert!(!o.consider(NOW + DAY, next, &[gap("b", "3.0.0", "G-1", true)]));
        let offer = o.offer.clone().unwrap();
        assert_eq!(
            (offer.jump.target.as_str(), offer.at, offer.holes.len()),
            ("7.0.0", NOW, 1)
        );
        assert!(!o.consider(NOW + 2 * DAY, vec![jump("a", "1.0.0", "2.0.0")], &[]));
        assert_eq!(offered(&o), None);
    }

    #[test]
    fn spaeter_gilt_drei_monate_ausser_bei_einer_neuen_luecke() {
        let old = [gap("b", "3.0.0", "G-1", true)];
        let mut o = Overhaul::default();
        o.consider(NOW, both(), &old);
        o.decline(NOW, &old);
        for day in [1, 40, 91] {
            assert!(!o.consider(NOW + day * DAY, both(), &old), "Tag {day}");
        }
        let mut again = o.clone();
        assert!(again.consider(NOW + LATER, both(), &old));

        let new = [gap("b", "3.0.0", "G-2", true)];
        assert!(o.looks(NOW + DAY, &new));
        let mut soon = o.clone();
        assert!(soon.consider(NOW + DAY, both(), &new));
        assert_eq!(offered(&soon), Some("b"));

        // Ein anderer Baustein wäre ein zweiter Vorschlag im selben Monat.
        let other = [gap("a", "1.0.0", "G-3", true)];
        assert!(!o.consider(NOW + DAY, both(), &other));
        assert!(o.consider(NOW + OFFER_EVERY, both(), &other));
        assert_eq!(offered(&o), Some("a"));
    }

    #[test]
    fn gescheitertes_ruht_und_laesst_sich_von_hand_wiederholen() {
        let mut o = Overhaul::default();
        o.consider(NOW, both(), &[]);
        o.accept();
        o.failed(NOW, "Grund".into(), &[]);
        assert_eq!(o.failed.as_ref().unwrap().reason, "Grund");
        assert!(o.consider(NOW + OFFER_EVERY, both(), &[]));
        assert_eq!(offered(&o), Some("a"), "b ruht");
        assert_eq!(o.failed, None);

        let mut o = Overhaul::default();
        o.consider(NOW, both(), &[]);
        o.accept();
        o.failed(NOW, "Grund".into(), &[]);
        assert!(o.accept());
        assert_eq!(o.wanted.as_ref().unwrap().jump.name, "b");
        o.done(Effort::default());
        assert!(o.rests.is_empty());
        assert!(!o.accept());
    }

    #[test]
    fn versionen_unter_eins_und_seltsame_zaehlen_als_ein_sprung() {
        assert_eq!(distance(&jump("a", "0.3.0", "0.9.0")), 1);
        assert_eq!(distance(&jump("a", "4.1.0", "7.0.0")), 3);
        assert_eq!(distance(&jump("a", "v4", "7.0.0")), 1);
    }
}
