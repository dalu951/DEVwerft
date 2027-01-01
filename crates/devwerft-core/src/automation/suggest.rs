//! Automationen aus Wiederholungen (ADR-0159): Wer an mehreren Tagen denselben
//! Auftrag tippt, bekommt höchstens einmal in der Woche eine Automation dafür
//! vorgeschlagen, mit ausgefülltem Formular.
//!
//! Verglichen werden nur Wörter, auf diesem Rechner und ohne Agenten.
//! [`similar`] entscheidet, ob zwei Aufträge dasselbe meinen, [`rhythm`] liest
//! aus den Zeiten einen Zeitplan ab, [`Suggestions`] merkt sich, was angeboten
//! und was abgelehnt ist. Den Wortlaut speichert es nicht, der steht im Verlauf.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

use super::{Automation, AutomationError, MAX_TASK, Moment, Monthly, Times, Trigger};
use crate::harness::HarnessKind;
use crate::history::{Archive, ItemRef, PRODUCT_RUN, Summary};
use crate::storage::{with_path_lock, write_atomic};

const DAY: i64 = 24 * 60 * 60;
/// An so vielen Tagen muss derselbe Auftrag gekommen sein.
pub const MIN_DAYS: usize = 3;
/// Älteres sagt nichts mehr über heute. Reicht für drei Monatsberichte.
const WINDOW: i64 = 100 * DAY;
const WEEK: i64 = 7 * DAY;
/// So lange liegt ein Vorschlag da. Danach gilt er als abgelehnt.
const PATIENCE: i64 = 28 * DAY;
/// Mehr Aufträge je Projekt vergleicht niemand in Ruhe.
const MAX_ORDERS: usize = 1000;
/// Auf so viele Einträge im Verlauf stützt sich ein Vorschlag höchstens.
const MAX_BASIS: usize = 20;
const MAX_SETTLED: usize = 200;

/// Ein Auftrag aus dem Verlauf, mit dem der Mensch eine Arbeit begann.
#[derive(Debug, Clone)]
pub struct Order {
    pub item: ItemRef,
    pub project: PathBuf,
    pub harness: HarnessKind,
    pub at: Moment,
    pub text: String,
}

/// Was die Oberfläche zeigt und ins Formular übernimmt.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    pub id: String,
    pub project: PathBuf,
    /// Der Auftrag im Wortlaut des letzten Mals.
    pub task: String,
    pub trigger: Trigger,
    pub harness: HarnessKind,
    /// An so vielen verschiedenen Tagen kam er.
    pub days: usize,
    /// Seit wann der Vorschlag da ist (Unix-Sekunden).
    pub at: i64,
}

// --- Aufträge vergleichen -------------------------------------------------

/// Wörter, die am Auftrag nichts ändern.
const FILLERS: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "eines",
    "und", "oder", "im", "in", "am", "an", "auf", "aus", "bei", "beim", "fur", "furs", "mit",
    "nach", "seit", "uber", "um", "von", "vom", "vor", "zu", "zum", "zur", "ich", "du", "wir",
    "mir", "mich", "uns", "dir", "es", "sie", "ist", "sind", "was", "welche", "ob", "dass", "wie",
    "bitte", "mal", "kurz", "schnell", "noch", "wieder", "nochmal", "jetzt", "heute", "gerade",
    "dann", "so", "hier", "dieser", "diese", "dieses", "diesen", "diesem", "alle", "allen", "mein",
    "meine", "meinen", "unser", "unsere", "kannst", "konntest", "wurdest", "hallo", "hi", "hey",
    "danke", "projekt", "zusammen", "mach", "mache", "weiter", "los", "ok", "ja", "the", "and",
    "or", "of", "on", "at", "for", "from", "with", "to", "by", "since", "about", "you", "we", "me",
    "my", "our", "us", "it", "is", "are", "what", "which", "that", "this", "these", "please",
    "can", "could", "would", "again", "now", "today", "quickly", "just", "then", "all", "hello",
    "thanks", "project", "continue", "go", "ahead", "yes", "up",
];
/// Kommt eines davon nur einmal vor, meinen beide Aufträge Verschiedenes.
const TURNING: &[&str] = &[
    "nicht", "kein", "ohne", "nie", "statt", "not", "no", "don", "dont", "without", "never",
    "instead", "except", "ausser",
];
/// Allein sagen sie nicht, was zu tun ist: „Behebe den Fehler“ ist jedes Mal
/// ein anderer.
const VAGUE: &[&str] = &[
    "beheb", "reparier", "fix", "fehler", "bug", "error", "problem", "issue", "sache", "teil",
    "punkt", "aufgab", "task", "thing",
];
/// Verschiedene Wörter für dieselbe Tätigkeit, nach [`stem`].
const ALIKE: &[(&str, &[&str])] = &[
    (
        "schreib",
        &["erstell", "verfass", "generier", "writ", "creat", "generat"],
    ),
    (
        "pruf",
        &[
            "check",
            "kontrollier",
            "uberpruf",
            "schau",
            "sieh",
            "look",
            "review",
        ],
    ),
    ("aktualisier", &["updat", "erneuer", "refresh"]),
    (
        "fass",
        &[
            "zusammenfass",
            "zusammenfassung",
            "summaris",
            "summariz",
            "summary",
        ],
    ),
];

type Bag = BTreeSet<String>;

/// Die tragenden Wörter eines Auftrags, ohne Beugung und Füllwörter.
fn bag(text: &str) -> Bag {
    text.to_lowercase()
        .replace('ä', "a")
        .replace('ö', "o")
        .replace('ü', "u")
        .replace('ß', "ss")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 1 || word.chars().any(char::is_numeric))
        .filter(|word| !FILLERS.contains(word))
        .map(|word| {
            let stem = stem(word);
            ALIKE
                .iter()
                .find(|(_, others)| others.contains(&stem))
                .map_or(stem, |(one, _)| one)
                .to_string()
        })
        .collect()
}

/// Nimmt die häufigsten Endungen weg, im Deutschen wie im Englischen. Kurze
/// Wörter und alles mit Ziffern bleiben ganz.
fn stem(word: &str) -> &str {
    if word.chars().any(|c| c.is_numeric()) {
        return word;
    }
    ["ing", "en", "er", "es", "em", "e", "n", "s"]
        .iter()
        .filter_map(|ending| word.strip_suffix(ending))
        .find(|rest| rest.chars().count() >= 4)
        .unwrap_or(word)
}

/// Wie viele der Wörter beide haben, in Zehnteln des längeren Auftrags.
fn overlap(a: &Bag, b: &Bag) -> usize {
    let longer = a.len().max(b.len());
    (a.intersection(b).count() * 10)
        .checked_div(longer)
        .unwrap_or(0)
}

/// Meinen beide dasselbe? Einer darf ausführlicher sein. Hat aber jeder ein Wort,
/// das dem anderen fehlt, geht es um Verschiedenes: „Seite für Kontakt“ und
/// „Seite für Impressum“. Ebenso bei Zahlen und Verneinungen.
fn alike(a: &Bag, b: &Bag) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.is_subset(long)
        && overlap(short, long) >= 7
        && !long
            .difference(short)
            .any(|word| TURNING.contains(&word.as_str()) || word.chars().any(|c| c.is_numeric()))
}

/// Sagt der Auftrag auch allein, was zu tun ist?
fn telling(bag: &Bag) -> bool {
    bag.iter().filter(|w| !VAGUE.contains(&w.as_str())).count() >= 2
}

/// Ist `b` derselbe Auftrag wie `a`, nur anders gesagt?
pub fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (bag(a), bag(b));
    telling(&a) && telling(&b) && alike(&a, &b)
}

fn days(times: impl IntoIterator<Item = NaiveDateTime>) -> BTreeSet<NaiveDate> {
    times.into_iter().map(|time| time.date()).collect()
}

/// Die größte Gruppe zusammengehöriger Aufträge an genügend Tagen, als Stellen
/// in `bags`. Bei Gleichstand zählt, was zuletzt kam: `times` ist absteigend.
fn largest(
    bags: &[Bag],
    times: &[NaiveDateTime],
    same: impl Fn(&Bag, &Bag) -> bool,
) -> Option<Vec<usize>> {
    let mut best: Option<(usize, Vec<usize>)> = None;
    for one in bags.iter().filter(|bag| telling(bag)) {
        let group: Vec<usize> = (0..bags.len()).filter(|i| same(one, &bags[*i])).collect();
        let count = days(group.iter().map(|i| times[*i])).len();
        if count >= MIN_DAYS && best.as_ref().is_none_or(|(most, _)| count > *most) {
            best = Some((count, group));
        }
    }
    best.map(|(_, group)| group)
}

// --- Zeitplan ablesen -----------------------------------------------------

fn median<T: Ord + Copy>(mut all: Vec<T>) -> Option<T> {
    all.sort_unstable();
    all.get(all.len() / 2).copied()
}

/// Tage zwischen zwei Malen, im Mittel.
fn gap(days: &BTreeSet<NaiveDate>) -> i64 {
    let gaps = days.iter().zip(days.iter().skip(1));
    median(gaps.map(|(a, b)| (*b - *a).num_days()).collect()).unwrap_or(1)
}

/// Der Zeitplan, der zu diesen Zeiten passt: einmal im Monat, am häufigsten
/// Wochentag, von Montag bis Freitag oder täglich. `None` ohne Zeiten.
pub fn rhythm(times: &[NaiveDateTime]) -> Option<Trigger> {
    let quarters = times.iter().map(|t| t.hour() * 4 + t.minute() / 15);
    let quarter = median(quarters.collect())?;
    let (hour, minute) = ((quarter / 4) as u8, (quarter % 4 * 15) as u8);
    let days = days(times.iter().copied());
    let gap = gap(&days);
    if gap > 20 {
        let day = median(days.iter().map(Datelike::day).collect())? as u8;
        return Some(Trigger::Monthly(Monthly { day, hour, minute }));
    }
    let mut weekdays: BTreeMap<u8, usize> = BTreeMap::new();
    for day in &days {
        *weekdays
            .entry(day.weekday().num_days_from_monday() as u8)
            .or_default() += 1;
    }
    let days = if gap >= 5 {
        let latest = days.last()?.weekday().num_days_from_monday() as u8;
        let usual = weekdays
            .iter()
            .max_by_key(|(day, count)| (**count, **day == latest))?;
        vec![*usual.0]
    } else if weekdays.keys().all(|day| *day < 5) {
        (0..5).collect()
    } else {
        (0..7).collect()
    };
    Some(Trigger::Schedule(Times { days, hour, minute }))
}

/// Ist die Gewohnheit noch da? Wer etwas monatlich macht, darf länger pausieren.
fn alive(times: &[NaiveDateTime], now: NaiveDateTime) -> bool {
    let quiet = (gap(&days(times.iter().copied())) * 2).max(14);
    times
        .iter()
        .max()
        .is_some_and(|last| (now - *last).num_days() <= quiet)
}

// --- Vorschlag finden -----------------------------------------------------

/// Holt aus dem Verlauf, was in `projects` von Hand beauftragt wurde und sich
/// zu ähneln scheint. Der Titel siebt vor, damit nur dafür Dateien gelesen werden.
pub fn orders(
    archive: &Archive,
    projects: &[PathBuf],
    now: Moment,
) -> Result<Vec<Order>, crate::history::HistoryError> {
    let mut by_project: HashMap<PathBuf, Vec<Order>> = HashMap::new();
    for item in archive.list(None, None, &[])? {
        let id = item.summary.id().to_string();
        let text = item.summary.title().to_string();
        let (project, harness, started) = match &item.summary {
            Summary::Session(s) => (&s.project, s.harness, s.started_at),
            // Diese Schritte hat DEVwerft selbst beauftragt.
            Summary::Flow(f) if f.id.starts_with(PRODUCT_RUN) => continue,
            Summary::Flow(f) => (&f.project, f.harness, f.started_at),
        };
        if !(now.unix - WINDOW..=now.unix).contains(&started) || !projects.contains(project) {
            continue;
        }
        let Some(at) = Moment::at(started) else {
            continue;
        };
        by_project.entry(project.clone()).or_default().push(Order {
            item: ItemRef {
                kind: item.kind,
                id,
            },
            project: project.clone(),
            harness,
            at,
            text,
        });
    }
    let mut found = Vec::new();
    for mut orders in by_project.into_values() {
        newest_first(&mut orders);
        orders.truncate(MAX_ORDERS);
        let bags: Vec<Bag> = orders.iter().map(|o| bag(&o.text)).collect();
        for (order, own) in orders.iter().zip(&bags) {
            let near = orders.iter().zip(&bags);
            let near = near.filter(|(_, other)| overlap(own, other) >= 5);
            if days(near.map(|(o, _)| o.at.local)).len() < MIN_DAYS {
                continue;
            }
            if let Some(text) = archive.opening(&order.item) {
                found.push(Order {
                    text,
                    ..order.clone()
                });
            }
        }
    }
    Ok(found)
}

fn newest_first(orders: &mut [Order]) {
    orders.sort_by(|a, b| (b.at.unix, &b.item.id).cmp(&(a.at.unix, &a.item.id)));
}

/// Ein Fund, noch ohne Kennung.
struct Habit {
    project: PathBuf,
    words: Vec<Bag>,
    basis: Vec<Basis>,
    trigger: Trigger,
    harness: HarnessKind,
}

impl Habit {
    /// Was in einem Projekt am deutlichsten wiederkehrt und noch offen ist.
    fn find(orders: Vec<Order>, taken: impl Fn(&Path, &Bag) -> bool, now: Moment) -> Option<Self> {
        let mut by_project: BTreeMap<PathBuf, Vec<Order>> = BTreeMap::new();
        for order in orders {
            by_project
                .entry(order.project.clone())
                .or_default()
                .push(order);
        }
        by_project
            .into_iter()
            .filter_map(|(project, orders)| Self::in_project(project, orders, &taken, now))
            .max_by_key(|habit| {
                let days = days(habit.basis.iter().map(|b| b.at));
                (days.len(), habit.basis.first().map(|b| b.at))
            })
    }

    fn in_project(
        project: PathBuf,
        mut orders: Vec<Order>,
        taken: &impl Fn(&Path, &Bag) -> bool,
        now: Moment,
    ) -> Option<Self> {
        orders.retain(|o| o.text.chars().count() <= MAX_TASK && !taken(&project, &bag(&o.text)));
        newest_first(&mut orders);
        loop {
            let bags: Vec<Bag> = orders.iter().map(|o| bag(&o.text)).collect();
            let times: Vec<NaiveDateTime> = orders.iter().map(|o| o.at.local).collect();
            let group = largest(&bags, &times, alike)?;
            let times: Vec<NaiveDateTime> = group.iter().map(|i| times[*i]).collect();
            if alive(&times, now.local) {
                let newest = &orders[group[0]];
                return Some(Self {
                    project,
                    words: group
                        .iter()
                        .map(|i| bags[*i].clone())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    trigger: rhythm(&times)?,
                    harness: newest.harness,
                    basis: group
                        .iter()
                        .take(MAX_BASIS)
                        .map(|i| Basis {
                            item: orders[*i].item.clone(),
                            at: orders[*i].at.local,
                        })
                        .collect(),
                });
            }
            // Eine alte Gewohnheit. Vielleicht gibt es dahinter eine neuere.
            let mut at = 0..;
            orders.retain(|_| at.next().is_none_or(|i| !group.contains(&i)));
        }
    }
}

// --- Merken ---------------------------------------------------------------

/// Ein Eintrag im Verlauf, auf den sich ein Vorschlag stützt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Basis {
    item: ItemRef,
    /// In Ortszeit.
    at: NaiveDateTime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Offer {
    id: String,
    project: PathBuf,
    /// Die Stichwörter jeder Fassung, in der der Auftrag vorkam.
    words: Vec<Bag>,
    trigger: Trigger,
    harness: HarnessKind,
    at: i64,
    /// Neueste zuerst.
    basis: Vec<Basis>,
}

/// Abgelehnt oder übernommen: kommt nicht wieder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Settled {
    project: PathBuf,
    /// Die Stichwörter jeder Fassung, in der der Auftrag vorkam.
    words: Vec<Bag>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    open: Option<Offer>,
    /// Wann zuletzt etwas vorgeschlagen wurde.
    last: Option<i64>,
    settled: Vec<Settled>,
}

impl Book {
    fn close(&mut self) {
        if let Some(offer) = self.open.take() {
            self.settled.push(Settled {
                project: offer.project,
                words: offer.words,
            });
            let excess = self.settled.len().saturating_sub(MAX_SETTLED);
            self.settled.drain(..excess);
        }
    }

    fn knows(&self, project: &Path, words: &[Bag]) -> bool {
        self.settled
            .iter()
            .any(|s| s.project == project && any_alike(&s.words, words))
    }
}

fn any_alike(some: &[Bag], others: &[Bag]) -> bool {
    some.iter().any(|a| others.iter().any(|b| alike(a, b)))
}

fn automated(automations: &[Automation], project: &Path, words: &[Bag]) -> bool {
    automations
        .iter()
        .any(|a| a.draft.project == project && any_alike(&[bag(&a.draft.task)], words))
}

/// Ablage in einer Datei im Datenordner der App.
pub struct Suggestions {
    file: PathBuf,
}

impl Suggestions {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn load(&self) -> Result<Book, AutomationError> {
        crate::damaged::read(&self.file).map_err(|e| AutomationError::Unreadable(e.to_string()))
    }

    fn update<T>(&self, work: impl FnOnce(&mut Book) -> T) -> Result<T, AutomationError> {
        with_path_lock(&self.file, || {
            let before = self.load()?;
            let mut book = before.clone();
            let out = work(&mut book);
            if book != before {
                serde_json::to_vec_pretty(&book)
                    .map_err(std::io::Error::other)
                    .and_then(|text| write_atomic(&self.file, &text))
                    .map_err(|e| AutomationError::Io(e.to_string()))?;
            }
            Ok(out)
        })
    }

    /// Räumt Überholtes weg und sucht, wenn es wieder an der Zeit ist, einen
    /// neuen Vorschlag. Nur dann liest es im Verlauf. Liefert, ob einer dazukam.
    pub fn look(
        &self,
        archive: &Archive,
        projects: &[PathBuf],
        automations: &[Automation],
        now: Moment,
    ) -> Result<bool, AutomationError> {
        let due = self.update(|book| {
            if let Some(offer) = &book.open {
                let answered = automated(automations, &offer.project, &offer.words);
                if answered || now.unix - offer.at > PATIENCE {
                    book.close();
                } else if !offer.stands(archive) || !projects.contains(&offer.project) {
                    // Niemand hat ihn abgelehnt, ihm fehlt nur die Grundlage.
                    book.open = None;
                }
            }
            // Eine vorgestellte Uhr soll nicht auf ewig sperren.
            let waits = |last: i64| (0..WEEK).contains(&(now.unix - last));
            book.open.is_none() && !book.last.is_some_and(waits)
        })?;
        if !due {
            return Ok(false);
        }
        let orders = orders(archive, projects, now)
            .map_err(|e| AutomationError::Unreadable(e.to_string()))?;
        self.update(|book| {
            let taken = |project: &Path, words: &Bag| {
                let words = std::slice::from_ref(words);
                book.knows(project, words) || automated(automations, project, words)
            };
            let Some(habit) = Habit::find(orders, taken, now) else {
                return false;
            };
            book.last = Some(now.unix);
            book.open = Some(Offer {
                id: now.unix.to_string(),
                project: habit.project,
                words: habit.words,
                trigger: habit.trigger,
                harness: habit.harness,
                at: now.unix,
                basis: habit.basis,
            });
            true
        })
    }

    /// Der offene Vorschlag, solange der Verlauf ihn noch trägt.
    pub fn open(
        &self,
        archive: &Archive,
        automations: &[Automation],
    ) -> Result<Option<Suggestion>, AutomationError> {
        let Some(offer) = self.load()?.open else {
            return Ok(None);
        };
        if !offer.stands(archive) || automated(automations, &offer.project, &offer.words) {
            return Ok(None);
        }
        let task = offer.basis.iter().find_map(|b| archive.opening(&b.item));
        Ok(task.map(|task| Suggestion {
            days: offer.days(archive),
            id: offer.id,
            project: offer.project,
            task: task.trim().to_string(),
            trigger: offer.trigger,
            harness: offer.harness,
            at: offer.at,
        }))
    }

    /// Übernommen oder abgelehnt. Etwas Ähnliches kommt nicht wieder.
    pub fn settle(&self, id: &str) -> Result<(), AutomationError> {
        self.update(|book| {
            if book.open.as_ref().is_some_and(|offer| offer.id == id) {
                book.close();
            }
        })
    }
}

impl Offer {
    fn days(&self, archive: &Archive) -> usize {
        let left = self.basis.iter().filter(|b| archive.holds(&b.item));
        days(left.map(|b| b.at)).len()
    }

    /// Gelöschtes und Weggeräumtes zählt nicht mehr.
    fn stands(&self, archive: &Archive) -> bool {
        self.days(archive) >= MIN_DAYS
    }
}
