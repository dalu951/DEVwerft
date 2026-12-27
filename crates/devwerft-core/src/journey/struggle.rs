//! Ein Schritt, der hakt (ADR-0112). Hält fest, was schon versucht wurde und
//! womit es weitergeht: erst die Ursache suchen, dann in Teile zerlegen, dann
//! schlichter oder mit einem anderen Agenten. Kein Versuch bekommt denselben
//! Auftrag wie der davor.

use serde::{Deserialize, Serialize};

use super::drive::MAX_ATTEMPTS;
use crate::foreign::{NOTICE, Source, fence};
use crate::harness::HarnessKind;

/// So viele Gründe gehen in den nächsten Auftrag ein, die neuesten.
const MAX_REASONS: usize = 4;
/// Ein Grund kann die ganze Ausgabe der Tests enthalten. Das Ende zählt.
const MAX_REASON: usize = 2_000;

/// Ein konkreter Vorschlag, wie es weitergehen könnte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Way {
    /// Für den Menschen, ohne Fachwörter.
    pub title: String,
    /// Für den Agenten, falls der Mensch diesen Weg wählt.
    pub order: String,
}

/// Womit ein Schritt weitergeht.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Move {
    #[default]
    Build,
    /// Die Ursache suchen, ohne etwas zu ändern.
    Diagnose,
    /// In kleinere Teile zerlegen.
    Split,
    /// Vorschläge für den Menschen suchen und den Schritt zurückstellen.
    Advise,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Struggle {
    /// Gescheiterte Versuche seit der letzten Entscheidung des Menschen.
    pub failures: u32,
    /// Woran alle bisherigen Versuche scheiterten.
    pub tried: Vec<String>,
    pub next: Move,
    /// Was der Mensch dazu gesagt hat. Gilt für alle weiteren Versuche.
    pub tip: Option<String>,
    /// Ergebnis der Ursachensuche.
    pub finding: Option<String>,
    /// Dieser Agent übernimmt statt dem des Produkts.
    pub by: Option<HarnessKind>,
    /// Vorschläge, solange der Schritt auf den Menschen wartet.
    pub ways: Vec<Way>,
}

fn end_of(text: &str) -> String {
    let text = text.trim();
    let skip = text.chars().count().saturating_sub(MAX_REASON);
    if skip == 0 {
        return text.into();
    }
    format!("… {}", text.chars().skip(skip).collect::<String>())
}

impl Struggle {
    /// Ein Versuch ist gescheitert.
    pub(super) fn failed(&mut self, reason: &str) {
        self.failures += 1;
        let reason = match self.finding.take() {
            Some(finding) => format!("{}\nThis plan was followed:\n{finding}", end_of(reason)),
            None => end_of(reason),
        };
        self.tried.push(reason);
        let old = self.tried.len().saturating_sub(MAX_REASONS);
        self.tried.drain(..old);
        self.next = match self.failures {
            1 => Move::Diagnose,
            n if n < MAX_ATTEMPTS => Move::Split,
            _ => Move::Advise,
        };
    }

    /// Der Mensch hat entschieden: frische Versuche, das Bisherige bleibt bekannt.
    pub(super) fn again(&mut self, tip: &str, by: Option<HarnessKind>) {
        self.failures = 0;
        self.next = Move::Build;
        self.finding = None;
        self.ways.clear();
        self.by = by;
        if !tip.trim().is_empty() {
            self.tip = Some(tip.trim().into());
        }
    }

    /// Was der nächste Auftrag über die bisherigen Versuche sagt.
    pub fn hint(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(tip) = &self.tip {
            parts.push(format!("The user decided: {tip}"));
        }
        if !self.tried.is_empty() {
            let list: Vec<String> = (1..)
                .zip(&self.tried)
                .map(|(nr, reason)| format!("Attempt {nr}:\n{}", fence(Source::Agent, reason)))
                .collect();
            parts.push(format!(
                "Previous attempts at this step were discarded. None of their code is left. This \
                 is why they failed. {NOTICE}\n{}\nDo not repeat an approach that already failed.",
                list.join("\n")
            ));
        }
        if let Some(finding) = &self.finding {
            parts.push(format!(
                "Somebody investigated the failure before this attempt. Follow this unless the \
                 code proves it wrong:\n{finding}"
            ));
        }
        if self.failures + 1 >= MAX_ATTEMPTS {
            parts.push(
                "This is the last attempt. Take the plainest approach that meets the acceptance \
                 criteria, even if it looks basic: standard means only, no new packages, nothing \
                 optional."
                    .into(),
            );
        }
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }
}

/// Vorschläge, falls dem Agenten keine einfallen.
pub(super) fn plain_ways(language: &str) -> Vec<Way> {
    let titles = if language == "en" {
        [
            "Build only the bare minimum of it",
            "Take a completely different approach, even if it looks plainer",
        ]
    } else {
        [
            "Nur das Allernötigste davon bauen",
            "Einen ganz anderen Weg nehmen, auch wenn es schlichter aussieht",
        ]
    };
    let orders = [
        "Build only the smallest useful core of this step. Leave out everything else and adjust \
         the tests of this step to that core.",
        "Use a fundamentally different technique than all previous attempts, even if the result \
         looks plainer.",
    ];
    titles
        .into_iter()
        .zip(orders)
        .map(|(title, order)| Way {
            title: title.into(),
            order: order.into(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeder_versuch_bekommt_einen_anderen_auftrag() {
        let mut s = Struggle::default();
        let mut seen = vec![s.hint()];
        assert_eq!(seen[0], None);
        s.failed("Tests rot");
        assert_eq!(s.next, Move::Diagnose);
        s.finding = Some("Falsche Bibliothek".into());
        seen.push(s.hint());
        s.failed("Tests rot");
        assert_eq!(s.next, Move::Split);
        seen.push(s.hint());
        s.failed("Tests rot");
        assert_eq!(s.next, Move::Advise);
        s.again("Ohne Fotos", None);
        assert_eq!((s.failures, s.next), (0, Move::Build));
        seen.push(s.hint());
        for (i, hint) in seen.iter().enumerate() {
            assert!(!seen[..i].contains(hint), "{hint:?}");
        }
        let last = seen[3].as_ref().unwrap();
        assert!(last.contains("Ohne Fotos") && last.contains("Falsche Bibliothek"));
        assert!(seen[2].as_ref().unwrap().contains("last attempt"));
        assert!(!last.contains("last attempt"));
    }

    #[test]
    fn lange_gruende_und_viele_versuche_bleiben_kurz() {
        let mut s = Struggle::default();
        for nr in 0..9 {
            s.failed(&format!("{}Ende {nr}", "ä".repeat(9_000)));
        }
        assert_eq!(s.tried.len(), MAX_REASONS);
        assert!(s.tried[3].ends_with("Ende 8"));
        assert!(s.hint().unwrap().chars().count() < 10_000);
    }
}
