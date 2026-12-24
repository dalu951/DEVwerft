//! Arbeit, die an einer Nutzungsgrenze steht, wie das Handy sie zeigt
//! (ADR-0103). Quellen sind die Vormerkungen und das, was im Posteingang wegen
//! einer Grenze auf den Menschen wartet.

use std::collections::HashSet;
use std::path::PathBuf;

use super::{FlowRecord, Planned, SessionRecord, Work};
use crate::harness::{HarnessKind, Limit};

/// Mehr zeigt das Handy nicht.
const MAX_PAUSED: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paused {
    pub work: Work,
    /// Verlaufs-ID.
    pub id: String,
    /// Der Ordner, in dem es weitergeht.
    pub workdir: PathBuf,
    pub harness: HarnessKind,
    pub title: String,
    /// Bis dahin nimmt der Anbieter nichts an (Unix-Sekunden), falls bekannt.
    pub until: Option<i64>,
    /// Dann geht es von selbst weiter, falls vorgemerkt.
    pub at: Option<i64>,
}

/// Was der Verlauf über die Arbeit weiß.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halted {
    pub workdir: PathBuf,
    pub harness: HarnessKind,
    pub title: String,
    pub limit: Option<Limit>,
}

impl From<SessionRecord> for Halted {
    fn from(record: SessionRecord) -> Self {
        Self {
            workdir: record.project,
            harness: record.harness,
            title: record.title,
            limit: record.limit,
        }
    }
}

impl Halted {
    /// `None`, wenn es an diesem Ablauf nichts fortzusetzen gibt.
    pub fn of_flow(record: FlowRecord) -> Option<Self> {
        record.resumable()?;
        Some(Self {
            workdir: record.project,
            harness: record.harness,
            title: record.title,
            limit: record.limit,
        })
    }
}

/// Führt Vorgemerktes und an der Grenze Wartendes zusammen, das Nächste zuerst.
/// `running` nennt, was schon wieder läuft, `find` sieht im Verlauf nach.
pub fn paused(
    planned: Vec<Planned>,
    limited: Vec<(Work, String)>,
    running: &[String],
    find: impl Fn(Work, &str) -> Option<Halted>,
) -> Vec<Paused> {
    let planned = planned.into_iter().map(|p| (p.work, p.id, Some(p.at)));
    let limited = limited.into_iter().map(|(work, id)| (work, id, None));
    let mut seen = HashSet::new();
    let mut list: Vec<Paused> = planned
        .chain(limited)
        .filter(|(_, id, _)| !running.contains(id) && seen.insert(id.clone()))
        .filter_map(|(work, id, at)| {
            let found = find(work, &id)?;
            if at.is_none() && found.limit.is_none() {
                return None;
            }
            Some(Paused {
                work,
                id,
                workdir: found.workdir,
                harness: found.harness,
                title: found.title,
                until: found.limit.and_then(|limit| limit.until),
                at,
            })
        })
        .collect();
    list.sort_by_key(|p| p.at.or(p.until).unwrap_or(i64::MAX));
    list.truncate(MAX_PAUSED);
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::FlowRequest;
    use crate::harness::{Autonomy, SessionEvent};

    fn planned(id: &str, at: i64) -> Planned {
        Planned {
            work: Work::Session,
            id: id.into(),
            workdir: "/projekt".into(),
            harness: HarnessKind::Claude,
            at,
            autonomy: Autonomy::Careful,
            ask: false,
            hooks: false,
            text: "Mach weiter.".into(),
        }
    }

    fn at_limit(until: Option<i64>) -> SessionRecord {
        let mut record = SessionRecord::new("s", "/projekt".into(), HarnessKind::Codex, 1);
        record.begin_turn("Baue die Suche", 1);
        record.apply(&SessionEvent::Limit { until }, 2);
        record
    }

    #[test]
    fn vorgemerktes_und_wartendes_stehen_je_einmal_da() {
        let limited = ["offen", "bald", "laeuft", "geloescht", "weitergemacht"]
            .map(|id| (Work::Session, id.to_string()));
        let list = paused(
            vec![planned("spaet", 900), planned("bald", 160)],
            limited.into(),
            &["laeuft".to_string()],
            |_, id| match id {
                "geloescht" => None,
                "weitergemacht" => Some(Halted {
                    limit: None,
                    ..at_limit(None).into()
                }),
                "offen" => Some(at_limit(None).into()),
                _ => Some(at_limit(Some(100)).into()),
            },
        );
        let shown: Vec<_> = list
            .iter()
            .map(|p| (p.id.as_str(), p.until, p.at))
            .collect();
        assert_eq!(
            shown,
            [
                ("bald", Some(100), Some(160)),
                ("spaet", Some(100), Some(900)),
                ("offen", None, None),
            ]
        );
        assert_eq!(list[0].title, "Baue die Suche");
        assert_eq!(list[0].harness, HarnessKind::Codex);
    }

    #[test]
    fn ein_ablauf_ohne_zwischenstand_laesst_sich_nicht_fortsetzen() {
        let request = FlowRequest {
            harness: HarnessKind::Claude,
            workdir: "/projekt".into(),
            goal: "Suche".into(),
            autonomy: Autonomy::Careful,
            publish: false,
            task: None,
            research: None,
            issue: None,
            attachments: None,
            prove: false,
        };
        let mut record = FlowRecord::new("f", &request, "Suche", 1);
        record.limit = Some(Limit { until: Some(100) });
        assert_eq!(Halted::of_flow(record.clone()), None);
        let progress = serde_json::json!({"done": "plan", "branch": "devwerft/suche"});
        record.progress = Some(serde_json::from_value(progress).unwrap());
        assert_eq!(Halted::of_flow(record).unwrap().title, "Suche");
    }
}
