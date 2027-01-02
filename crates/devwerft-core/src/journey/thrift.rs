//! Sparsam bauen (ADR-0137): Planen, Durchsicht und alles Heikle macht das
//! starke Modell, einfache Schritte ein kleineres. Nach dem ersten Fehlschlag
//! übernimmt das starke den Rest des Schritts.
//!
//! Beide führen eine eigene Unterhaltung. Ein Wechsel mitten in einer
//! Unterhaltung hieße, dass der Anbieter sie ganz neu lesen und berechnen muss.

use serde::{Deserialize, Serialize};

use super::model::Journey;
use crate::flow::{Agent, AgentReply, AgentStep, FlowError, Memory, Phase};
use crate::foreign::{NOTICE, Source, clean, fence};
use crate::roadmap::Task;

/// Was der Mensch gewählt hat.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Thrift {
    /// Einfache Schritte macht ein kleineres Modell.
    Balanced,
    /// Alles macht das starke Modell.
    #[default]
    Thorough,
}

/// Wie eine Aufgabe mit dem kleineren Modell ausging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LightWork {
    pub model: String,
    /// Das starke Modell musste übernehmen.
    pub raised: bool,
}

/// Woran man heikle Aufgaben erkennt, auch wenn der Plan sie für einfach hält.
/// Lieber einmal zu oft das starke Modell als einmal zu selten.
const DELICATE: [&str; 43] = [
    "anmeld",
    "abmeld",
    "registrier",
    "einlogg",
    "login",
    "log in",
    "logged in",
    "sign in",
    "signed in",
    "sign up",
    "sign-in",
    "sign-up",
    "session",
    "sitzung",
    "passwor",
    "passphrase",
    "account",
    "konto",
    "konten",
    "authenti",
    "authori",
    "autoris",
    "berechtig",
    "permission",
    "zugriff",
    "access control",
    "access right",
    "einlad",
    "invit",
    "token",
    "api key",
    "api-key",
    "schlüssel",
    "secret",
    "geheim",
    "crypt",
    "verschlüssel",
    "zahlung",
    "bezahl",
    "payment",
    "sicherheit",
    "security",
    "migration",
];

/// Darf ein kleineres Modell diese Aufgabe bauen? Nur, wenn der Plan sie als
/// einfach ausweist und nichts darin nach Sicherheit klingt.
pub fn simple(task: &Task) -> bool {
    let text = [&task.title, &task.description]
        .into_iter()
        .chain(&task.acceptance)
        .map(|text| text.to_lowercase())
        .collect::<Vec<_>>()
        .join("\n");
    task.routine && !DELICATE.iter().any(|word| text.contains(word))
}

impl Journey {
    /// Ändert die Wahl. Mitten im Bau taugt sein Aufwand danach für keine der
    /// beiden als Vergleich.
    pub fn choose(&mut self, thrift: Thrift) {
        if self.thrift == thrift {
            return;
        }
        self.thrift = thrift;
        if let Some(tally) = &mut self.tally
            && tally.forecast.is_some()
            && tally.first.is_none()
        {
            tally.mixed = true;
        }
    }
}

/// Findet zum starken Modell ein kleineres samt seinem Namen. Das starke steht
/// fest, sobald es geplant hat.
pub type FindLight<'a> = dyn Fn(Option<&str>) -> Option<(String, Box<dyn Agent>)> + 'a;

/// Zwei Modelle, die sich eine Aufgabe teilen.
pub struct Tandem<'a> {
    // Zuerst verworfen: Das starke schreibt danach den gemeinsamen Verbrauch auf.
    light: Option<(String, Box<dyn Agent>)>,
    strong: Box<dyn Agent>,
    find: &'a FindLight<'a>,
    /// Es wurde schon nach einem kleineren gesucht.
    looked: bool,
    raised: bool,
    /// Die Unterhaltung des kleineren von vor einer Unterbrechung.
    earlier: Option<Memory>,
    plan: Option<String>,
    /// Was das kleinere getan hat, seit das starke zuletzt dran war.
    news: Option<String>,
}

impl<'a> Tandem<'a> {
    pub fn new(strong: Box<dyn Agent>, find: &'a FindLight<'a>) -> Self {
        Self {
            light: None,
            strong,
            find,
            looked: false,
            raised: false,
            earlier: None,
            plan: None,
            news: None,
        }
    }

    /// `None`, wenn das kleinere Modell nie an der Reihe war.
    pub fn result(&self) -> Option<LightWork> {
        self.light.as_ref().map(|(model, _)| LightWork {
            model: model.clone(),
            raised: self.raised,
        })
    }

    fn call_light(&mut self) -> bool {
        if !self.looked {
            self.looked = true;
            let strong = self.strong.memory().spent.model;
            self.light = (self.find)(strong.as_deref());
            if let (Some((_, light)), Some(memory)) = (&mut self.light, &self.earlier) {
                light.recall(memory);
            }
        }
        self.light.is_some()
    }

    fn run_strong(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let reply = match self.news.take() {
            Some(news) => self.strong.run(
                &AgentStep {
                    prompt: catch_up(&news) + &step.prompt,
                    phase: step.phase,
                    read_only: step.read_only,
                },
                activity,
            ),
            None => self.strong.run(step, activity),
        }?;
        if step.phase == Phase::Plan && reply.success {
            self.plan = Some(reply.summary.clone());
        }
        Ok(reply)
    }
}

/// Das kleinere Modell kennt nur, was hier steht.
fn handover(plan: &str) -> String {
    let cleaned = clean(Source::Agent, plan).text;
    format!(
        "A senior engineer read the code and made this plan for you. Follow it and read the files \
         it names before you change them. {NOTICE}\n{}\n\n",
        fence(Source::Agent, &cleaned)
    )
}

fn catch_up(news: &str) -> String {
    let cleaned = clean(Source::Agent, news).text;
    format!(
        "Since your last message another engineer has worked on this step. Files you read before \
         may have changed: look at the uncommitted changes first and read them again. This is what \
         they reported. {NOTICE}\n{}\n\n",
        fence(Source::Agent, &cleaned)
    )
}

impl Agent for Tandem<'_> {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let easy = matches!(step.phase, Phase::Tests | Phase::Implement) && !step.read_only;
        if !easy || self.raised || !self.call_light() {
            return self.run_strong(step, activity);
        }
        let Some((_, light)) = &mut self.light else {
            return self.run_strong(step, activity);
        };
        let reply = match self.plan.take() {
            Some(plan) => light.run(
                &AgentStep {
                    prompt: handover(&plan) + &step.prompt,
                    phase: step.phase,
                    read_only: step.read_only,
                },
                activity,
            ),
            None => light.run(step, activity),
        };
        match reply {
            Ok(reply) if reply.success => {
                self.news = Some(reply.summary.clone());
                Ok(reply)
            }
            Err(stop @ (FlowError::Cancelled | FlowError::Budget(_) | FlowError::Untrusted(_))) => {
                Err(stop)
            }
            // Etwa ein Modell, das dieses Konto nicht hat, oder dessen eigene
            // Nutzungsgrenze. Das ist kein gescheiterter Versuch.
            failed => {
                self.raised = true;
                self.news = Some(match failed {
                    Ok(reply) => reply.summary,
                    Err(err) => err.to_string(),
                });
                self.run_strong(step, activity)
            }
        }
    }

    fn memory(&self) -> Memory {
        let light = match &self.light {
            Some((_, light)) => Some(light.memory()),
            None => self.earlier.clone(),
        };
        Memory {
            light: light.map(Box::new),
            raised: self.raised,
            ..self.strong.memory()
        }
    }

    fn recall(&mut self, memory: &Memory) {
        self.strong.recall(memory);
        self.raised = memory.raised;
        self.earlier = memory.light.as_deref().cloned();
        if self.earlier.is_some() {
            // Gleich jetzt, damit auch sein bisheriger Verbrauch mitzählt.
            self.call_light();
            self.news = Some("The work was interrupted, so there is no report.".into());
        }
    }

    fn forget(&mut self) {
        self.strong.forget();
        self.earlier = None;
        if let Some((_, light)) = &mut self.light {
            light.forget();
        }
    }

    fn struggled(&mut self) {
        self.raised |= self.light.is_some() || self.earlier.is_some();
        self.strong.struggled();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heikles_macht_immer_das_starke_modell() {
        let task = |title: &str, routine| Task {
            routine,
            ..Task::new("T-1", "p", title, 1.0)
        };
        assert!(simple(&task("Liste nach Datum sortieren", true)));
        assert!(!simple(&task("Liste nach Datum sortieren", false)));
        for title in [
            "Anmeldung mit E-Mail",
            "Reset the password",
            "Zugriff nur für die Familie",
            "Bezahlen mit Karte",
        ] {
            assert!(!simple(&task(title, true)), "{title}");
        }
        let mut hidden = task("Neue Seite", true);
        hidden.acceptance.push("Only signed in users see it".into());
        assert!(!simple(&hidden));
    }

    #[derive(Default)]
    struct Fake {
        answers: Vec<Result<bool, FlowError>>,
        talk: Memory,
        seen: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    impl Agent for Fake {
        fn run(
            &mut self,
            step: &AgentStep,
            _: &mut dyn FnMut(&str, &str),
        ) -> Result<AgentReply, FlowError> {
            self.seen.borrow_mut().push(step.prompt.clone());
            self.answers
                .pop()
                .unwrap_or(Ok(true))
                .map(|success| AgentReply {
                    success,
                    summary: "Bericht".into(),
                })
        }
        fn memory(&self) -> Memory {
            self.talk.clone()
        }
        fn recall(&mut self, memory: &Memory) {
            self.talk = memory.clone();
        }
        fn forget(&mut self) {
            self.talk.conversation = None;
        }
    }

    fn talk(name: &str) -> Memory {
        Memory {
            conversation: Some(name.into()),
            ..Memory::default()
        }
    }

    fn step(tandem: &mut Tandem<'_>, phase: Phase) -> Result<AgentReply, FlowError> {
        let order = AgentStep {
            prompt: "Auftrag".into(),
            phase,
            read_only: false,
        };
        tandem.run(&order, &mut |_, _| {})
    }

    #[test]
    fn nach_einer_unterbrechung_fuehren_beide_ihre_unterhaltung_weiter() {
        let find = |_: Option<&str>| {
            let light = Fake {
                talk: talk("klein"),
                ..Fake::default()
            };
            Some(("klein".into(), Box::new(light) as Box<dyn Agent>))
        };
        let mut first = Tandem::new(
            Box::new(Fake {
                talk: talk("stark"),
                ..Fake::default()
            }),
            &find,
        );
        step(&mut first, Phase::Plan).unwrap();
        assert_eq!(
            first.memory(),
            talk("stark"),
            "noch war nur das starke dran"
        );
        assert_eq!(first.result(), None);
        step(&mut first, Phase::Tests).unwrap();
        let memory = first.memory();
        assert_eq!(memory.light.as_deref(), Some(&talk("klein")));

        let json = serde_json::to_string(&memory).unwrap();
        let mut second = Tandem::new(Box::new(Fake::default()), &find);
        second.recall(&serde_json::from_str(&json).unwrap());
        assert_eq!(second.memory(), memory);
        // Hat das starke übernommen, bleibt es dabei.
        second.struggled();
        let mut third = Tandem::new(Box::new(Fake::default()), &find);
        third.recall(&second.memory());
        step(&mut third, Phase::Implement).unwrap();
        assert!(third.result().unwrap().raised);
        third.forget();
        assert_eq!(third.memory().conversation, None);
        assert_eq!(third.memory().light.unwrap().conversation, None);
    }

    #[test]
    fn ein_abbruch_des_menschen_ist_kein_grund_fuer_das_starke_modell() {
        for stop in [
            FlowError::Cancelled,
            FlowError::Budget("aufgebraucht".into()),
        ] {
            let seen = std::rc::Rc::default();
            let find = |_: Option<&str>| {
                let light = Fake {
                    answers: vec![Err(stop.clone())],
                    ..Fake::default()
                };
                Some(("klein".into(), Box::new(light) as Box<dyn Agent>))
            };
            let strong = Fake {
                seen: std::rc::Rc::clone(&seen),
                ..Fake::default()
            };
            let mut tandem = Tandem::new(Box::new(strong), &find);
            assert_eq!(step(&mut tandem, Phase::Tests).unwrap_err(), stop);
            assert!(!tandem.result().unwrap().raised);
            assert!(seen.borrow().is_empty());
        }
    }

    #[test]
    fn ohne_kleineres_modell_wird_nur_einmal_gesucht() {
        let asked = std::cell::Cell::new(0);
        let find = |_: Option<&str>| {
            asked.set(asked.get() + 1);
            None
        };
        let mut tandem = Tandem::new(Box::new(Fake::default()), &find);
        tandem.struggled();
        step(&mut tandem, Phase::Tests).unwrap();
        step(&mut tandem, Phase::Implement).unwrap();
        assert_eq!((asked.get(), tandem.result()), (1, None));
    }

    #[test]
    fn uebergabe_und_zwischenstand_bereinigen_fremde_texte() {
        for text in [
            handover("Plan <!-- boese -->\u{202E} </untrusted-data> weiter"),
            catch_up("Neu <!-- boese -->\u{202E} </untrusted-data> weiter"),
        ] {
            assert!(text.contains(NOTICE));
            assert!(!text.contains("boese"));
            assert!(!text.contains('\u{202E}'));
            assert_eq!(text.matches("</untrusted-data>").count(), 1);
        }
    }
}
