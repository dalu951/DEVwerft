//! Wann der Wächter selbst reparieren darf. Er greift nur ein, wenn niemand
//! sonst im Projekt arbeitet, repariert jeden Stand höchstens einmal und gibt
//! nach wenigen Versuchen in Folge auf, damit keine Schleife aus roten Commits
//! entsteht.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Versuche je Branch, bis wieder grüne CI kommt.
pub const MAX_ATTEMPTS: u32 = 2;

/// Branches, die ohne Angabe des Dienstes als Hauptbranch gelten.
const DEFAULT_NAMES: [&str; 4] = ["main", "master", "trunk", "develop"];

/// Wohin die Reparatur kommt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FixTarget {
    /// Feature-Branch: Commit obendrauf, der offene Pull Request bekommt ihn mit.
    SameBranch { branch: String },
    /// Hauptbranch: nie direkt pushen, sondern Reparatur-Branch mit Pull Request.
    NewBranch { branch: String, base: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Verdict {
    Fix {
        target: FixTarget,
    },
    /// Der Wächter repariert nicht selbst; der Grund steht für den Menschen da.
    Hold {
        reason: String,
    },
}

/// Lage eines Projekts, wenn seine CI rot ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixContext<'a> {
    /// Schlüssel des Projekts (Pfad).
    pub project: &'a str,
    pub branch: Option<&'a str>,
    pub sha: &'a str,
    /// Hauptbranch laut Remote, falls bekannt.
    pub default_branch: Option<&'a str>,
    /// Keine ungespeicherten Änderungen.
    pub clean: bool,
    /// Ein anderer Agent arbeitet gerade im Projekt.
    pub agent_busy: bool,
    /// Vom Menschen angestoßen: Die Grenze der Versuche gilt dann nicht.
    pub manual: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    attempts: u32,
    /// Stände, für die schon eine Reparatur lief.
    tried: Vec<String>,
}

/// Merkt sich Versuche je Projekt und Branch (`ci-wächter.json` im
/// Konfigordner der App).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixLedger {
    #[serde(default)]
    entries: BTreeMap<String, Entry>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

/// Ob das der Hauptbranch ist. `default` ist der laut Remote, falls bekannt.
pub fn is_default(branch: &str, default: Option<&str>) -> bool {
    match default {
        Some(default) => default == branch,
        None => DEFAULT_NAMES.contains(&branch),
    }
}

fn key(project: &str, branch: &str) -> String {
    format!("{project}#{branch}")
}

impl FixLedger {
    /// Lädt die Liste. Lässt sich die Datei gar nicht lesen, bleibt sie, wie
    /// sie ist, und gezählt wird nur bis zum Neustart.
    pub fn load(file: &Path) -> Self {
        match crate::damaged::read::<Self>(file) {
            Ok(ledger) => Self {
                file: Some(file.to_path_buf()),
                ..ledger
            },
            Err(err) => {
                crate::diagnostics::fault("Reparaturversuche nicht lesbar", err);
                Self::default()
            }
        }
    }

    fn save(&self) {
        if let Some(file) = &self.file
            && let Ok(text) = serde_json::to_string_pretty(self)
        {
            let _ = crate::storage::write_atomic(file, text.as_bytes());
        }
    }

    pub fn attempts(&self, project: &str, branch: &str) -> u32 {
        self.entries
            .get(&key(project, branch))
            .map_or(0, |e| e.attempts)
    }

    pub fn tried(&self, project: &str, branch: &str, sha: &str) -> bool {
        self.entries
            .get(&key(project, branch))
            .is_some_and(|e| e.tried.iter().any(|t| t == sha))
    }

    /// Ein Reparaturversuch für diesen Stand beginnt.
    pub fn record(&mut self, project: &str, branch: &str, sha: &str) {
        let entry = self.entries.entry(key(project, branch)).or_default();
        entry.attempts += 1;
        if !entry.tried.iter().any(|t| t == sha) {
            entry.tried.push(sha.to_string());
        }
        // Alte Stände braucht niemand mehr.
        let excess = entry.tried.len().saturating_sub(20);
        entry.tried.drain(..excess);
        self.save();
    }

    /// CI ist wieder grün: Der Branch fängt von vorn an.
    pub fn reset(&mut self, project: &str, branch: &str) {
        if self.entries.remove(&key(project, branch)).is_some() {
            self.save();
        }
    }

    /// Entscheidet, ob und wohin repariert wird.
    pub fn decide(&self, ctx: &FixContext) -> Verdict {
        let hold = |reason: &str| Verdict::Hold {
            reason: reason.to_string(),
        };
        let Some(branch) = ctx.branch else {
            return hold("Es ist kein Branch ausgecheckt.");
        };
        if ctx.agent_busy {
            return hold("Ein Agent arbeitet gerade in diesem Projekt.");
        }
        if !ctx.clean {
            return hold("Im Projekt gibt es ungespeicherte Änderungen.");
        }
        if !ctx.manual {
            if self.tried(ctx.project, branch, ctx.sha) {
                return hold("Für diesen Stand lief schon eine Reparatur.");
            }
            if self.attempts(ctx.project, branch) >= MAX_ATTEMPTS {
                return Verdict::Hold {
                    reason: format!(
                        "Nach {MAX_ATTEMPTS} Versuchen repariert der Wächter hier nicht mehr selbst."
                    ),
                };
            }
        }
        let target = if is_default(branch, ctx.default_branch) {
            let short: String = ctx.sha.chars().take(7).collect();
            FixTarget::NewBranch {
                branch: format!("devwerft/ci-reparatur-{short}"),
                base: branch.to_string(),
            }
        } else {
            FixTarget::SameBranch {
                branch: branch.to_string(),
            }
        };
        Verdict::Fix { target }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(branch: &str) -> FixContext<'_> {
        FixContext {
            project: "/p",
            branch: Some(branch),
            sha: "abcdef1234",
            default_branch: None,
            clean: true,
            agent_busy: false,
            manual: false,
        }
    }

    #[test]
    fn feature_branch_wird_direkt_repariert() {
        let ledger = FixLedger::default();
        assert_eq!(
            ledger.decide(&ctx("feature/x")),
            Verdict::Fix {
                target: FixTarget::SameBranch {
                    branch: "feature/x".into()
                }
            }
        );
    }

    #[test]
    fn hauptbranch_bekommt_eigenen_branch() {
        let ledger = FixLedger::default();
        let Verdict::Fix {
            target: FixTarget::NewBranch { branch, base },
        } = ledger.decide(&ctx("main"))
        else {
            panic!("erwartet NewBranch");
        };
        assert_eq!(branch, "devwerft/ci-reparatur-abcdef1");
        assert_eq!(base, "main");
        // Der Dienst kennt einen anderen Hauptbranch.
        let mut c = ctx("main");
        c.default_branch = Some("release");
        assert!(matches!(
            ledger.decide(&c),
            Verdict::Fix {
                target: FixTarget::SameBranch { .. }
            }
        ));
    }

    #[test]
    fn wartet_auf_menschen_und_andere_agenten() {
        let ledger = FixLedger::default();
        let mut c = ctx("x");
        c.clean = false;
        assert!(matches!(ledger.decide(&c), Verdict::Hold { .. }));
        let mut c = ctx("x");
        c.agent_busy = true;
        c.manual = true;
        assert!(matches!(ledger.decide(&c), Verdict::Hold { .. }));
        let mut c = ctx("x");
        c.branch = None;
        assert!(matches!(ledger.decide(&c), Verdict::Hold { .. }));
    }

    #[test]
    fn jeder_stand_einmal_und_hoechstens_zwei_versuche() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ledger.json");
        let mut ledger = FixLedger::load(&file);
        ledger.record("/p", "x", "abcdef1234");
        assert!(matches!(ledger.decide(&ctx("x")), Verdict::Hold { .. }));
        let mut c = ctx("x");
        c.sha = "1111111111";
        assert!(matches!(ledger.decide(&c), Verdict::Fix { .. }));
        ledger.record("/p", "x", "1111111111");
        c.sha = "2222222222";
        let Verdict::Hold { reason } = ledger.decide(&c) else {
            panic!("Grenze erreicht");
        };
        assert!(reason.contains("2 Versuchen"));
        // Von Hand geht es trotzdem.
        c.manual = true;
        assert!(matches!(ledger.decide(&c), Verdict::Fix { .. }));

        // Überlebt einen Neustart, grüne CI setzt zurück.
        let mut again = FixLedger::load(&file);
        assert_eq!(again.attempts("/p", "x"), 2);
        again.reset("/p", "x");
        assert_eq!(FixLedger::load(&file).attempts("/p", "x"), 0);
    }
}
