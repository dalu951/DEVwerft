//! Was der Posteingang sich merkt: Fertiges, Schlummerndes, Erledigtes und
//! welche Einträge schon gemeldet sind.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::week::{Span, Week};
use super::{Item, Kind, Reason};
use crate::storage::{with_path_lock, write_atomic};

const DAY: i64 = 24 * 60 * 60;
/// So lange bleibt gemerkt, was nicht mehr auftaucht. Ein Dienst, der kurz
/// nicht antwortet, führt so nicht zu einer zweiten Mitteilung.
const REMEMBER: i64 = 30 * DAY;
/// Mehr Fertiges hebt der Posteingang nicht auf, das Älteste fällt weg.
const MAX_DONE: usize = 100;
/// So lange hat der Mensch am Rechner Zeit, bevor das Handy sich meldet.
const PUSH_AFTER: i64 = 60;
/// Abstand zwischen zwei Hinweisen aufs Handy.
const PUSH_GAP: i64 = 5 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Mitteilungen auf dem Rechner.
    pub desktop: bool,
    pub push: PushSettings,
    /// Wochenüberblick zeigen (ADR-0147).
    pub week: bool,
    /// Auf wiederholte Aufträge achten und Automationen vorschlagen (ADR-0159).
    pub repeats: bool,
    /// Sprache der Oberfläche (`de` oder `en`) für die Mitteilungen.
    pub language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            desktop: true,
            push: PushSettings::default(),
            week: true,
            repeats: true,
            language: "de".into(),
        }
    }
}

/// Hinweis aufs Handy, von Haus aus aus.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PushSettings {
    pub enabled: bool,
    pub address: String,
}

/// Ein schlummernder Eintrag.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Later {
    #[serde(flatten)]
    pub item: Item,
    pub until: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct View {
    pub open: Vec<Item>,
    pub later: Vec<Later>,
    /// Der Wochenüberblick, bis der Mensch ihn gelesen hat.
    pub week: Option<Week>,
}

/// Was zu einem Eintrag gemerkt ist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Mark {
    first: i64,
    /// Zuletzt gesehen, auf den Tag genau.
    last: i64,
    /// Ab hier zählt die Wartezeit bis zum Hinweis aufs Handy.
    alert_from: i64,
    notified: bool,
    pushed: bool,
    snoozed_until: Option<i64>,
    dismissed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub settings: Settings,
    /// Fertiges, bis der Mensch es gesehen hat.
    done: Vec<Item>,
    marks: BTreeMap<String, Mark>,
    week: Option<Week>,
    /// Montag der Woche, deren Überblick der Mensch gelesen hat.
    read_week: Option<NaiveDate>,
    last_push: i64,
    /// Warum der letzte Hinweis aufs Handy scheiterte.
    pub push_error: Option<String>,
}

impl State {
    /// Etwas ist fertig. Dieselbe Sache ein zweites Mal zählt als neu.
    pub fn finished(&mut self, item: Item) {
        self.forget(&item.id);
        self.done.push(item);
        let excess = self.done.len().saturating_sub(MAX_DONE);
        self.done.drain(..excess);
    }

    /// Der Eintrag ist überholt, etwa weil die Sitzung weitergeht.
    pub fn forget(&mut self, id: &str) {
        self.done.retain(|i| i.id != id);
        self.marks.remove(id);
    }

    /// Arbeit an einer Nutzungsgrenze, die der Mensch noch nicht abgehakt hat.
    pub fn limited(&self) -> impl Iterator<Item = &Item> {
        self.done.iter().filter(|i| {
            i.reason == Reason::LimitReached
                && self.marks.get(&i.id).is_none_or(|mark| !mark.dismissed)
        })
    }

    /// Führt zusammen, was gerade offen ist, mit dem, was gemerkt ist. Jede
    /// Kennung kommt höchstens einmal vor.
    pub fn view(&mut self, found: Vec<Item>, now: i64) -> View {
        let mut view = View::default();
        let mut seen = HashSet::new();
        for mut item in found.into_iter().chain(self.done.iter().cloned()) {
            if !seen.insert(item.id.clone()) {
                continue;
            }
            let mark = self.marks.entry(item.id.clone()).or_insert_with(|| Mark {
                first: item.at.min(now),
                alert_from: now,
                ..Mark::default()
            });
            if now - mark.last >= DAY {
                mark.last = now;
            }
            if mark.snoozed_until.is_some_and(|until| until <= now) {
                // Ausgeschlafen: wieder da und wieder eine Mitteilung wert.
                mark.snoozed_until = None;
                mark.notified = false;
                mark.pushed = false;
                mark.alert_from = now;
            }
            if mark.dismissed {
                continue;
            }
            item.at = mark.first;
            match mark.snoozed_until {
                Some(until) => view.later.push(Later { item, until }),
                None => view.open.push(item),
            }
        }
        self.marks
            .retain(|id, mark| seen.contains(id) || now - mark.last < REMEMBER);
        view.open
            .sort_by_key(|i| (!i.kind.blocks(), std::cmp::Reverse(i.at), i.kind));
        view.later.sort_by_key(|l| l.until);
        view
    }

    /// Braucht es einen neuen Überblick über die Woche `span`?
    pub fn wants_week(&self, span: &Span, now: i64) -> bool {
        self.settings.week
            && self.read_week != Some(span.monday)
            && self.week.as_ref().is_none_or(|w| w.stale(span, now))
    }

    pub fn keep_week(&mut self, week: Week) {
        self.week = Some(week);
    }

    /// Der Überblick, solange er gilt und noch nicht gelesen ist. Er zählt nicht
    /// zu dem, was wartet, und löst keine Mitteilung aus.
    pub fn week(&self, span: &Span, projects: &[(PathBuf, String)]) -> Option<Week> {
        if !self.settings.week || self.read_week == Some(span.monday) {
            return None;
        }
        let mut week = self
            .week
            .clone()
            .filter(|w| w.span.monday == span.monday && w.worth_showing())?;
        week.refit(projects);
        Some(week)
    }

    pub fn read_week(&mut self, monday: NaiveDate) {
        self.read_week = Some(monday);
        self.week = None;
    }

    /// Schlummern bis `until`, `None` weckt sofort.
    pub fn snooze(&mut self, id: &str, until: Option<i64>, now: i64) {
        if let Some(mark) = self.marks.get_mut(id) {
            mark.snoozed_until = until.filter(|u| *u > now);
        }
    }

    /// Abhaken. Wo Arbeit stillsteht, geht das nicht.
    pub fn dismiss(&mut self, item: &Item) -> Result<(), String> {
        if item.kind.blocks() {
            return Err("Hier wartet Arbeit auf dich. Antworte oder verschiebe es.".into());
        }
        if item.kind == Kind::Done {
            self.forget(&item.id);
        } else if let Some(mark) = self.marks.get_mut(&item.id) {
            mark.dismissed = true;
        }
        Ok(())
    }

    /// Was noch keine Mitteilung hatte. `watching`: Der Mensch hat das Fenster
    /// vor sich und sieht es dort.
    pub fn announce(&mut self, open: &[Item], watching: bool) -> Vec<Item> {
        let mut fresh = Vec::new();
        for item in open.iter().filter(|i| i.kind.announces()) {
            if let Some(mark) = self.marks.get_mut(&item.id)
                && !std::mem::replace(&mut mark.notified, true)
            {
                fresh.push(item.clone());
            }
        }
        if watching || !self.settings.desktop {
            fresh.clear();
        }
        fresh
    }

    /// Ist ein Hinweis aufs Handy fällig? Mehreres wird zu einem Hinweis.
    pub fn push_due(&mut self, open: &[Item], now: i64) -> bool {
        let push = &self.settings.push;
        if !push.enabled || push.address.is_empty() {
            // Beim Einschalten soll nichts Altes nachkommen.
            self.mark_pushed(open);
            return false;
        }
        now - self.last_push >= PUSH_GAP
            && open.iter().filter(|i| i.kind.announces()).any(|i| {
                self.marks
                    .get(&i.id)
                    .is_some_and(|m| !m.pushed && now - m.alert_from >= PUSH_AFTER)
            })
    }

    /// Ergebnis des Hinweises. Nach einem Fehler folgt später ein neuer Versuch.
    pub fn push_result(&mut self, open: &[Item], result: Result<(), String>, now: i64) {
        self.last_push = now;
        match result {
            Ok(()) => {
                self.push_error = None;
                self.mark_pushed(open);
            }
            Err(err) => self.push_error = Some(err),
        }
    }

    fn mark_pushed(&mut self, open: &[Item]) {
        for item in open {
            if let Some(mark) = self.marks.get_mut(&item.id) {
                mark.pushed = true;
            }
        }
    }
}

/// Ablage in einer Datei im Datenordner der App.
pub struct InboxStore {
    file: PathBuf,
}

impl InboxStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn load(&self) -> Result<State, String> {
        crate::damaged::read(&self.file)
            .map_err(|e| format!("Der Posteingang ist nicht lesbar: {e}"))
    }

    pub fn settings(&self) -> Result<Settings, String> {
        Ok(self.load()?.settings)
    }

    /// Ändert den Stand und schreibt nur, wenn sich etwas geändert hat.
    pub fn update<T>(&self, work: impl FnOnce(&mut State) -> T) -> Result<T, String> {
        with_path_lock(&self.file, || {
            let before = self.load()?;
            let mut state = before.clone();
            let out = work(&mut state);
            if state != before {
                let text = serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?;
                write_atomic(&self.file, &text)
                    .map_err(|e| format!("Der Posteingang wurde nicht gespeichert: {e}"))?;
            }
            Ok(out)
        })
    }
}
