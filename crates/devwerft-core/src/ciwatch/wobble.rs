//! Zufällige Fehler von echten trennen (ADR-0123): Bevor ein Agent repariert,
//! startet der Wächter die roten Prüfungen einmal neu. Wird derselbe Stand
//! dabei grün, war es Zufall. Der Test gilt dann als wackelig, und ab dem
//! dritten Mal schlägt DEVwerft vor, ihn reparieren zu lassen.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::FailedCheck;
use crate::foreign::{Source, clean_line};
use crate::forge::{CiCheck, CiState, RerunScope};

/// So oft muss ein Test ohne Änderung am Code grün geworden sein, bis
/// DEVwerft seine Reparatur vorschlägt.
pub const SUGGEST_AFTER: u32 = 3;

/// Neu starten geht meist erst, wenn der Lauf zu Ende ist. Eine Prüfung, die
/// ewig „läuft“, hält die Reparatur höchstens so lange auf (Sekunden).
const FINISH: i64 = 30 * 60;
/// So lange darf ein Dienst nach dem Neustart noch den alten Stand melden.
const GRACE: i64 = 5 * 60;
/// Scheitern in einer Prüfung mehr Tests, liegt es kaum am einzelnen Test.
const MAX_TESTS: usize = 5;
const MAX_NAME: usize = 200;
const MAX_EXCERPT: usize = 3000;
/// Stände und wackelige Tests, die je Projekt im Gedächtnis bleiben.
const MAX_RUNS: usize = 30;
const MAX_SHAKY: usize = 50;
const FORGET: i64 = 90 * 24 * 60 * 60;

/// Was bei roter CI als Nächstes geschieht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Noch nichts tun. Der Grund steht für den Menschen da.
    Wait(&'static str),
    /// Die roten Prüfungen einmal neu starten.
    Restart,
    /// Der Fehler ist echt, oder neu starten geht nicht.
    Repair,
}

/// Eine rote Prüfung, wie sie zuletzt zu sehen war.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    name: String,
    /// Protokoll oder Adresse. Ändert sich nach einem Neustart bei den meisten
    /// Diensten und zeigt dann, dass das Ergebnis neu ist.
    id: String,
    tests: Vec<String>,
    excerpt: Option<String>,
}

/// Was der Wächter über einen Stand weiß.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Run {
    sha: String,
    red_since: i64,
    /// Rot und seitdem nicht wieder grün.
    failed: Vec<Seen>,
    /// Bleibt stehen, damit jeder Stand nur einmal neu startet.
    restarted: Option<i64>,
    /// Nach dem Neustart liefen die Prüfungen sichtbar.
    running: bool,
    /// Der Dienst hat den Neustart nicht angenommen.
    refused: bool,
}

/// Ein Test oder, wenn keiner zu erkennen ist, eine Prüfung mit
/// wechselndem Ergebnis.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shaky {
    pub name: String,
    /// Die Prüfung, in der es auffiel.
    pub check: String,
    pub times: u32,
    pub last: i64,
    /// Auszug aus dem letzten roten Protokoll, für die Reparatur.
    pub excerpt: Option<String>,
}

impl Shaky {
    /// Oft genug gesehen, um eine Reparatur vorzuschlagen?
    pub fn suggested(&self) -> bool {
        self.times >= SUGGEST_AFTER
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Project {
    runs: Vec<Run>,
    shaky: Vec<Shaky>,
}

/// Gedächtnis des Wächters für Neustarts und wackelige Tests
/// (`ci-wackelig.json` im Konfigordner der App).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wobbles {
    #[serde(default)]
    projects: BTreeMap<String, Project>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

impl Wobbles {
    pub fn load(file: &Path) -> Self {
        match crate::damaged::read::<Self>(file) {
            Ok(known) => Self {
                file: Some(file.to_path_buf()),
                ..known
            },
            Err(err) => {
                crate::diagnostics::fault("Wackelige Tests nicht lesbar", err);
                Self::default()
            }
        }
    }

    fn save(&self) {
        if let Some(file) = &self.file
            && let Ok(text) = serde_json::to_string_pretty(self)
            && let Err(err) = crate::storage::write_atomic(file, text.as_bytes())
        {
            crate::diagnostics::fault("Wackelige Tests nicht gespeichert", err);
        }
    }

    fn run(&mut self, project: &str, sha: &str) -> &mut Run {
        let runs = &mut self.projects.entry(project.to_string()).or_default().runs;
        let at = runs.iter().position(|r| r.sha == sha).unwrap_or_else(|| {
            let excess = (runs.len() + 1).saturating_sub(MAX_RUNS);
            runs.drain(..excess);
            runs.push(Run {
                sha: sha.to_string(),
                ..Run::default()
            });
            runs.len() - 1
        });
        &mut runs[at]
    }

    /// Hält fest, was gerade rot ist, solange der Neustart noch aussteht.
    pub fn red(
        &mut self,
        project: &str,
        sha: &str,
        checks: &[CiCheck],
        failures: &[FailedCheck],
        now: i64,
    ) {
        let run = self.run(project, sha);
        let before = run.clone();
        if run.failed.is_empty() {
            run.red_since = now;
        }
        if run.restarted.is_none() {
            for seen in seen(checks, failures) {
                match run.failed.iter_mut().find(|s| s.name == seen.name) {
                    Some(known) => *known = seen,
                    None => run.failed.push(seen),
                }
            }
        }
        if *run != before {
            self.save();
        }
    }

    /// Entscheidet bei roter CI. `may_restart` sagt, ob ein Neustart hier geht
    /// und nichts ausliefern kann ([`safe_to_restart`]).
    pub fn next(
        &mut self,
        project: &str,
        sha: &str,
        checks: &[CiCheck],
        failures: &[FailedCheck],
        may_restart: bool,
        now: i64,
    ) -> Next {
        self.red(project, sha, checks, failures, now);
        let pending = checks.iter().any(|c| c.state == CiState::Pending);
        let run = self.run(project, sha);
        let Some(at) = run.restarted else {
            return if !may_restart {
                Next::Repair
            } else if pending && now - run.red_since < FINISH {
                Next::Wait(
                    "Andere Prüfungen laufen noch. Danach startet DEVwerft die roten einmal neu.",
                )
            } else {
                // Schon jetzt festhalten: Zwei Blicke zugleich oder ein Absturz
                // dürfen keinen zweiten Neustart auslösen.
                run.restarted = Some(now);
                self.save();
                Next::Restart
            };
        };
        let now_red = seen(checks, failures);
        let running = run.failed.iter().any(|old| {
            let mut same = checks.iter().filter(|c| label(c) == old.name).peekable();
            match same.peek() {
                Some(_) => same.any(|c| c.state == CiState::Pending),
                // Manche Dienste nennen eine neue Prüfung anders.
                None => pending,
            }
        });
        const WAITING: &str = "DEVwerft hat die roten Prüfungen einmal neu gestartet. Werden sie \
                               grün, war es Zufall. Bleiben sie rot, beginnt die Reparatur.";
        if running {
            if !run.running {
                run.running = true;
                self.save();
            }
            return Next::Wait(WAITING);
        }
        let fresh = now_red
            .iter()
            .any(|new| !run.failed.iter().any(|old| old.id == new.id));
        if !(run.running || run.refused || fresh) && now - at < GRACE {
            return Next::Wait(WAITING);
        }
        // Das zweite Ergebnis steht. Was jetzt grün ist, war Zufall.
        let passed: Vec<Seen> = run
            .failed
            .iter()
            .filter(|old| {
                let mut same = checks.iter().filter(|c| label(c) == old.name).peekable();
                same.peek().is_some() && same.all(|c| c.state == CiState::Success)
            })
            .cloned()
            .collect();
        if !(run.running || run.refused) || run.failed != now_red {
            run.failed = now_red;
            if fresh || run.running {
                run.running = true;
            } else {
                run.refused = true;
            }
            if !passed.is_empty() {
                self.remember(project, passed, now);
            }
            self.save();
        }
        Next::Repair
    }

    /// Die Prüfungen laufen (wieder), nichts ist rot.
    pub fn running(&mut self, project: &str, sha: &str) {
        let run = self.run(project, sha);
        if run.restarted.is_some() && !run.running {
            run.running = true;
            self.save();
        }
    }

    /// Alles grün. War derselbe Stand vorher rot, war es Zufall.
    pub fn green(&mut self, project: &str, sha: &str, now: i64) {
        let known = self
            .projects
            .get(project)
            .is_some_and(|p| p.runs.iter().any(|r| r.sha == sha && !r.failed.is_empty()));
        if known {
            let failed = std::mem::take(&mut self.run(project, sha).failed);
            self.remember(project, failed, now);
            self.save();
        }
    }

    /// Die roten Prüfungen wurden von Hand neu gestartet.
    pub fn restarted(&mut self, project: &str, sha: &str, now: i64) {
        let run = self.run(project, sha);
        run.restarted = Some(now);
        run.running = false;
        run.refused = false;
        self.save();
    }

    /// Der Dienst hat den Neustart nicht angenommen: nicht länger warten.
    pub fn refused(&mut self, project: &str, sha: &str) {
        self.run(project, sha).refused = true;
        self.save();
    }

    /// War dieser Stand nach einem Neustart wieder rot?
    pub fn failed_twice(&self, project: &str, sha: &str) -> bool {
        self.projects.get(project).is_some_and(|p| {
            p.runs
                .iter()
                .any(|r| r.sha == sha && r.restarted.is_some() && !r.refused && r.running)
        })
    }

    fn remember(&mut self, project: &str, passed: Vec<Seen>, now: i64) {
        // Derselbe Test kann in mehreren Prüfungen scheitern (Linux, Windows).
        // Das zählt nur einmal.
        let mut found: Vec<Shaky> = Vec::new();
        for check in passed {
            let names = if check.tests.is_empty() || check.tests.len() > MAX_TESTS {
                vec![check.name.clone()]
            } else {
                check.tests
            };
            for name in names {
                if !found.iter().any(|f| f.name == name) {
                    found.push(Shaky {
                        name,
                        check: check.name.clone(),
                        times: 1,
                        last: now,
                        excerpt: check.excerpt.clone(),
                    });
                }
            }
        }
        let shaky = &mut self.projects.entry(project.to_string()).or_default().shaky;
        shaky.retain(|s| now - s.last < FORGET);
        for new in found {
            match shaky.iter_mut().find(|s| s.name == new.name) {
                Some(known) => {
                    *known = Shaky {
                        times: known.times + 1,
                        excerpt: new.excerpt.or(known.excerpt.take()),
                        ..new
                    }
                }
                None => shaky.push(new),
            }
        }
        shaky.sort_by(|a, b| b.times.cmp(&a.times).then(b.last.cmp(&a.last)));
        shaky.truncate(MAX_SHAKY);
    }

    /// Wackelige Tests eines Projekts, die häufigsten zuerst.
    pub fn shaky(&self, project: &str) -> Vec<Shaky> {
        self.projects
            .get(project)
            .map(|p| p.shaky.clone())
            .unwrap_or_default()
    }

    /// Repariert oder vom Menschen ausgeblendet: Das Zählen beginnt von vorn.
    pub fn forget(&mut self, project: &str, name: &str) {
        if let Some(project) = self.projects.get_mut(project) {
            project.shaky.retain(|s| s.name != name);
            self.save();
        }
    }
}

fn label(check: &CiCheck) -> String {
    clean_line(Source::CiLog, &check.name).text
}

fn seen(checks: &[CiCheck], failures: &[FailedCheck]) -> Vec<Seen> {
    let red: Vec<&CiCheck> = checks
        .iter()
        .filter(|c| c.state == CiState::Failure)
        .collect();
    failures
        .iter()
        .enumerate()
        .map(|(i, failure)| {
            let log = red.get(i).and_then(|c| c.log.as_deref());
            Seen {
                name: failure.name.clone(),
                id: format!(
                    "{} {}",
                    log.unwrap_or_default(),
                    failure.url.as_deref().unwrap_or_default()
                ),
                tests: failure
                    .excerpt
                    .as_deref()
                    .map(failed_tests)
                    .unwrap_or_default(),
                excerpt: failure.excerpt.as_deref().map(|text| {
                    let skip = text.chars().count().saturating_sub(MAX_EXCERPT);
                    text.chars().skip(skip).collect()
                }),
            }
        })
        .collect()
}

static TEST: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // cargo test
        r"^test (\S+)(?: - should panic)? \.\.\. FAILED$",
        // cargo nextest
        r"^\s*(?:TRY \d+ )?FAIL \[[^\]]*\]\s+(?:\([^)]*\)\s+)?(\S.*)$",
        // pytest
        r"^(?:FAILED|ERROR) (\S+::.+?)(?: - .*)?$",
        // go test
        r"^\s*--- FAIL: (\S+) \(",
        // Vitest: „FAIL  datei.test.ts > Gruppe > Test“
        r"^\s*FAIL\s+(.+? > .+)$",
        // Jest: „● Gruppe › Test“
        r"^\s*● (.+ › .+)$",
        // TAP
        r"^\s*not ok \d+ -? ?(.+?)(?: # .*)?$",
        // node --test, Mocha, Playwright
        r"^\s*✖ (.+?)(?: \(\d[\d.]*\s?m?s\))?$",
    ]
    .iter()
    .map(|pattern| Regex::new(pattern).expect("regex"))
    .collect()
});

/// Namen der gescheiterten Tests in einem Protokollauszug, soweit das
/// Testprogramm bekannt ist.
pub fn failed_tests(excerpt: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in excerpt.lines() {
        let Some(found) = TEST.iter().find_map(|r| r.captures(line)) else {
            continue;
        };
        let name: String = found[1].trim().chars().take(MAX_NAME).collect();
        // Überschrift der Zusammenfassung von node --test.
        if name != "failing tests:" && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

static DELIVERY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)deploy|release|publish|rollout|upload|ship\b|\bpages\b|auslief|veröffentlich")
        .expect("regex")
});

/// Darf der Wächter hier von selbst neu starten? Nicht, wenn dabei etwas
/// ausgeliefert werden könnte, und nicht für einen überholten Stand, sonst
/// stünde danach eine alte Fassung im Netz.
pub fn safe_to_restart(
    scope: Option<RerunScope>,
    checks: &[CiCheck],
    default_branch: bool,
    outdated: bool,
) -> bool {
    let delivers = |only_red: bool| {
        checks
            .iter()
            .filter(|c| !only_red || c.state == CiState::Failure)
            .any(|c| DELIVERY.is_match(&c.name))
    };
    !outdated
        && match scope {
            None => false,
            Some(RerunScope::Failed) => !delivers(true),
            Some(RerunScope::Whole) => !delivers(false),
            Some(RerunScope::Unseen) => !default_branch && !delivers(false),
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_gescheiterte_tests() {
        let log = "test flow::laeuft ... ok\ntest flow::wartet ... FAILED\n\
                   test flow::wartet ... FAILED\n\
                   FAILED tests/test_a.py::test_x[1] - assert 1 == 2\n\
                   --- FAIL: TestPort (0.01s)\n\
                   \u{20}FAIL  src/a.test.ts > Suche > findet alles\n\
                   \u{20} ● Suche › findet nichts\n\
                   not ok 13 - Löschen: Escape bricht ab # time=3ms\n\
                   ✖ Kernwege (12.5ms)\n✖ failing tests:\n\
                   \u{20}       FAIL [   0.005s] kern::flow haelt_an\n\
                   error: test failed, to rerun pass `--lib`\nFAIL src/b.test.ts";
        assert_eq!(
            failed_tests(log),
            [
                "flow::wartet",
                "tests/test_a.py::test_x[1]",
                "TestPort",
                "src/a.test.ts > Suche > findet alles",
                "Suche › findet nichts",
                "Löschen: Escape bricht ab",
                "Kernwege",
                "kern::flow haelt_an",
            ]
        );
        assert!(failed_tests("error[E0308]: mismatched types").is_empty());
    }
}
