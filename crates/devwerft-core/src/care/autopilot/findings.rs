//! Befunde eines Autopilot-Laufs und wann daraus eine Benachrichtigung wird.
//! Jeder Befund hat einen stabilen Schlüssel: Gemeldet wird nur, was beim
//! vorigen Lauf noch nicht da war.

use serde::{Deserialize, Serialize};

use crate::care::{
    Leak, MissingInGuide, Outdated, Project, Severity, TriageItem, Unchecked, UncheckedReason,
    UpdateKind, Vulnerability,
};
use crate::git::BranchCleanup;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Bereich wie in der Repo-Pflege: `dependencies`, `security`, `branches`, `triage`, `guide`, `git`.
    pub area: String,
    pub level: Level,
    /// Stabiler Schlüssel zum Vergleich mit dem vorigen Lauf.
    pub key: String,
    pub text: String,
}

impl Finding {
    pub(super) fn new(area: &str, level: Level, key: String, text: String) -> Self {
        Self {
            area: area.to_string(),
            level,
            key,
            text,
        }
    }

    /// Ein Bereich ließ sich nicht prüfen, z. B. weil ein Werkzeug fehlt.
    pub fn error(area: &str, text: impl Into<String>) -> Self {
        Self::new(area, Level::Warning, format!("{area}:fehler"), text.into())
    }

    /// Wie [`Self::error`], für ein Teilprojekt. Davon können mehrere scheitern.
    pub fn project_error(project: &Project, text: &str) -> Self {
        let mut finding = Self::error("dependencies", format!("/{}: {text}", project.dir));
        finding.key = format!("{}:{:?}/{}", finding.key, project.ecosystem, project.dir);
        finding
    }
}

/// Ein vorgeschlagener Pull Request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub title: String,
    pub branch: String,
    pub url: String,
    /// `true`, wenn der Vorschlag schon von einem früheren Lauf stammt.
    #[serde(default)]
    pub existing: bool,
}

/// Ergebnis eines Laufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RunReport {
    /// Beginn, Sekunden seit 1970-01-01 UTC.
    pub started: i64,
    pub finished: i64,
    /// `true` bei einem Lauf nach Zeitplan, `false` bei „Jetzt prüfen“.
    pub scheduled: bool,
    pub findings: Vec<Finding>,
    pub proposal: Option<Proposal>,
}

impl RunReport {
    /// Nennt jeden Befund nur einmal, auch wenn ihn mehrere Teilprojekte melden.
    /// Die Oberfläche unterscheidet Befunde am Schlüssel.
    pub fn without_repeats(mut self) -> Self {
        let mut seen = std::collections::BTreeSet::new();
        self.findings.retain(|f| seen.insert(f.key.clone()));
        self
    }
}

/// Text für die Benachrichtigung des Systems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_string()
    } else {
        many.replace("{n}", &n.to_string())
    }
}

pub fn dependency_findings(outdated: &[Outdated]) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut compatible: Vec<&Outdated> = outdated.iter().filter(|o| o.ready()).collect();
    compatible.sort_by(|a, b| a.name.cmp(&b.name));
    if !compatible.is_empty() {
        let key = compatible
            .iter()
            .map(|o| format!("{}@{}", o.name, o.target))
            .collect::<Vec<_>>()
            .join(",");
        out.push(Finding::new(
            "dependencies",
            Level::Info,
            format!("deps:compatible:{key}"),
            plural(
                compatible.len(),
                "1 Abhängigkeit ist gefahrlos aktualisierbar",
                "{n} Abhängigkeiten sind gefahrlos aktualisierbar",
            ),
        ));
    }
    for o in outdated.iter().filter(|o| o.kind == UpdateKind::Major) {
        out.push(Finding::new(
            "dependencies",
            Level::Info,
            format!("deps:major:{}@{}", o.name, o.target),
            format!(
                "{}: neue Hauptversion {} (jetzt {})",
                o.name, o.target, o.current
            ),
        ));
    }
    out
}

pub fn vulnerability_findings(list: &[Vulnerability]) -> Vec<Finding> {
    list.iter()
        .map(|v| {
            let level = match v.severity {
                Severity::Critical | Severity::High => Level::Critical,
                _ => Level::Warning,
            };
            let fix = v
                .fixed
                .as_ref()
                .map(|f| format!(", behoben in {f}"))
                .unwrap_or_default();
            Finding::new(
                "security",
                level,
                format!("vuln:{}:{}@{}", v.id, v.package, v.version),
                format!("Sicherheitslücke in {} {}{fix}", v.package, v.version),
            )
        })
        .collect()
}

/// Was der Abgleich nicht erfasst hat. Steht still im Verlauf, damit ein Lauf
/// ohne Sicherheitslücken nicht nach vollständiger Prüfung aussieht.
pub fn unchecked_findings(list: &[Unchecked]) -> Vec<Finding> {
    list.iter()
        .map(|u| {
            let why = match u.reason {
                UncheckedReason::NoLockfile => "keine Sperrdatei".to_string(),
                UncheckedReason::UnknownFormat => "unbekanntes Format".to_string(),
                UncheckedReason::Unreadable => "nicht lesbar".to_string(),
                UncheckedReason::Unpinned => plural(
                    u.count,
                    "1 Paket ohne feste Version",
                    "{n} Pakete ohne feste Version",
                ),
                UncheckedReason::ForeignSource => plural(
                    u.count,
                    "1 Paket aus fremder Quelle",
                    "{n} Pakete aus fremder Quelle",
                ),
                UncheckedReason::ShallowHistory => "älterer Verlauf fehlt".to_string(),
            };
            Finding::new(
                "security",
                Level::Info,
                format!("unchecked:{}:{:?}", u.file, u.reason),
                format!("Nicht auf Sicherheitslücken geprüft: {} ({why})", u.file),
            )
        })
        .collect()
}

/// Offene Funde. Was nur noch in alten Commits steht, gehört auch dazu.
pub fn leak_findings<'a>(open: impl Iterator<Item = &'a Leak>) -> Vec<Finding> {
    open.map(|leak| {
        let (key, text) = match (leak.current.first(), &leak.origin) {
            (Some(now), _) => (
                format!("secret:{}:{}", now.file, leak.rule),
                format!("Mögliches Geheimnis in {} (Zeile {})", now.file, now.line),
            ),
            (None, origin) => (
                format!("secret:{}", leak.id),
                format!(
                    "Mögliches Geheimnis in einem älteren Stand: {}",
                    origin.as_ref().map_or("", |o| o.file.as_str())
                ),
            ),
        };
        Finding::new("security", Level::Critical, key, text)
    })
    .collect()
}

/// So viele Stellen einer Anleitung werden höchstens einzeln genannt.
const MAX_GUIDE: usize = 20;

pub fn guide_findings(list: &[MissingInGuide]) -> Vec<Finding> {
    let mut out: Vec<Finding> = list
        .iter()
        .take(MAX_GUIDE)
        .map(|m| {
            Finding::new(
                "guide",
                Level::Warning,
                format!("guide:{}:{}", m.file, m.text),
                format!("{}, Zeile {}: „{}“ gibt es nicht", m.file, m.line, m.text),
            )
        })
        .collect();
    if let Some(more) = list.len().checked_sub(MAX_GUIDE).filter(|n| *n > 0) {
        out.push(Finding::new(
            "guide",
            Level::Info,
            "guide:mehr".into(),
            plural(
                more,
                "1 weitere Stelle in den Anleitungen",
                "{n} weitere Stellen in den Anleitungen",
            ),
        ));
    }
    out
}

pub fn branch_findings(list: &[BranchCleanup]) -> Vec<Finding> {
    if list.is_empty() {
        return Vec::new();
    }
    let mut names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
    names.sort_unstable();
    vec![Finding::new(
        "branches",
        Level::Info,
        format!("branches:{}", names.join(",")),
        plural(
            list.len(),
            "1 alten Branch aufräumen",
            "{n} alte Branches aufräumen",
        ),
    )]
}

pub fn triage_findings(items: &[TriageItem]) -> Vec<Finding> {
    let mut out = Vec::new();
    let numbers = |pick: &dyn Fn(&TriageItem) -> bool| -> Vec<String> {
        items
            .iter()
            .filter(|i| pick(i))
            .map(|i| i.issue.number.to_string())
            .collect()
    };
    let unlabeled = numbers(&|i| !i.suggested_labels.is_empty());
    if !unlabeled.is_empty() {
        out.push(Finding::new(
            "triage",
            Level::Info,
            format!("triage:labels:{}", unlabeled.join(",")),
            plural(
                unlabeled.len(),
                "1 Eintrag ohne Label",
                "{n} Einträge ohne Label",
            ),
        ));
    }
    let stale = numbers(&|i| i.stale);
    if !stale.is_empty() {
        out.push(Finding::new(
            "triage",
            Level::Info,
            format!("triage:stale:{}", stale.join(",")),
            plural(
                stale.len(),
                "1 Eintrag lange ohne Bewegung",
                "{n} Einträge lange ohne Bewegung",
            ),
        ));
    }
    out
}

/// Befunde aus `current`, die es im vorigen Lauf nicht gab.
pub fn new_findings<'a>(previous: Option<&RunReport>, current: &'a RunReport) -> Vec<&'a Finding> {
    current
        .findings
        .iter()
        .filter(|f| previous.is_none_or(|p| p.findings.iter().all(|old| old.key != f.key)))
        .collect()
}

/// Benachrichtigung nur bei neuen Warnungen oder einem neuen Vorschlag.
/// Reine Hinweise (veraltete Pakete, alte Branches) landen still im Verlauf.
pub fn notice_for(
    project: &str,
    previous: Option<&RunReport>,
    current: &RunReport,
) -> Option<Notice> {
    let mut lines: Vec<String> = new_findings(previous, current)
        .into_iter()
        .filter(|f| f.level >= Level::Warning)
        .map(|f| f.text.clone())
        .collect();
    let critical = current.findings.iter().any(|f| f.level == Level::Critical);
    if let Some(p) = current.proposal.as_ref().filter(|p| !p.existing) {
        lines.push(format!("Vorschlag zum Prüfen: {}", p.title));
    }
    if lines.is_empty() {
        return None;
    }
    let more = lines.len().saturating_sub(3);
    lines.truncate(3);
    if more > 0 {
        lines.push(format!("… und {more} weitere"));
    }
    Some(Notice {
        title: if critical {
            format!("{project}: bitte ansehen")
        } else {
            format!("{project}: Repo-Pflege")
        },
        body: lines.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::{Origin, Place};
    use crate::forge::Issue;
    use crate::git::CleanupReason;

    fn outdated(name: &str, target: &str, kind: UpdateKind) -> Outdated {
        Outdated {
            name: name.into(),
            current: "1.0.0".into(),
            target: target.into(),
            kind,
            ready_on: None,
            security: false,
        }
    }

    #[test]
    fn teilprojekte_scheitern_getrennt_und_gleiches_steht_einmal_da() {
        let project = |dir: &str| Project {
            ecosystem: crate::care::Ecosystem::Composer,
            dir: dir.into(),
        };
        let failed = |dir| Finding::project_error(&project(dir), "composer ist nicht installiert");
        let report = RunReport {
            findings: vec![failed("a"), failed("b"), failed("a")],
            ..RunReport::default()
        }
        .without_repeats();
        assert_eq!(report.findings.len(), 2);
        assert_eq!(
            report.findings[1].text,
            "/b: composer ist nicht installiert"
        );
    }

    #[test]
    fn lange_liste_aus_anleitungen_wird_gekuerzt() {
        let missing: Vec<MissingInGuide> = (0..22)
            .map(|i| MissingInGuide {
                file: "AGENTS.md".into(),
                line: i + 1,
                text: format!("make z{i}"),
            })
            .collect();
        let findings = guide_findings(&missing);
        assert_eq!(findings.len(), 21);
        assert_eq!(
            findings[0].text,
            "AGENTS.md, Zeile 1: „make z0“ gibt es nicht"
        );
        assert_eq!(findings[20].text, "2 weitere Stellen in den Anleitungen");
        assert_eq!(guide_findings(&missing[..1]).len(), 1);
    }

    #[test]
    fn ungeprueftes_steht_im_lauf_ohne_zu_stoeren() {
        let list = [
            (UncheckedReason::UnknownFormat, 0),
            (UncheckedReason::Unpinned, 1),
            (UncheckedReason::ForeignSource, 2),
        ]
        .map(|(reason, count)| Unchecked {
            file: "x".into(),
            reason,
            count,
        });
        let report = RunReport {
            findings: unchecked_findings(&list),
            ..RunReport::default()
        };
        let texts: Vec<&str> = report.findings.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Nicht auf Sicherheitslücken geprüft: x (unbekanntes Format)",
                "Nicht auf Sicherheitslücken geprüft: x (1 Paket ohne feste Version)",
                "Nicht auf Sicherheitslücken geprüft: x (2 Pakete aus fremder Quelle)",
            ]
        );
        assert_eq!(notice_for("App", None, &report), None);
    }

    fn vuln(id: &str, severity: Severity) -> Vulnerability {
        Vulnerability {
            id: id.into(),
            aliases: vec![],
            summary: String::new(),
            severity,
            package: "serde".into(),
            version: "1.0.0".into(),
            file: "Cargo.lock".into(),
            fixed: Some("1.0.1".into()),
        }
    }

    fn report(findings: Vec<Finding>) -> RunReport {
        RunReport {
            findings,
            ..RunReport::default()
        }
    }

    #[test]
    fn kompatible_updates_werden_zusammengefasst() {
        let list = [
            outdated("b", "1.2.0", UpdateKind::Compatible),
            outdated("a", "1.1.0", UpdateKind::Compatible),
            outdated("c", "2.0.0", UpdateKind::Major),
        ];
        let f = dependency_findings(&list);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].key, "deps:compatible:a@1.1.0,b@1.2.0");
        assert_eq!(f[0].text, "2 Abhängigkeiten sind gefahrlos aktualisierbar");
        assert_eq!(f[1].key, "deps:major:c@2.0.0");
        let mut waiting = list[0].clone();
        waiting.ready_on = chrono::NaiveDate::from_ymd_opt(2026, 12, 26);
        assert!(dependency_findings(&[waiting]).is_empty());
        assert!(dependency_findings(&[]).is_empty());
    }

    #[test]
    fn schwere_luecken_sind_kritisch() {
        let f = vulnerability_findings(&[vuln("A", Severity::High), vuln("B", Severity::Low)]);
        assert_eq!(f[0].level, Level::Critical);
        assert_eq!(f[1].level, Level::Warning);
        assert!(f[0].text.contains("behoben in 1.0.1"));
    }

    #[test]
    fn geheimnisse_und_branches() {
        let now = Leak {
            id: "1".into(),
            rule: "aws".into(),
            tail: String::new(),
            origin: None,
            current: vec![Place {
                file: ".env".into(),
                line: 3,
            }],
            settled: None,
        };
        let old = Leak {
            id: "2".into(),
            origin: Some(Origin {
                commit: "abcd1234".into(),
                at: 1,
                file: "alt.js".into(),
                line: 1,
            }),
            current: vec![],
            ..now.clone()
        };
        let s = leak_findings([&now, &old].into_iter());
        assert_eq!(s[0].key, "secret:.env:aws");
        assert_eq!(s[1].key, "secret:2");
        assert!(s[1].text.contains("älteren Stand: alt.js"));
        let b = branch_findings(&[BranchCleanup {
            name: "alt".into(),
            reason: CleanupReason::Merged,
            unique_commits: 0,
            last_commit: 0,
            summary: String::new(),
        }]);
        assert_eq!(b[0].text, "1 alten Branch aufräumen");
        assert!(branch_findings(&[]).is_empty());
    }

    #[test]
    fn triage_zaehlt_ohne_label_und_liegengebliebene() {
        let item = |number, labels: Vec<&str>, stale| TriageItem {
            issue: Issue {
                number,
                title: String::new(),
                body: String::new(),
                labels: vec![],
                author: String::new(),
                updated_at: String::new(),
                comments: 0,
                is_pull_request: false,
                draft: false,
                html_url: String::new(),
            },
            suggested_labels: labels.into_iter().map(String::from).collect(),
            stale,
            idle_days: 0,
        };
        let f = triage_findings(&[item(1, vec!["bug"], true), item(2, vec![], true)]);
        assert_eq!(f[0].key, "triage:labels:1");
        assert_eq!(f[1].key, "triage:stale:1,2");
        assert_eq!(f[1].text, "2 Einträge lange ohne Bewegung");
    }

    #[test]
    fn nur_neue_warnungen_melden() {
        let old = report(vulnerability_findings(&[vuln("A", Severity::Low)]));
        // Gleicher Stand wie zuvor: still.
        assert_eq!(notice_for("p", Some(&old), &old), None);
        // Neue Lücke: melden.
        let new = report(vulnerability_findings(&[
            vuln("A", Severity::Low),
            vuln("B", Severity::Critical),
        ]));
        let n = notice_for("p", Some(&old), &new).unwrap();
        assert_eq!(n.title, "p: bitte ansehen");
        assert_eq!(n.body, "Sicherheitslücke in serde 1.0.0, behoben in 1.0.1");
        // Reine Hinweise bleiben still, auch beim ersten Lauf.
        let info = report(dependency_findings(&[outdated(
            "a",
            "1.1.0",
            UpdateKind::Compatible,
        )]));
        assert_eq!(notice_for("p", None, &info), None);
    }

    #[test]
    fn neuer_vorschlag_wird_gemeldet_alter_nicht() {
        let mut r = report(vec![]);
        r.proposal = Some(Proposal {
            title: "Abhängigkeiten aktualisieren".into(),
            branch: "b".into(),
            url: "u".into(),
            existing: false,
        });
        let n = notice_for("p", None, &r).unwrap();
        assert_eq!(n.title, "p: Repo-Pflege");
        assert!(n.body.starts_with("Vorschlag zum Prüfen"));
        r.proposal.as_mut().unwrap().existing = true;
        assert_eq!(notice_for("p", None, &r), None);
    }

    #[test]
    fn lange_listen_werden_gekuerzt() {
        let list: Vec<_> = (0..5)
            .map(|i| vuln(&i.to_string(), Severity::Low))
            .collect();
        let n = notice_for("p", None, &report(vulnerability_findings(&list))).unwrap();
        assert_eq!(n.body.lines().count(), 4);
        assert!(n.body.ends_with("… und 2 weitere"));
    }
}
