//! Der Pflegebericht (ADR-0128): was bei der letzten Prüfung des Produkts
//! nachgesehen wurde, was sich seit dem Bericht davor erneuert hat und was offen
//! ist. Er entsteht nur aus dem, was die Endkontrolle ohnehin herausfindet, also
//! ohne Agent und ohne Kosten. Sätze für Menschen schreibt die Oberfläche.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::care::{LockedPackage, Severity, Vulnerability};

/// Eine bekannte Sicherheitslücke in einem fremden Baustein.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub block: String,
    pub versions: Vec<String>,
    /// Kennungen in der Datenbank, zum Nachlesen.
    pub ids: Vec<String>,
    /// Die schwerste, falls es mehrere sind.
    pub severity: Severity,
    /// Für alles davon gibt es eine reparierte Fassung.
    pub fixable: bool,
    /// Der Baustein selbst ist als Schadsoftware gemeldet.
    pub harmful: bool,
}

/// Ein Baustein, der jetzt in einer anderen Fassung im Produkt steckt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renewed {
    pub block: String,
    pub from: String,
    pub to: String,
}

/// Was sich zuletzt getan hat. Bleibt stehen, bis es Neueres gibt, damit es auch
/// sieht, wer nicht jeden Tag nachschaut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renewal {
    pub at: i64,
    pub blocks: Vec<Renewed>,
    /// Bausteine, deren Lücken geschlossen sind.
    pub closed: Vec<String>,
}

/// Was die Endkontrolle für den Bericht festhält.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// Der geprüfte Stand.
    pub commit: String,
    /// Bestandene eigene Prüfungen des Produkts, etwa seine Tests.
    pub checks: usize,
    /// Fremde Bausteine, die mit der Liste bekannter Lücken verglichen wurden.
    pub blocks: usize,
    /// Mit Testkonten ausprobiert, wer an welche Einträge kommt.
    pub access: bool,
    /// Die Liste bekannter Lücken war nicht erreichbar.
    pub offline: bool,
    pub gaps: Vec<Gap>,
    pub renewed: Vec<Renewed>,
}

/// Was sich von einer Prüfung bis zum nächsten Bericht ansammelt. Eine Prüfung
/// kann sich über Reparaturen und Neustarts ziehen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    /// Bausteine, in denen unterwegs eine Lücke auffiel.
    #[serde(default)]
    pub gaps: BTreeSet<String>,
    /// Warum eine Aktualisierung nicht übernommen wurde.
    #[serde(default)]
    pub left_out: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareReport {
    pub at: i64,
    pub commit: String,
    pub checks: usize,
    pub blocks: usize,
    pub access: bool,
    /// So viele Funktionen klappten beim Probelauf im Browser.
    pub tried: usize,
    pub offline: bool,
    /// Dateien, deren Bausteine sich nicht vergleichen ließen.
    pub unchecked: Vec<String>,
    pub gaps: Vec<Gap>,
    /// Weitere offene Punkte beim Namen, ohne die Lücken.
    pub open: Vec<String>,
    pub left_out: Option<String>,
    pub renewal: Option<Renewal>,
}

/// So beginnt der Name jedes Befunds zu einer bekannten Lücke in einem Baustein.
pub(super) const HOLE: &str = "Sicherheitslücke in ";

/// Name eines Befunds zu einem Baustein mit bekannter Lücke.
pub(super) fn gap_name(block: &str) -> String {
    format!("Sicherheitslücke in {block}")
}

/// Fasst Funde je Baustein zusammen, die schwersten zuerst. Dieselbe Lücke steht
/// in der Datenbank oft unter mehreren Kennungen und im Projekt in mehreren
/// Dateien.
pub(super) fn gaps(found: &[Vulnerability]) -> Vec<Gap> {
    let mut by_block: BTreeMap<&str, Gap> = BTreeMap::new();
    for v in found {
        let gap = by_block.entry(&v.package).or_insert_with(|| Gap {
            block: v.package.clone(),
            versions: Vec::new(),
            ids: Vec::new(),
            severity: v.severity,
            fixable: true,
            harmful: false,
        });
        gap.severity = gap.severity.min(v.severity);
        gap.fixable &= v.fixed.is_some();
        gap.harmful |= v.id.starts_with("MAL-");
        for (list, value) in [(&mut gap.versions, &v.version), (&mut gap.ids, &v.id)] {
            if !list.contains(value) {
                list.push(value.clone());
            }
        }
    }
    let mut list: Vec<Gap> = by_block.into_values().collect();
    list.sort_by_key(|gap| (!gap.harmful, gap.severity));
    list
}

/// Welche Bausteine es vorher und nachher gibt, aber in anderer Fassung.
pub(super) fn renewed(before: &[LockedPackage], after: &[LockedPackage]) -> Vec<Renewed> {
    type Versions<'a> = BTreeMap<(&'a str, &'a str), BTreeSet<&'a str>>;
    fn versions(list: &[LockedPackage]) -> Versions<'_> {
        let mut map = Versions::new();
        for p in list {
            map.entry((&p.name, &p.ecosystem))
                .or_default()
                .insert(&p.version);
        }
        map
    }
    let (before, after) = (versions(before), versions(after));
    let only = |a: &BTreeSet<&str>, b: &BTreeSet<&str>| {
        a.difference(b).copied().collect::<Vec<_>>().join(", ")
    };
    after
        .iter()
        .filter_map(|(key, new)| {
            let old = before.get(key)?;
            let (from, to) = (only(old, new), only(new, old));
            (!from.is_empty() && !to.is_empty()).then(|| Renewed {
                block: key.0.to_string(),
                from,
                to,
            })
        })
        .collect()
}

impl CareReport {
    /// Der neue Bericht. `known` sind die offenen Punkte des Wegs beim Namen.
    pub(super) fn new(
        at: i64,
        facts: Facts,
        unchecked: Vec<String>,
        known: &[String],
        tried: usize,
        round: Round,
        before: Option<&CareReport>,
    ) -> Self {
        let mut gaps = facts.gaps;
        let earlier = before.map_or(&[][..], |b| &b.gaps);
        let mut closed = Vec::new();
        if facts.offline {
            // Ohne Auskunft ist keine Lücke behoben. Bekanntes bleibt stehen, es
            // sei denn, der Baustein ist inzwischen ein anderer.
            gaps.extend(
                earlier
                    .iter()
                    .filter(|gap| facts.renewed.iter().all(|r| r.block != gap.block))
                    .cloned(),
            );
        } else {
            let mut seen = round.gaps;
            seen.extend(earlier.iter().map(|gap| gap.block.clone()));
            closed.extend(
                seen.into_iter()
                    .filter(|block| gaps.iter().all(|gap| gap.block != *block)),
            );
        }
        let open = known
            .iter()
            .filter(|name| gaps.iter().all(|gap| gap_name(&gap.block) != **name))
            .cloned()
            .collect();
        let renewal = if facts.renewed.is_empty() && closed.is_empty() {
            before.and_then(|b| b.renewal.clone())
        } else {
            Some(Renewal {
                at,
                blocks: facts.renewed,
                closed,
            })
        };
        Self {
            at,
            commit: facts.commit,
            checks: facts.checks,
            blocks: facts.blocks,
            access: facts.access,
            tried,
            offline: facts.offline,
            unchecked,
            gaps,
            open,
            left_out: round.left_out,
            renewal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(package: &str, id: &str, severity: Severity, fixed: Option<&str>) -> Vulnerability {
        Vulnerability {
            id: id.into(),
            aliases: vec![],
            summary: String::new(),
            severity,
            package: package.into(),
            version: "1.0.0".into(),
            file: "package-lock.json".into(),
            fixed: fixed.map(Into::into),
        }
    }

    fn package(name: &str, version: &str) -> LockedPackage {
        LockedPackage {
            ecosystem: "npm".into(),
            name: name.into(),
            version: version.into(),
            file: "package-lock.json".into(),
        }
    }

    fn report(facts: Facts, round: Round, before: Option<&CareReport>) -> CareReport {
        CareReport::new(9, facts, vec![], &[], 0, round, before)
    }

    #[test]
    fn jeder_name_einer_luecke_ist_als_luecke_erkennbar() {
        assert!(gap_name("svelte").starts_with(HOLE));
    }

    #[test]
    fn mehrere_funde_je_baustein_werden_einer() {
        let list = gaps(&[
            hole("a", "GHSA-1", Severity::Low, Some("2.0.0")),
            hole("b", "GHSA-2", Severity::Moderate, Some("2.0.0")),
            hole("b", "GHSA-3", Severity::Critical, None),
            hole("b", "GHSA-3", Severity::Critical, None),
            hole("c", "MAL-1", Severity::Unknown, None),
        ]);
        let short: Vec<_> = list
            .iter()
            .map(|g| (g.block.as_str(), g.ids.len(), g.fixable, g.harmful))
            .collect();
        assert_eq!(
            short,
            [
                ("c", 1, false, true),
                ("b", 2, false, false),
                ("a", 1, true, false)
            ]
        );
        assert_eq!(list[1].severity, Severity::Critical);
        assert_eq!(list[1].versions, ["1.0.0"]);
    }

    #[test]
    fn erneuert_heisst_vorher_und_nachher_da() {
        let before = [
            package("a", "1.0.0"),
            package("b", "1.0.0"),
            package("b", "2.0.0"),
            package("weg", "1.0.0"),
        ];
        let after = [
            package("a", "1.1.0"),
            package("b", "2.0.0"),
            package("neu", "1.0.0"),
        ];
        assert_eq!(
            renewed(&before, &after),
            [Renewed {
                block: "a".into(),
                from: "1.0.0".into(),
                to: "1.1.0".into()
            }]
        );
    }

    #[test]
    fn eine_luecke_verschwindet_erst_wenn_sie_wirklich_behoben_ist() {
        let open = Facts {
            gaps: gaps(&[hole("a", "GHSA-1", Severity::High, None)]),
            ..Facts::default()
        };
        let first = report(open, Round::default(), None);
        assert_eq!((first.gaps.len(), &first.renewal), (1, &None));
        // Ohne Netz weiß niemand, ob sie noch besteht.
        let offline = Facts {
            offline: true,
            ..Facts::default()
        };
        let second = report(offline, Round::default(), Some(&first));
        assert_eq!((&second.gaps, &second.renewal), (&first.gaps, &None));
        let third = report(Facts::default(), Round::default(), Some(&second));
        assert!(third.gaps.is_empty());
        assert_eq!(third.renewal.as_ref().unwrap().closed, ["a"]);
        // Das Letzte, was sich getan hat, bleibt sichtbar.
        let fourth = report(Facts::default(), Round::default(), Some(&third));
        assert_eq!(fourth.renewal, third.renewal);
    }

    #[test]
    fn unterwegs_geschlossene_luecken_stehen_im_bericht() {
        let round = Round {
            gaps: ["a".to_string(), "b".to_string()].into(),
            left_out: None,
        };
        let facts = Facts {
            gaps: gaps(&[hole("b", "GHSA-1", Severity::High, Some("2.0.0"))]),
            ..Facts::default()
        };
        let known = ["Sicherheitslücke in b".to_string(), "Anderes".to_string()];
        let made = CareReport::new(9, facts, vec![], &known, 0, round, None);
        assert_eq!(made.renewal.unwrap().closed, ["a"]);
        assert_eq!(made.open, ["Anderes"], "Lücken stehen nicht doppelt da");
    }
}
