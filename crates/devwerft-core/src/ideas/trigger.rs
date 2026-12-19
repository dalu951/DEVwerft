//! Wann der Ideen-Agent von sich aus loslegt.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::book::IdeaBook;

/// Was einen Lauf auslöst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Der Nutzer hat „Jetzt Ideen suchen“ gedrückt.
    Manual,
    /// Ein Agent (Sitzung, Feature-Ablauf, paralleler Agent) ist fertig.
    AfterStep,
    /// Auf dem Hauptbranch ist etwas Neues angekommen.
    Merge,
    /// Der regelmäßige Blick aufs Projekt.
    Interval,
}

impl Trigger {
    pub fn label(self) -> &'static str {
        match self {
            Trigger::Manual => "auf Wunsch",
            Trigger::AfterStep => "nach einem abgeschlossenen Arbeitsschritt",
            Trigger::Merge => "nach neuen Änderungen auf dem Hauptbranch",
            Trigger::Interval => "beim regelmäßigen Blick aufs Projekt",
        }
    }
}

/// Einstellungen für alle Projekte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdeaSettings {
    /// Sucht der Agent überhaupt von sich aus?
    pub enabled: bool,
    pub after_steps: bool,
    pub on_merge: bool,
    /// Abstand für den regelmäßigen Blick in Stunden; 0 schaltet ihn ab.
    pub interval_hours: u32,
    /// Mindestabstand zwischen zwei automatischen Läufen in Minuten.
    pub cooldown_minutes: u32,
    /// Liegen schon so viele offene Ideen, sucht der Agent nicht von sich aus weiter.
    pub max_open: usize,
    /// Welcher Agent sucht; `None`: der erste installierte, der nur lesend arbeiten kann.
    pub harness: Option<crate::harness::HarnessKind>,
}

impl Default for IdeaSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            after_steps: true,
            on_merge: true,
            interval_hours: 24,
            cooldown_minutes: 30,
            max_open: 12,
            harness: None,
        }
    }
}

/// Soll jetzt gesucht werden? `now` in Sekunden seit 1970 (UTC).
pub fn due(settings: &IdeaSettings, book: &IdeaBook, trigger: Trigger, now: i64) -> bool {
    if trigger == Trigger::Manual {
        return true;
    }
    if !settings.enabled || book.open_count() >= settings.max_open {
        return false;
    }
    let since = book.last_run.map(|t| now - t);
    let cooled = since.is_none_or(|s| s >= i64::from(settings.cooldown_minutes) * 60);
    match trigger {
        Trigger::Manual => true,
        Trigger::AfterStep => settings.after_steps && cooled,
        Trigger::Merge => settings.on_merge && cooled,
        Trigger::Interval => {
            settings.interval_hours > 0
                && since.is_none_or(|s| s >= i64::from(settings.interval_hours) * 3600)
        }
    }
}

/// Fingerabdruck des Hauptbranchs: lokale und entfernte Spitze. Ändert er
/// sich, ist etwas gemergt oder geholt worden. `None` ohne Git oder Branch.
pub fn branch_signature(repo: &Path) -> Option<String> {
    let git = git2::Repository::open(repo).ok()?;
    let branch = crate::git::Repo::open(repo).ok()?.default_branch()?;
    let tip = |name: &str| {
        git.refname_to_id(name)
            .map(|oid| oid.to_string())
            .unwrap_or_default()
    };
    let local = tip(&format!("refs/heads/{branch}"));
    let remote = tip(&format!("refs/remotes/origin/{branch}"));
    if local.is_empty() && remote.is_empty() {
        return None;
    }
    Some(format!("{branch}:{local}:{remote}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::book::{Effort, IdeaKind, Proposal};

    fn book_with(last_run: Option<i64>, open: usize) -> IdeaBook {
        let mut book = IdeaBook {
            last_run,
            ..IdeaBook::default()
        };
        let proposals = (0..open)
            .map(|i| Proposal {
                kind: IdeaKind::NextStep,
                title: format!("Schritt{i} Thema{i}"),
                detail: String::new(),
                why: String::new(),
                effort: Effort::Small,
                phase: None,
                acceptance: vec![],
            })
            .collect();
        book.add(proposals, Trigger::Manual, 0);
        book
    }

    #[test]
    fn wartet_die_ruhezeit_ab() {
        let s = IdeaSettings::default();
        let now = 10_000;
        assert!(due(&s, &book_with(None, 0), Trigger::AfterStep, now));
        assert!(!due(
            &s,
            &book_with(Some(now - 60), 0),
            Trigger::AfterStep,
            now
        ));
        assert!(due(
            &s,
            &book_with(Some(now - 31 * 60), 0),
            Trigger::Merge,
            now
        ));
        // Auf Wunsch immer.
        assert!(due(&s, &book_with(Some(now), 0), Trigger::Manual, now));
    }

    #[test]
    fn regelmaessig_nach_abstand() {
        let s = IdeaSettings::default();
        let now = 200_000;
        assert!(!due(
            &s,
            &book_with(Some(now - 3600), 0),
            Trigger::Interval,
            now
        ));
        assert!(due(
            &s,
            &book_with(Some(now - 25 * 3600), 0),
            Trigger::Interval,
            now
        ));
        let off = IdeaSettings {
            interval_hours: 0,
            ..s
        };
        assert!(!due(&off, &book_with(None, 0), Trigger::Interval, now));
    }

    #[test]
    fn schalter_und_obergrenze() {
        let now = 100_000;
        let off = IdeaSettings {
            enabled: false,
            ..IdeaSettings::default()
        };
        assert!(!due(&off, &book_with(None, 0), Trigger::AfterStep, now));
        assert!(due(&off, &book_with(None, 0), Trigger::Manual, now));
        let few = IdeaSettings {
            max_open: 2,
            ..IdeaSettings::default()
        };
        assert!(!due(&few, &book_with(None, 2), Trigger::Interval, now));
        let no_steps = IdeaSettings {
            after_steps: false,
            on_merge: false,
            ..IdeaSettings::default()
        };
        assert!(!due(
            &no_steps,
            &book_with(None, 0),
            Trigger::AfterStep,
            now
        ));
        assert!(!due(&no_steps, &book_with(None, 0), Trigger::Merge, now));
    }

    #[test]
    fn fingerabdruck_folgt_dem_hauptbranch() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(branch_signature(dir.path()), None);
        let repo = crate::git::Repo::init(dir.path()).unwrap();
        repo.set_identity("T", "t@example.org").unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        repo.commit("erster").unwrap();
        let first = branch_signature(dir.path()).expect("Signatur");
        std::fs::write(dir.path().join("a.txt"), "b").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        repo.commit("zweiter").unwrap();
        let second = branch_signature(dir.path()).unwrap();
        assert_ne!(first, second);
    }
}
