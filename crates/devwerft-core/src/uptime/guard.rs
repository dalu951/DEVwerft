//! Was der kleine Wächter auf dem eigenen Server gesehen hat (ADR-0164). Sein
//! Programm ist `publish/server/guard/wache.mjs`, geholt wird sein Stand über SSH.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// So lange darf sein letzter Eintrag her sein. Er schreibt mindestens alle fünf Minuten.
const AWAKE: i64 = 10 * 60;
/// Mehr zeigt niemand an.
const EVENTS: usize = 50;

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\w.!#$%&'*+/=?^`{|}~-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$")
        .expect("gültiges Muster")
});

/// Wohl eine E-Mail-Adresse. Streng genug, damit sie in keinem Protokoll etwas anrichtet.
pub fn is_address(text: &str) -> bool {
    text.len() <= 254 && text.is_ascii() && ADDRESS.is_match(text)
}

/// Worauf er achtet und wem er schreibt. Liegt so auch auf dem Server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuardOrder {
    pub title: String,
    pub url: String,
    /// `None`: Er startet nur neu und merkt es sich.
    pub to: Option<String>,
    pub language: String,
    /// Zeitzone für Uhrzeiten in der E-Mail, etwa „Europe/Berlin“.
    pub zone: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventKind {
    /// Das Programm endete von selbst.
    Crash,
    /// Es lief, antwortete aber nicht.
    Silent,
    /// In dieser Zeit passte niemand auf, meist war der Server aus.
    Gap,
}

/// Was aus der Nachricht wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MailState {
    Sent,
    /// Der Mailserver hat sie womöglich bekommen. Noch einmal geht sie nicht hinaus.
    Unclear,
    Failed,
    /// An diesem Tag ging schon eine hinaus.
    Muted,
    /// Kein Postfach oder kein Empfänger.
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub kind: EventKind,
    /// Unix-Sekunden nach der Uhr des Servers.
    pub at: i64,
    /// Fehlt, solange es andauert.
    #[serde(default)]
    pub until: Option<i64>,
    /// Wann der Wächter das Produkt neu gestartet hat.
    #[serde(default)]
    pub restarted: Option<i64>,
    #[serde(default)]
    pub mail: Option<MailState>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guard {
    pub order: GuardOrder,
    /// Er läuft und hat vor Kurzem nachgesehen.
    pub awake: bool,
    /// Auf dem Server ist ein Postfach eingetragen.
    pub mailbox: bool,
    /// Das Neueste zuletzt.
    pub events: Vec<Event>,
}

/// Alle sechs Stunden genügt, bei einem Ausfall schreibt er selbst.
const READ_EVERY: i64 = 6 * 60 * 60;
const READ_AGAIN: i64 = 60 * 60;

/// Der Mensch will ihn: sein letzter bekannter Stand und wann er wieder dran ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guarding {
    pub guard: Guard,
    pub read_at: i64,
    next_at: i64,
    /// Der Server lehnt den Zugang ab. Von selbst geht das Passwort nicht noch einmal
    /// hin, sonst sperrt er diesen Rechner womöglich aus.
    pub refused: bool,
}

impl Guarding {
    pub fn new(guard: Guard, now: i64) -> Self {
        Self {
            guard,
            read_at: now,
            next_at: now + READ_EVERY,
            refused: false,
        }
    }

    pub fn is_due(&self, now: i64) -> bool {
        // Eine verstellte Uhr darf nicht für immer sperren.
        !self.refused && (self.next_at <= now || self.read_at > now)
    }

    /// Nicht erreicht oder abgelehnt.
    pub fn missed(&mut self, refused: bool, now: i64) {
        self.next_at = now + READ_AGAIN;
        self.refused = refused;
    }
}

/// Wie die Probe-Nachricht ausging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum MailTest {
    Sent,
    NoMailbox,
    NoProduct,
    /// Verbindung oder Anmeldung beim Mailserver klappt nicht.
    Access {
        #[serde(default)]
        code: Option<u16>,
    },
    /// Er nimmt diese Nachricht gerade nicht an.
    Later {
        #[serde(default)]
        code: Option<u16>,
    },
    /// Er lehnt sie ab, meist stimmt der Empfänger nicht.
    Never {
        #[serde(default)]
        code: Option<u16>,
    },
    Unclear,
}

/// Liest die Antwort von `guard.sh`. `None`: Dort passt niemand auf das Produkt auf.
pub fn parse_guard(text: &str) -> Option<Guard> {
    let value = |key: &str| {
        text.lines()
            .filter_map(|line| line.split_once('='))
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value)
    };
    let order = serde_json::from_str(value("order")?).ok()?;
    let state: Value = value("state")
        .and_then(|state| serde_json::from_str(state).ok())
        .unwrap_or_default();
    let now: i64 = value("now").and_then(|now| now.parse().ok()).unwrap_or(0);
    let seen = state["seen"].as_i64().unwrap_or(0);
    // Was eine neuere Fassung dort zusätzlich festhält, wird übergangen.
    let mut events: Vec<Event> = state["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| Event::deserialize(event).ok())
        .collect();
    events.drain(..events.len().saturating_sub(EVENTS));
    Some(Guard {
        order,
        awake: value("running").is_some() && now - seen < AWAKE,
        mailbox: state["mailbox"] == true,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORDER: &str =
        r#"order={"title":"A=B","url":"https://a.de","to":"a@b.de","language":"de","zone":"UTC"}"#;

    #[test]
    fn liest_den_stand_vom_server() {
        let state = r#"state={"seen":1000,"mailbox":true,"events":[{"kind":"neu","at":1},{"kind":"crash","at":5,"until":9,"restarted":null,"mail":"sent"},{"kind":"gap","at":20,"until":30}]}"#;
        let guard = parse_guard(&format!("now=1100\nrunning=yes\n{ORDER}\n{state}\n")).unwrap();
        assert_eq!(guard.order.title, "A=B");
        assert!(guard.awake && guard.mailbox);
        assert_eq!(guard.events.len(), 2);
        assert_eq!(guard.events[0].mail, Some(MailState::Sent));
        assert_eq!(guard.events[1].kind, EventKind::Gap);

        let asleep = parse_guard(&format!("now=1100\n{ORDER}\n{state}\n")).unwrap();
        assert!(!asleep.awake);
        let stuck = parse_guard(&format!("now=9000\nrunning=yes\n{ORDER}\n{state}\n")).unwrap();
        assert!(!stuck.awake);
        let new = parse_guard(&format!("now=9000\nrunning=yes\n{ORDER}\nstate={{\n")).unwrap();
        assert!(!new.awake && new.events.is_empty());
        assert_eq!(parse_guard(""), None);
    }

    #[test]
    fn holt_den_stand_ab_und_an_aber_nie_mit_abgelehntem_zugang() {
        let mut guarding = Guarding::new(Guard::default(), 1000);
        assert!(!guarding.is_due(1000 + READ_EVERY - 1));
        assert!(guarding.is_due(1000 + READ_EVERY) && guarding.is_due(10));
        guarding.missed(false, 30_000);
        assert!(!guarding.is_due(30_001) && guarding.is_due(30_000 + READ_AGAIN));
        guarding.missed(true, 40_000);
        assert!(!guarding.is_due(1_000_000));
    }

    #[test]
    fn nur_adressen_gehen_auf_den_server() {
        for good in ["ich@example.de", "a.b+c@mail.example.org"] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "",
            "ich",
            "ich@localhost",
            "a b@c.de",
            "a@b.de>",
            "a@b.de\nX: y",
            "ä@b.de",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
    }
}
