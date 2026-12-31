//! Vorlieben, die für jedes neue Produkt gelten (ADR-0146). Kommt derselbe
//! Wunsch in zwei Produkten vor, fragt DEVwerft, ob es ihn sich merken soll.
//!
//! Vorgeschlagen werden nur feste [`Topic`]s, nie ein Satz des Menschen. So kann
//! kein Name, keine Adresse und kein Schlüssel in einen Vorschlag geraten.
//! Verglichen wird auf dem Gerät. Gespeichert wird nur, was der Mensch bejaht,
//! und was er ablehnt.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::copy;
use super::model::{Journey, LogKind, Stage, Status};
use super::picture::Storage;
use crate::care::scan_secrets;
use crate::design::{self, DesignChoice, Mode, Motion, TextSize, styles};
use crate::preview::split;
use crate::uptime::split_reports;

/// In so vielen Produkten muss ein Wunsch vorkommen, bevor DEVwerft fragt.
const REPEATED: usize = 2;
const MAX_LIKINGS: usize = 20;
const MAX_TEXT: usize = 160;

/// Was sich als Vorliebe erkennen lässt. Den Satz dazu kennt die Oberfläche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topic {
    LargeText,
    Dark,
    Light,
    HighContrast,
    Plain,
    NoMotion,
    NoEmoji,
    NoLogin,
    NoTracking,
    Offline,
    Phone,
    German,
    English,
    Informal,
    Formal,
}

impl Topic {
    pub const ALL: [Self; 15] = [
        Self::LargeText,
        Self::Dark,
        Self::Light,
        Self::HighContrast,
        Self::Plain,
        Self::NoMotion,
        Self::NoEmoji,
        Self::NoLogin,
        Self::NoTracking,
        Self::Offline,
        Self::Phone,
        Self::German,
        Self::English,
        Self::Informal,
        Self::Formal,
    ];

    /// Beides zugleich ist keine Vorliebe, sondern etwas zum Umschalten.
    fn opposite(self) -> Option<Self> {
        Some(match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
            Self::German => Self::English,
            Self::English => Self::German,
            Self::Informal => Self::Formal,
            Self::Formal => Self::Informal,
            _ => return None,
        })
    }

    /// Muster für kleingeschriebenen Text. Lieber einen Wunsch übersehen als
    /// etwas vorschlagen, was niemand gesagt hat.
    fn pattern(self) -> &'static str {
        match self {
            Self::LargeText => {
                r"\bgr[oö](?:ß|ss)\w*(?:,? (?:(?:und|gut|sehr|leicht) )*\w+e[rsnm]?)? (?:schrift(?:en|größe)?|texte?|buchstaben)\b|\b(?:schrift(?:größe)?|texte?|buchstaben)(?: (?:ist|sind|soll|sollen|sollte|muss|bitte|deutlich|viel|etwas|überall|schön|machen)){0,3} gr[oö](?:ß|ss)(?:er)?\b|\b(?:large|larger|big|bigger)(?:, (?:\w+ ){0,2}\w+)? (?:text|font|fonts|print|letters)\b|\b(?:text|font|letters)(?: (?:should|must|is|be|please|much|a|bit)){0,3} (?:large|larger|big|bigger)\b"
            }
            Self::Dark => {
                r"\bdunk(?:el|l\w+) (?:design|hintergrund|farben|modus|ansicht|oberfläche|aussehen|look|stil)\b|\b(?:dunkelmodus|nachtmodus)\b|\bdark[- ]?(?:mode|design|theme|background|look|colou?rs)\b|\b(?:design|hintergrund|aussehen|oberfläche|seite|app|alles)(?: (?:ist|soll|sollte|muss|bitte|lieber)){0,3} dunkel\b"
            }
            Self::Light => {
                r"\bhell\w* (?:design|hintergrund|farben|modus|ansicht|oberfläche|aussehen|look|stil)\b|\blight[- ]?(?:mode|design|theme|background|look|colou?rs)\b|\b(?:design|hintergrund|aussehen|oberfläche|seite|app|alles)(?: (?:ist|soll|sollte|muss|bitte|lieber)){0,3} hell\b"
            }
            Self::HighContrast => {
                r"\b(?:hohe[rnm]?|starke[rnm]?|kräftige[rnm]?|viel|mehr) kontraste?\b|\bkontrastreich\w*|\b(?:high|higher|strong|more) contrast\b"
            }
            Self::Plain => {
                r"\bschlicht(?:e|es|er)?\b|\bminimalist\w*|\baufgeräumt\w*|\b(?:ohne|keine?n?)(?: \w+)? (?:schnickschnack|spielerei\w*)\b|\bno frills\b|\buncluttered\b"
            }
            Self::NoMotion => {
                r"\b(?:ohne|keine)(?: \w+)? (?:animationen|effekte)\b|\b(?:no|without)(?: any)? (?:animations?|effects)\b"
            }
            Self::NoEmoji => {
                r"\b(?:ohne|keine)(?: \w+)? (?:emojis?|smileys?)\b|\b(?:no|without)(?: any)? (?:emojis?|smileys?)\b"
            }
            Self::NoLogin => {
                r"\b(?:ohne|keine?n?)(?: \w+)? (?:anmeld(?:ung|en)|login|registrierung|benutzerkont(?:o|en)|konto|passwort|account)\b|\bnicht(?: \w+)? (?:anmelden|einloggen|registrieren)\b|\b(?:no|without)(?: an?| any)? (?:login|log-in|sign-?in|sign-?up|registration|accounts?|passwords?)\b"
            }
            Self::NoTracking => {
                r"\b(?:ohne|keine?)(?: \w+)? (?:werbung|cookies?|tracking)\b|\bwerbefrei\w*|\b(?:no|without)(?: any)? (?:ads|advertising|adverts|cookies?|tracking)\b|\bad-free\b"
            }
            Self::Offline => {
                r"\bohne(?: \w+)? internet(?:verbindung)?\b|\boffline\b|\bwithout(?: the| an)? internet\b"
            }
            Self::Phone => {
                r"\b(?:auf (?:dem|meinem|jedem)|am|fürs|für das) (?:handy|smartphone)\b|\bhandytauglich\w*|\b(?:on|for) (?:a |the |my )?(?:phones?|smartphones?|mobile)\b|\bmobile[- ]friendly\b"
            }
            Self::German => {
                r"\bauf deutsch\b|\bdeutsche[rn]? (?:texte|sprache|oberfläche|beschriftung(?:en)?)\b|\bin german\b|\bgerman (?:texts?|language|labels)\b"
            }
            Self::English => {
                r"\bauf englisch\b|\benglische[rn]? (?:texte|sprache|oberfläche|beschriftung(?:en)?)\b|\bin english\b|\benglish (?:texts?|language|labels)\b"
            }
            Self::Informal => {
                r"\bduzen\b|\bgeduzt\b|\bdu-form\b|\b(?:per|mit) [„“'\x22]?du\b|\b(?:casual|informal) (?:tone|language)\b"
            }
            Self::Formal => {
                r"\bsiezen\b|\bgesiezt\b|\bsie-form\b|\bper [„“'\x22]?sie\b|\bmit [„“'\x22]?sie[“”'\x22]? an(?:reden|sprechen|geredet|gesprochen)\b|\bformal (?:tone|language)\b"
            }
        }
    }
}

struct Sense {
    topic: Topic,
    pattern: Regex,
}

static SENSES: LazyLock<Vec<Sense>> = LazyLock::new(|| {
    Topic::ALL
        .into_iter()
        .map(|topic| Sense {
            topic,
            pattern: Regex::new(topic.pattern()).expect("gültiges Muster"),
        })
        .collect()
});
/// Kurz davor kehrt es den Sinn um.
static NEGATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:(?:nicht|nie|niemals|statt|weniger|not|never|don't|instead)(?: \w+){0,2}|(?:kein\w*|ohne|no|without)(?: (?:so|zu|eine?n?|die|das|den|an?|the|such))?) $",
    )
    .expect("gültiges Muster")
});
/// Hier beginnt ein neuer Gedanke, eine Verneinung davor gilt nicht mehr.
static CLAUSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[,;:]|\b(?:mit|und|aber|sondern|dafür|with|and|but)\b").expect("gültiges Muster")
});
/// Eine Bitte, die nur wie eine Frage aussieht.
static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:kannst|könntest|könnte|können|bitte|geht|lässt|can you|could you|please|would)\b",
    )
    .expect("gültiges Muster")
});
/// Wählbar soll es sein, nicht so.
static CHOICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:umschalt\w*|umstell\w*|wahlweise|wählbar|toggle|switch\w*|optional)\b")
        .expect("gültiges Muster")
});

/// Welche Vorlieben in einem Text stehen.
pub fn wished(text: &str) -> BTreeSet<Topic> {
    let lower = text.to_lowercase();
    let mut found = BTreeSet::new();
    for sentence in lower.split_inclusive(['.', '!', '?', '\n']) {
        // Antworten stehen samt der Frage des Agenten im Text („Dunkler
        // Hintergrund? Nein“). Die Frage selbst ist kein Wunsch.
        let asked = sentence.ends_with('?') && !REQUEST.is_match(sentence);
        if asked || CHOICE.is_match(sentence) {
            continue;
        }
        for sense in SENSES.iter() {
            let meant = sense.pattern.find_iter(sentence).any(|m| {
                let before = &sentence[..m.start()];
                let clause = CLAUSE.find_iter(before).last().map_or(0, |m| m.end());
                !NEGATION.is_match(&before[clause..])
            });
            if meant {
                found.insert(sense.topic);
            }
        }
    }
    settle(found)
}

fn settle(mut found: BTreeSet<Topic>) -> BTreeSet<Topic> {
    let all = found.clone();
    found.retain(|t| t.opposite().is_none_or(|other| !all.contains(&other)));
    found
}

/// Was am Aussehen anders ist als beim Stil, von dem die Wahl ausging. Den Stil
/// selbst hat vielleicht nur jemand hübsch gefunden.
fn styled(choice: &DesignChoice) -> BTreeSet<Topic> {
    let preset = preset(choice);
    let mut found = BTreeSet::new();
    let mut add = |yes: bool, topic| {
        if yes {
            found.insert(topic);
        }
    };
    add(
        choice.text_size == TextSize::Large && preset.text_size != TextSize::Large,
        Topic::LargeText,
    );
    let own_mode = choice.mode != preset.mode;
    add(own_mode && choice.mode == Mode::Dark, Topic::Dark);
    add(own_mode && choice.mode == Mode::Light, Topic::Light);
    add(
        choice.high_contrast && !preset.high_contrast,
        Topic::HighContrast,
    );
    add(
        choice.motion == Motion::None && preset.motion != Motion::None,
        Topic::NoMotion,
    );
    found
}

fn preset(choice: &DesignChoice) -> DesignChoice {
    styles()
        .into_iter()
        .find(|s| s.id == choice.style)
        .map_or_else(DesignChoice::default, |s| s.choice)
}

/// Richtet das Aussehen eines neuen Produkts nach den Vorlieben. Ein Stil, der
/// von sich aus hell oder dunkel ist, wurde so gewählt und bleibt es.
pub fn dress(mut choice: DesignChoice, topics: &[Topic]) -> DesignChoice {
    for topic in topics {
        match topic {
            Topic::LargeText => choice.text_size = TextSize::Large,
            Topic::Dark if choice.mode == Mode::Auto => choice.mode = Mode::Dark,
            Topic::Light if choice.mode == Mode::Auto => choice.mode = Mode::Light,
            Topic::HighContrast => choice.high_contrast = true,
            Topic::NoMotion => choice.motion = Motion::None,
            _ => {}
        }
    }
    choice
}

/// Nimmt zurück, was [`dress`] zu dieser Vorliebe gesetzt hat.
fn undress(mut choice: DesignChoice, topic: Topic) -> DesignChoice {
    if styled(&choice).contains(&topic) {
        let preset = preset(&choice);
        match topic {
            Topic::LargeText => choice.text_size = preset.text_size,
            Topic::Dark | Topic::Light => choice.mode = preset.mode,
            Topic::HighContrast => choice.high_contrast = preset.high_contrast,
            Topic::NoMotion => choice.motion = preset.motion,
            _ => {}
        }
    }
    choice
}

/// Was sich der Mensch zu einem Produkt selbst gewünscht hat.
fn wishes_of(journey: &Journey) -> BTreeSet<Topic> {
    let planned = journey
        .log
        .iter()
        .filter(|e| e.kind == LogKind::WishPlanned);
    // Eine Kopie erbt Idee, Bild und Aussehen. Das wünscht sich niemand ein
    // zweites Mal, es zählt nur, was danach dazukam (ADR-0145).
    let copied = copy::is_copy(journey);
    let picture = journey.picture.as_ref().filter(|_| !copied);
    // Unbeantwortete Fragen tragen die Empfehlung des Agenten.
    let answers = picture.iter().flat_map(|p| &p.questions).filter_map(|q| {
        let own = q.answer.as_ref()?;
        (Some(own) != q.options.get(q.recommended)).then_some(own)
    });
    let texts = (!copied)
        .then_some(&journey.idea)
        .into_iter()
        .chain(&journey.wishes)
        .chain(&journey.inbox)
        .chain(planned.map(|e| &e.detail))
        .chain(answers);
    // Ein angehefteter Wunsch gilt einer einzigen Stelle.
    let mut found: BTreeSet<Topic> = texts
        .filter(|text| split(text).1.is_none())
        // Rückmeldungen stammen von anderen (ADR-0154).
        .flat_map(|text| wished(split_reports(text).0))
        .collect();
    if !copied && let Ok(Some(choice)) = design::load(&journey.project) {
        found.extend(styled(&choice));
    }
    if picture.is_some_and(|p| p.storage == Storage::Accounts) {
        found.remove(&Topic::NoLogin);
    }
    settle(found)
}

/// Eine gemerkte Vorliebe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Liking {
    pub id: String,
    /// Der Satz, den auch der Agent bekommt.
    pub text: String,
    /// Fehlt bei eigenen Sätzen, die DEVwerft nicht zuordnen kann.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<Topic>,
}

/// „Soll ich mir das merken?“
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Habit {
    pub topic: Topic,
    /// Produkte, in denen der Wunsch vorkam, das älteste zuerst.
    pub products: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Taste {
    #[serde(default)]
    likings: Vec<Liking>,
    /// Danach fragt DEVwerft nicht mehr.
    #[serde(default)]
    declined: BTreeSet<Topic>,
}

#[derive(Debug, Error)]
pub enum TasteError {
    #[error("Schreib kurz, was immer gelten soll.")]
    Empty,
    #[error("Das ist zu lang. Schreib es in einem kurzen Satz.")]
    Long,
    #[error("Das sieht nach Zugangsdaten aus. Die merkt sich DEVwerft nicht als Vorliebe.")]
    Secret,
    #[error("Das steht schon unter deinen Vorlieben.")]
    Known,
    #[error("Mehr als {MAX_LIKINGS} Vorlieben gehen nicht. Lösche zuerst eine.")]
    Full,
    #[error("Diese Vorliebe gibt es nicht mehr.")]
    Missing,
    #[error("Deine Vorlieben konnten nicht gelesen oder gespeichert werden: {0}")]
    Io(String),
}

pub struct TasteStore {
    file: PathBuf,
}

impl TasteStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn read(&self) -> Result<Taste, TasteError> {
        crate::damaged::read(&self.file).map_err(|e| TasteError::Io(e.to_string()))
    }

    fn change(
        &self,
        work: impl FnOnce(&mut Taste) -> Result<(), TasteError>,
    ) -> Result<(), TasteError> {
        let io = |e: String| TasteError::Io(e);
        crate::storage::with_path_lock(&self.file, || {
            let mut taste = self.read()?;
            work(&mut taste)?;
            let text = serde_json::to_string_pretty(&taste).map_err(|e| io(e.to_string()))?;
            crate::storage::write_atomic(&self.file, text.as_bytes()).map_err(|e| io(e.to_string()))
        })
    }

    pub fn list(&self) -> Result<Vec<Liking>, TasteError> {
        Ok(self.read()?.likings)
    }

    /// Die Vorlieben zu diesen Kennungen.
    pub fn chosen(&self, ids: &[String]) -> Result<Vec<Liking>, TasteError> {
        let mut likings = self.list()?;
        likings.retain(|l| ids.contains(&l.id));
        Ok(likings)
    }

    /// Was sich in den Produkten wiederholt. Mit `project` nur, was auch dort
    /// vorkommt. Speichert nichts.
    pub fn suggestion(
        &self,
        journeys: &[Journey],
        project: Option<&Path>,
    ) -> Result<Option<Habit>, TasteError> {
        let taste = self.read()?;
        let known: BTreeSet<Topic> = taste.likings.iter().filter_map(|l| l.topic).collect();
        if taste.likings.len() >= MAX_LIKINGS {
            return Ok(None);
        }
        let mut journeys: Vec<&Journey> = journeys.iter().collect();
        journeys.sort_by_key(|j| j.created);
        let wishes: Vec<_> = journeys.iter().map(|j| (*j, wishes_of(j))).collect();
        let open = Topic::ALL.into_iter().filter(|topic| {
            let against = topic.opposite().is_some_and(|other| known.contains(&other));
            !known.contains(topic) && !taste.declined.contains(topic) && !against
        });
        Ok(open
            .filter_map(|topic| {
                let with: Vec<&Journey> = wishes
                    .iter()
                    .filter(|(_, topics)| topics.contains(&topic))
                    .map(|(journey, _)| *journey)
                    .collect();
                let here = project.is_none_or(|p| with.iter().any(|j| j.project == p));
                (here && with.len() >= REPEATED).then(|| Habit {
                    topic,
                    products: with.iter().map(|j| j.name.clone()).collect(),
                })
            })
            .rev()
            // Bei Gleichstand das erste Thema, `max_by_key` nähme das letzte.
            .max_by_key(|s| s.products.len()))
    }

    /// Merkt sich einen Satz. Nur nach einem Ja oder wenn ihn jemand selbst eingibt.
    pub fn add(&self, text: &str) -> Result<(), TasteError> {
        let text = checked(text)?;
        self.change(|taste| {
            if taste.likings.len() >= MAX_LIKINGS {
                return Err(TasteError::Full);
            }
            taste.fresh(&text, None)?;
            let free = (1..).find(|n| {
                let id = format!("v{n}");
                taste.likings.iter().all(|l| l.id != id)
            });
            taste.likings.push(Liking {
                id: format!("v{}", free.unwrap_or_default()),
                topic: topic_of(&text),
                text,
            });
            Ok(())
        })
    }

    pub fn edit(&self, id: &str, text: &str) -> Result<(), TasteError> {
        let text = checked(text)?;
        self.change(|taste| {
            taste.fresh(&text, Some(id))?;
            let liking = taste.likings.iter_mut().find(|l| l.id == id);
            let liking = liking.ok_or(TasteError::Missing)?;
            let before = std::mem::replace(&mut liking.topic, topic_of(&text));
            liking.text = text;
            // Sonst schlüge DEVwerft gleich wieder vor, was hier geändert wurde.
            taste.declined.extend(before);
            Ok(())
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), TasteError> {
        self.change(|taste| {
            let at = taste.likings.iter().position(|l| l.id == id);
            let gone = taste.likings.remove(at.ok_or(TasteError::Missing)?);
            taste.declined.extend(gone.topic);
            Ok(())
        })
    }

    /// „Nein, nicht merken“. Danach fragt DEVwerft nicht noch einmal.
    pub fn decline(&self, topic: Topic) -> Result<(), TasteError> {
        self.change(|taste| {
            taste.declined.insert(topic);
            Ok(())
        })
    }
}

impl Taste {
    fn fresh(&self, text: &str, except: Option<&str>) -> Result<(), TasteError> {
        let same = |l: &Liking| l.text.to_lowercase() == text.to_lowercase();
        let mut others = self
            .likings
            .iter()
            .filter(|l| Some(l.id.as_str()) != except);
        if others.any(same) {
            return Err(TasteError::Known);
        }
        Ok(())
    }
}

fn checked(text: &str) -> Result<String, TasteError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        Err(TasteError::Empty)
    } else if text.chars().count() > MAX_TEXT {
        Err(TasteError::Long)
    } else if !scan_secrets("", &text).is_empty() {
        Err(TasteError::Secret)
    } else {
        Ok(text)
    }
}

/// Das Thema eines Satzes, wenn er genau eines nennt.
fn topic_of(text: &str) -> Option<Topic> {
    let topics = wished(text);
    topics.first().copied().filter(|_| topics.len() == 1)
}

impl Journey {
    /// Die Vorlieben für Aufträge an den Agenten, leer ohne welche.
    pub(super) fn standing(&self) -> String {
        if self.taste.is_empty() {
            return String::new();
        }
        let list: String = self
            .taste
            .iter()
            .map(|l| format!("- {}\n", l.text))
            .collect();
        format!(
            "\nStanding preferences of this user for every product. Follow them without asking \
             and without listing them as features. What the user says about this product itself \
             wins:\n{list}"
        )
    }

    /// Eine Vorliebe soll für dieses Produkt nicht gelten. Das Bild entsteht neu.
    pub fn without(&mut self, id: &str) -> Result<(), String> {
        if self.stage != Stage::Confirm {
            return Err("Der Bau läuft schon. Äußere es als Wunsch.".into());
        }
        let at = self.taste.iter().position(|l| l.id == id);
        let gone = self
            .taste
            .remove(at.ok_or(TasteError::Missing.to_string())?);
        if let Some(topic) = gone.topic
            && let Ok(Some(choice)) = design::load(&self.project)
        {
            let plain = undress(choice.clone(), topic);
            if plain != choice {
                design::save(&self.project, &plain).map_err(|e| e.to_string())?;
            }
        }
        self.stage = Stage::Picture;
        self.status = Status::Working;
        Ok(())
    }
}
