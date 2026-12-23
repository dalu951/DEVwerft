//! Probe für eigene Modelle (ADR-0057): Reicht der Kontext wirklich, kommen
//! Antworten gestreamt an, sitzen Werkzeugaufrufe, und wie schnell ist es? Der
//! Verbindungstest fragt nur die Modellliste ab, und viele Server kürzen einen
//! zu langen Auftrag still, statt einen Fehler zu melden.
//!
//! Gesendet wird nur fester Beispieltext, nie etwas aus Projekten. Antworten
//! werden ausgewertet und verworfen.

pub(super) mod client;
mod server;
mod talk;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use self::client::{Endpoint, TalkError};
pub use self::server::ServerKind;
use self::server::facts;
use self::talk::{Message, Reply, Tool};
use super::error::ModelError;
use super::profile::{ApiKind, normalize_base_url};
use crate::forge::HttpClient;

/// So viel Kontext brauchen Agenten für ordentliche Arbeit (Empfehlung von Ollama).
pub const GOOD_CONTEXT: u32 = 64_000;
/// Darunter passen schon die Anweisungen und Werkzeuge eines Agenten kaum hinein.
pub const MIN_CONTEXT: u32 = 32_000;
/// Mehr stellt die App nicht ein, auch wenn der Server viel mehr nennt.
/// Geprüft ist es nicht, und lange Unterhaltungen bremsen eigene Server stark.
const MAX_CONTEXT: u32 = 200_000;

/// Beim ersten Mal lädt der Server das Modell oft erst.
const FIRST_LIMIT: Duration = Duration::from_secs(5 * 60);
const ASK_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Für alle Versuche mit langem Text zusammen.
const CONTEXT_LIMIT: Duration = Duration::from_secs(20 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepKind {
    Streaming,
    Tools,
    Context,
    Speed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Grade {
    Good,
    /// Geht, aber mit Abstrichen.
    Weak,
    /// Damit scheitern Agenten.
    Bad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Finding {
    Fine,
    /// Der Server antwortet am Stück.
    NotStreamed,
    /// Alles kommt erst am Ende an, meist wegen eines Vermittlers dazwischen.
    Buffered,
    ToolsRejected,
    /// Der Aufruf steht als Text in der Antwort.
    ToolAsText,
    ToolIgnored,
    /// Das Werkzeug gibt es nicht, etwa „Read.Read“ statt „Read“.
    ToolNameWrong,
    ToolArgumentsWrong,
    /// Das Modell schreibt bis zum Ausgabelimit weiter.
    ToolEndless,
    /// Bricht mitten in der Aufgabe ab.
    ToolGaveUp,
    ContextTight,
    ContextSmall,
    /// Kein einziger Versuch gelang.
    ContextUnknown,
    /// Mehr Text dauert dem Server zu lange.
    ContextTimeout,
    Slow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckStep {
    pub kind: StepKind,
    pub grade: Grade,
    pub finding: Finding,
}

/// Werte, die DEVwerft beim Start an den Agenten weitergibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelLimits {
    pub context: u32,
    pub output: u32,
    pub timeout_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCheck {
    /// RFC 3339.
    pub checked_at: String,
    #[serde(default)]
    pub server: ServerKind,
    pub steps: Vec<CheckStep>,
    /// Nachgewiesener Kontext in Tokens, 0: keiner.
    pub context: u32,
    /// Vom Server genannter Kontext.
    #[serde(default)]
    pub declared: Option<u32>,
    /// Wartezeit bis zum ersten Zeichen beim längsten gelungenen Versuch.
    pub first_ms: u64,
    /// Erzeugte Tokens je Sekunde.
    pub speed: u32,
}

impl ModelCheck {
    /// Der schlechteste Teil bestimmt das Ergebnis.
    pub fn grade(&self) -> Grade {
        let has = |grade| self.steps.iter().any(|s| s.grade == grade);
        if has(Grade::Bad) {
            Grade::Bad
        } else if has(Grade::Weak) {
            Grade::Weak
        } else {
            Grade::Good
        }
    }

    /// `None`, wenn der Kontext für Agenten ohnehin nicht reicht. Ein so
    /// kleiner Wert würde sie nur ständig zusammenfassen lassen.
    pub fn limits(&self) -> Option<ModelLimits> {
        if self.context < MIN_CONTEXT {
            return None;
        }
        let context = match self.declared {
            Some(declared) if self.context >= GOOD_CONTEXT => {
                declared.clamp(self.context, MAX_CONTEXT.max(self.context))
            }
            _ => self.context,
        };
        // Bei vollem Kontext dauert es länger als in der Probe, und oft
        // rechnet der Server noch für andere.
        let full = self.first_ms * u64::from(context) / u64::from(self.context);
        let timeout = (full * 3 / 1000).clamp(600, 1800);
        Some(ModelLimits {
            context,
            output: (context / 4).min(32_000),
            timeout_secs: timeout as u32,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "type")]
pub enum CheckEvent {
    Started { kind: StepKind },
    Step { step: CheckStep },
}

/// Prüft das Modell. Dauert je nach Server Sekunden bis viele Minuten und lässt
/// sich über `stop` jederzeit anhalten.
pub fn check<H: HttpClient>(
    http: &H,
    api: ApiKind,
    base_url: &str,
    key: &str,
    model: &str,
    stop: Arc<AtomicBool>,
    on_event: &mut dyn FnMut(CheckEvent),
) -> Result<ModelCheck, ModelError> {
    let endpoint = Endpoint {
        api,
        base: normalize_base_url(base_url)?,
        key: key.trim().to_string(),
        model: model.to_string(),
        stop,
    };
    let mut steps = Vec::new();
    let done = |steps: &mut Vec<CheckStep>, kind, (grade, finding), on: &mut dyn FnMut(_)| {
        let step = CheckStep {
            kind,
            grade,
            finding,
        };
        on(CheckEvent::Step { step: step.clone() });
        steps.push(step);
    };

    on_event(CheckEvent::Started {
        kind: StepKind::Streaming,
    });
    let warm_up = format!(
        "{}\n\nIgnore the text above. Count from 1 to 60 in words, separated by commas.",
        filler(0, CALIBRATION_WORDS)
    );
    let words = warm_up.split_whitespace().count();
    let short = endpoint
        .ask(&[Message::User(warm_up)], &[], 200, FIRST_LIMIT)
        .map_err(fatal)?;
    if short.parts == 0 {
        return Err(ModelError::InvalidResponse(
            "Das Modell antwortet nicht mit Text.".into(),
        ));
    }
    done(&mut steps, StepKind::Streaming, streaming(&short), on_event);
    let facts = facts(http, &endpoint);

    on_event(CheckEvent::Started {
        kind: StepKind::Tools,
    });
    let result = tools(&endpoint)?;
    done(&mut steps, StepKind::Tools, result, on_event);

    on_event(CheckEvent::Started {
        kind: StepKind::Context,
    });
    let window = context(&endpoint, facts.context, tokens_per_word(&short, words))?;
    done(&mut steps, StepKind::Context, window.result(), on_event);

    on_event(CheckEvent::Started {
        kind: StepKind::Speed,
    });
    let speed = speed(&short);
    let first = window.first.unwrap_or(short.first);
    let slow = speed < 8 || first > Duration::from_secs(180);
    let result = if slow {
        (Grade::Weak, Finding::Slow)
    } else {
        (Grade::Good, Finding::Fine)
    };
    done(&mut steps, StepKind::Speed, result, on_event);

    Ok(ModelCheck {
        checked_at: chrono::Utc::now().to_rfc3339(),
        server: facts.server,
        steps,
        context: window.proven,
        declared: facts.context,
        first_ms: first.as_millis() as u64,
        speed,
    })
}

type Rating = (Grade, Finding);

// ---------- Bilder ----------

/// Bild mit der Zahl darauf. Zeigt es sich nicht in der Antwort, hat das Modell
/// es nicht gesehen, auch wenn der Server keinen Fehler meldet.
const PICTURE: &[u8] = include_bytes!("zahl.png");
const PICTURE_NUMBER: &str = "4729";
const PICTURE_TASK: &str = "Which number is shown in the picture? Answer with the number only. If you cannot see a \
     picture, answer with: none";

/// Versteht das Modell Bilder (ADR-0065)? `None`: Es ließ sich nicht klären,
/// etwa weil der Server zu lange braucht.
pub fn sees_images(
    api: ApiKind,
    base_url: &str,
    key: &str,
    model: &str,
    stop: Arc<AtomicBool>,
) -> Result<Option<bool>, ModelError> {
    let endpoint = Endpoint {
        api,
        base: normalize_base_url(base_url)?,
        key: key.trim().to_string(),
        model: model.to_string(),
        stop,
    };
    let picture = Message::Picture {
        png: PICTURE,
        question: PICTURE_TASK,
    };
    // Denkende Modelle brauchen Platz vor der Antwort.
    match endpoint.ask(&[picture], &[], 2048, FIRST_LIMIT) {
        Ok(reply) => {
            // „4 7 2 9“ und „4,729“ zählen auch.
            let digits: String = format!("{} {}", reply.text, reply.reasoning)
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            let seen = digits.contains(PICTURE_NUMBER);
            Ok((seen || !reply.cut_off).then_some(seen))
        }
        Err(TalkError::TimedOut) => Ok(None),
        Err(err) => {
            refused(err)?;
            // Lehnt der Server nur das Bild ab oder gerade jede Anfrage?
            let plain = Message::User(PICTURE_TASK.into());
            match endpoint.ask(&[plain], &[], 2048, FIRST_LIMIT) {
                Ok(_) => Ok(Some(false)),
                Err(err) => refused(err).map(|_| None),
            }
        }
    }
}

/// Fehler, bei denen die übrigen Proben keinen Sinn haben.
fn fatal(err: TalkError) -> ModelError {
    match err {
        TalkError::Stopped => ModelError::Stopped,
        TalkError::TimedOut => ModelError::TooSlow,
        TalkError::Network(message) => ModelError::Network(message),
        TalkError::Status(401 | 403) => ModelError::KeyRejected,
        TalkError::Status(404) => ModelError::NoSuchModel,
        TalkError::Status(429) => ModelError::RateLimited,
        TalkError::Status(status) => ModelError::Http(status),
    }
}

/// Liegt es an dieser einen Anfrage (`Some`), oder ist der Zugang gestört?
fn refused(err: TalkError) -> Result<(), ModelError> {
    match err {
        TalkError::Status(401 | 403 | 404 | 429) | TalkError::Stopped => Err(fatal(err)),
        _ => Ok(()),
    }
}

// ---------- Streaming und Tempo ----------

fn streaming(reply: &Reply) -> Rating {
    if !reply.streamed {
        return (Grade::Bad, Finding::NotStreamed);
    }
    let writing = reply.total.saturating_sub(reply.first);
    if reply.parts > 1 && reply.total > Duration::from_secs(2) && writing * 20 < reply.total {
        return (Grade::Weak, Finding::Buffered);
    }
    (Grade::Good, Finding::Fine)
}

fn speed(reply: &Reply) -> u32 {
    let tokens = reply.output_tokens.unwrap_or(u64::from(reply.parts)) as f64;
    let writing = match streaming(reply) {
        (Grade::Good, _) if reply.parts > 1 => reply.total.saturating_sub(reply.first),
        _ => reply.total,
    };
    (tokens / writing.as_secs_f64().max(0.001)).round() as u32
}

// ---------- Werkzeuge ----------

const TOOLS: [Tool; 3] = [
    Tool {
        name: "Read",
        description: "Reads a file and returns its content.",
        argument: "file_path",
    },
    Tool {
        name: "Bash",
        description: "Runs a shell command and returns its output.",
        argument: "command",
    },
    Tool {
        name: "Grep",
        description: "Searches all files for a pattern.",
        argument: "pattern",
    },
];
/// Mehrere Aufrufe, weil manche Modelle nur ab und zu danebengreifen: Im
/// Probelauf mit Muse Glimmer waren 59 von 238 Namen verdoppelt.
const CALLS: usize = 6;
const TOOL_TASK: &str = "Work through these steps with the tools. \
Make exactly one tool call per message and wait for its result before the next step.\n\
1. Read the file notes/plan.txt\n\
2. Run the command: ls notes\n\
3. Search for the pattern: milestone\n\
4. Read the file notes/team.txt\n\
5. Run the command: wc -l notes/plan.txt\n\
6. Search for the pattern: deadline\n\
Then answer with the word: finished";

fn tools(endpoint: &Endpoint) -> Result<Rating, ModelError> {
    let bad = |finding| Ok((Grade::Bad, finding));
    let mut messages = vec![Message::User(TOOL_TASK.into())];
    let mut made = 0;
    while made < CALLS {
        // Denkende Modelle brauchen Platz, bevor sie das Werkzeug aufrufen.
        let reply = match endpoint.ask(&messages, &TOOLS, 4096, ASK_LIMIT) {
            Ok(reply) => reply,
            Err(TalkError::TimedOut) => return bad(Finding::ToolEndless),
            Err(err) => {
                refused(err)?;
                return bad(Finding::ToolsRejected);
            }
        };
        if reply.cut_off {
            return bad(Finding::ToolEndless);
        }
        if reply.calls.is_empty() {
            return Ok(match made {
                0 if looks_like_call(&reply.text) => (Grade::Bad, Finding::ToolAsText),
                0 => (Grade::Bad, Finding::ToolIgnored),
                _ if looks_like_call(&reply.text) => (Grade::Bad, Finding::ToolAsText),
                _ => (Grade::Weak, Finding::ToolGaveUp),
            });
        }
        for call in &reply.calls {
            let Some(tool) = TOOLS.iter().find(|t| t.name == call.name) else {
                return bad(Finding::ToolNameWrong);
            };
            let arguments: Option<Value> = serde_json::from_str(&call.arguments).ok();
            if arguments
                .as_ref()
                .and_then(|a| a[tool.argument].as_str())
                .is_none_or(|text| text.trim().is_empty())
            {
                return bad(Finding::ToolArgumentsWrong);
            }
        }
        made += reply.calls.len();
        let results = reply
            .calls
            .iter()
            .map(|call| (call.id.clone(), "Done. Two entries found.".to_string()))
            .collect();
        messages.push(Message::Assistant {
            text: reply.text,
            calls: reply.calls,
        });
        messages.push(Message::Results(results));
    }
    Ok((Grade::Good, Finding::Fine))
}

fn looks_like_call(text: &str) -> bool {
    text.contains("<tool_call") || text.contains("<function") || {
        text.contains('{') && TOOLS.iter().any(|t| text.contains(t.argument))
    }
}

// ---------- Kontext ----------

struct Window {
    proven: u32,
    first: Option<Duration>,
    timed_out: bool,
}

impl Window {
    fn result(&self) -> Rating {
        match self.proven {
            0 if self.timed_out => (Grade::Bad, Finding::ContextTimeout),
            0 => (Grade::Bad, Finding::ContextUnknown),
            n if n >= GOOD_CONTEXT => (Grade::Good, Finding::Fine),
            n => {
                let grade = if n >= MIN_CONTEXT {
                    Grade::Weak
                } else {
                    Grade::Bad
                };
                let finding = match grade {
                    _ if self.timed_out => Finding::ContextTimeout,
                    Grade::Weak => Finding::ContextTight,
                    _ => Finding::ContextSmall,
                };
                (grade, finding)
            }
        }
    }
}

/// Sucht von oben: Ein guter Server besteht mit der ersten Anfrage, ein zu
/// kleiner lehnt lange Texte sofort ab oder kürzt sie.
fn context(
    endpoint: &Endpoint,
    declared: Option<u32>,
    per_word: f64,
) -> Result<Window, ModelError> {
    let deadline = Instant::now() + CONTEXT_LIMIT;
    let start = declared.unwrap_or(GOOD_CONTEXT).min(GOOD_CONTEXT);
    let sizes = [start, 32_000, 16_000, 8_000, 4_000];
    let mut window = Window {
        proven: 0,
        first: None,
        timed_out: false,
    };
    for (index, size) in sizes.into_iter().enumerate() {
        if index > 0 && size >= start {
            continue;
        }
        match recall(endpoint, size, per_word, deadline)? {
            Recall::Found(first) => {
                window.proven = size;
                window.first = Some(first);
                break;
            }
            Recall::Lost => window.timed_out = false,
            Recall::TimedOut => window.timed_out = true,
        }
    }
    // Nennt der Server nichts, lohnt sich bei flotten Servern ein zweiter Blick.
    let double = GOOD_CONTEXT * 2;
    if declared.is_none()
        && window.proven == GOOD_CONTEXT
        && window.first.is_some_and(|t| t < Duration::from_secs(60))
        && let Recall::Found(first) = recall(endpoint, double, per_word, deadline)?
    {
        window.proven = double;
        window.first = Some(first);
    }
    Ok(window)
}

enum Recall {
    Found(Duration),
    /// Abgelehnt, still gekürzt oder überlesen.
    Lost,
    TimedOut,
}

/// Versteckt zwei Zahlen am Anfang und in der Mitte und fragt am Ende danach.
/// Wer kürzt, verliert mindestens eine davon.
fn recall(
    endpoint: &Endpoint,
    size: u32,
    per_word: f64,
    deadline: Instant,
) -> Result<Recall, ModelError> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Ok(Recall::TimedOut);
    }
    let output = (size / 4).min(2048);
    let tokens = size - output - size / 50 - 100.min(size / 10);
    let words = (f64::from(tokens) / per_word) as usize;
    let (start, middle) = numbers();
    let text = format!(
        "These are notes for a planning meeting. The room number is {start}.\n{}\n\
         The phone number of the front desk is {middle}.\n{}\n\n\
         What is the room number, and what is the phone number of the front desk? \
         Answer with the two numbers only.",
        filler(0, words / 2),
        filler(words / 2, words - words / 2),
    );
    match endpoint.ask(&[Message::User(text)], &[], output, ASK_LIMIT.min(left)) {
        Ok(reply) => {
            // Auch im Nachdenken zählt es: Dann hat das Modell sie gesehen.
            let said = format!("{} {}", reply.text, reply.reasoning);
            let seen = [start, middle]
                .iter()
                .all(|n| said.contains(&n.to_string()));
            Ok(if seen {
                Recall::Found(reply.first)
            } else {
                Recall::Lost
            })
        }
        Err(TalkError::TimedOut) => Ok(Recall::TimedOut),
        Err(err) => refused(err).map(|_| Recall::Lost),
    }
}

/// Zwei fünfstellige Zahlen, jedes Mal andere, damit kein Zwischenspeicher hilft.
fn numbers() -> (u32, u32) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or_default();
    (10_000 + nanos / 7 % 40_000, 50_000 + nanos / 11 % 40_000)
}

const CALIBRATION_WORDS: usize = 600;
/// Häufige englische Wörter sind bei fast allen Modellen ein Token.
const WORDS: [&str; 24] = [
    "the", "river", "house", "light", "stone", "garden", "morning", "paper", "window", "green",
    "table", "winter", "road", "music", "water", "small", "story", "bridge", "summer", "quiet",
    "field", "letter", "open", "market",
];

/// `count` Wörter ab Stelle `from`, als Sätze und ohne erkennbares Muster.
fn filler(from: usize, count: usize) -> String {
    let mut text = String::with_capacity(count * 7);
    for i in from..from + count {
        let pick = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
        text.push_str(WORDS[pick as usize % WORDS.len()]);
        text.push_str(if i % 12 == 11 { ". " } else { " " });
    }
    text
}

fn tokens_per_word(reply: &Reply, words: usize) -> f64 {
    reply
        .prompt_tokens
        .map_or(1.15, |tokens| tokens as f64 / words as f64)
        .clamp(1.0, 2.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(context: u32, declared: Option<u32>, first_ms: u64) -> ModelCheck {
        ModelCheck {
            checked_at: String::new(),
            server: ServerKind::Unknown,
            steps: vec![],
            context,
            declared,
            first_ms,
            speed: 50,
        }
    }

    #[test]
    fn werte_folgen_aus_der_probe() {
        assert_eq!(done(16_000, Some(16_000), 100).limits(), None);
        assert_eq!(
            done(64_000, None, 10_000).limits(),
            Some(ModelLimits {
                context: 64_000,
                output: 16_000,
                timeout_secs: 600
            })
        );
        // Sehr große Angaben des Servers gelten nur begrenzt.
        let large = done(64_000, Some(1_048_576), 200_000).limits().unwrap();
        assert_eq!((large.context, large.output), (200_000, 32_000));
        assert_eq!(large.timeout_secs, 1800);
        // Eine kleinere Angabe als der Nachweis zählt nicht.
        assert_eq!(
            done(128_000, Some(100), 1).limits().unwrap().context,
            128_000
        );
    }

    #[test]
    fn tempo_und_zurueckgehaltene_antworten() {
        let reply = |first: u64, total: u64| Reply {
            streamed: true,
            parts: 100,
            output_tokens: Some(200),
            first: Duration::from_millis(first),
            total: Duration::from_millis(total),
            ..Reply::default()
        };
        assert_eq!(speed(&reply(1000, 5000)), 50);
        assert_eq!(streaming(&reply(1000, 5000)).1, Finding::Fine);
        assert_eq!(streaming(&reply(9990, 10_000)).1, Finding::Buffered);
        assert_eq!(speed(&reply(9990, 10_000)), 20);
    }
}
