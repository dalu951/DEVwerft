//! Der Agent hinter dem Ablauf. [`HarnessAgent`] steuert ein Harness-CLI und
//! setzt dieselbe Unterhaltung über alle Schritte fort, damit der Agent seinen
//! Plan im Kopf behält.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::attachments::Attached;
use crate::harness::{
    Autonomy, HarnessKind, SessionEvent, SessionProcess, SessionRequest, Tokens,
    build_command_with, effective_autonomy, own_cost,
};
use crate::history::Meter;
use crate::models::HarnessEnv;

use serde::{Deserialize, Serialize};

use super::progress::Memory;
use super::{FlowError, Phase};

pub struct AgentStep {
    pub phase: Phase,
    pub prompt: String,
    /// Nur lesen, nichts ändern (Planung).
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentReply {
    pub success: bool,
    /// Die Schlussantwort des Agenten.
    pub summary: String,
}

pub trait Agent {
    /// Führt einen Schritt aus. `activity` bekommt jeden Arbeitsschritt
    /// (Werkzeug und Detail) mit, solange der Agent läuft.
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError>;

    /// Was nötig ist, um später dort weiterzumachen.
    fn memory(&self) -> Memory {
        Memory::default()
    }
    /// Setzt mit dem nächsten Schritt eine frühere Unterhaltung fort.
    fn recall(&mut self, _memory: &Memory) {}
    /// Beginnt mit dem nächsten Schritt eine neue Unterhaltung.
    fn forget(&mut self) {}
    /// Das letzte Ergebnis hat nicht gereicht, der nächste Auftrag bessert nach.
    fn struggled(&mut self) {}
}

/// Reichlich bemessen: Während ein langer Befehl läuft, meldet ein Agent nichts.
const SILENCE_LIMIT: Duration = Duration::from_secs(60 * 60);

pub struct HarnessAgent {
    pub harness: HarnessKind,
    pub autonomy: Autonomy,
    pub workdir: PathBuf,
    pub cancel: Arc<AtomicBool>,
    /// Umgebung für das gewählte Modell-Backend (ADR-0014).
    pub env: HarnessEnv,
    /// Ohne jedes Lebenszeichen gilt der Agent nach dieser Zeit als hängen
    /// geblieben.
    pub patience: Duration,
    /// Bilder und Dateien zum Auftrag (ADR-0065).
    attachments: Attached,
    session_id: Option<String>,
    spent: Spent,
    /// Kosten früherer Unterhaltungen, siehe [`Agent::forget`].
    closed: f64,
    meter: Meter,
}

/// Was der Agent über alle Schritte verbraucht hat (für den Verbrauch, ADR-0018).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub model: Option<String>,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
}

impl Spent {
    /// Rechnet den Verbrauch eines zweiten Agenten dazu. Der Name des Modells
    /// bleibt.
    pub fn join(&mut self, other: &Spent) {
        if let Some(cost) = other.cost_usd {
            *self.cost_usd.get_or_insert(0.0) += cost;
        }
        if let Some(t) = other.tokens {
            let total = self.tokens.get_or_insert_default();
            total.input += t.input;
            total.output += t.output;
        }
    }

    /// Zählt einen Schritt dazu und liefert, was er selbst gekostet hat.
    /// `closed` steckt schon in der Summe, gehört aber zu früheren
    /// Unterhaltungen.
    fn add(
        &mut self,
        harness: HarnessKind,
        closed: f64,
        reported: Option<f64>,
        tokens: Option<Tokens>,
    ) -> Option<f64> {
        let own = own_cost(
            harness.sums_cost(false),
            self.cost_usd.map(|sum| (sum - closed).max(0.0)),
            reported,
        );
        if let Some(cost) = own {
            *self.cost_usd.get_or_insert(0.0) += cost;
        }
        if let Some(t) = tokens {
            let total = self.tokens.get_or_insert_default();
            total.input += t.input;
            total.output += t.output;
        }
        own
    }
}

/// Ohne Freigaben scheitert jeder Testlauf des Agenten. Echte Modelle versuchen
/// es sonst immer wieder und berichten dem Menschen von ungeprüften Tests.
const NO_COMMANDS: &str = "\
You cannot run tests, builds or installs in this session; such commands are declined. Do not try \
them, even if other instructions ask for it. Devwerft runs all checks right after this step and \
gives you the output if something fails. So read your tests once more against the code before you \
finish, especially regular expressions, ordering and fixture data. This replaces every other \
instruction to run or verify something. Generated files that the product or its tests need must \
come from a `pretest` or `prebuild` script, which Devwerft runs too. In your reply describe only \
what you changed: no sentence about tests having been run, not run or unconfirmed.";

/// Der ECC-Hook „GateGuard“ weist jede erste Änderung zurück, bis der Agent
/// Fakten nachliefert. Planen, Tests zuerst und Prüfen übernimmt hier schon der
/// Ablauf. Wer Befehle ausführen darf, behält ihn: Er bremst auch gefährliche.
fn quiet_guard(mut env: HarnessEnv, harness: HarnessKind, autonomy: Autonomy) -> HarnessEnv {
    if harness == HarnessKind::Claude && autonomy != Autonomy::Autonomous {
        env.set.push(("ECC_GATEGUARD".into(), "off".into()));
    }
    env
}

/// Manche eigenen Modelle verdoppeln Werkzeugnamen („Read.Read“) und halten
/// danach alle Werkzeuge für abgeschaltet.
const EXACT_TOOLS: &str = "\
Call tools by their exact name, for example `Read`, never `Read.Read`. If a call fails with \"No \
such tool available\", the name was misspelled: repeat it with the exact name. Your tools stay \
available for the whole session.";

/// Claude Code mit fremdem Modell bekommt den Hinweis zu Werkzeugnamen.
fn with_tool_names(prompt: String, env: &HarnessEnv) -> String {
    if env.guesses_cost() {
        format!("{prompt}\n\n{EXACT_TOOLS}")
    } else {
        prompt
    }
}

fn with_limits(prompt: &str, autonomy: Autonomy) -> String {
    match autonomy {
        Autonomy::Careful => format!("{prompt}\n\n{NO_COMMANDS}"),
        Autonomy::ReadOnly | Autonomy::Autonomous => prompt.to_string(),
    }
}

impl HarnessAgent {
    /// `meter` prüft vor jedem Schritt das Budget und schreibt den Verbrauch auf.
    pub fn new(
        harness: HarnessKind,
        autonomy: Autonomy,
        workdir: PathBuf,
        cancel: Arc<AtomicBool>,
        meter: Meter,
    ) -> Self {
        Self {
            harness,
            autonomy,
            workdir,
            cancel,
            env: HarnessEnv::default(),
            patience: SILENCE_LIMIT,
            attachments: Attached::default(),
            session_id: None,
            spent: Spent::default(),
            closed: 0.0,
            meter,
        }
    }

    pub fn spent(&self) -> &Spent {
        &self.spent
    }

    /// Der Agent bekommt die Dateien mit dem ersten Schritt und wird in jedem
    /// weiteren an sie erinnert.
    pub fn with_attachments(mut self, attachments: Attached) -> Self {
        self.attachments = attachments;
        self
    }

    /// Startet den Agenten mit der Umgebung eines Modell-Backends.
    pub fn with_env(mut self, env: HarnessEnv) -> Self {
        if let Some(model) = &env.model {
            self.meter.uses(model);
        }
        self.env = env;
        self
    }
}

impl Agent for HarnessAgent {
    fn memory(&self) -> Memory {
        Memory {
            conversation: self.session_id.clone(),
            spent: self.spent.clone(),
            ..Memory::default()
        }
    }

    fn recall(&mut self, memory: &Memory) {
        self.session_id.clone_from(&memory.conversation);
        self.spent.clone_from(&memory.spent);
    }

    fn forget(&mut self) {
        self.session_id = None;
        // Die nächste Unterhaltung meldet ihre Kosten wieder ab null.
        self.closed = self.spent.cost_usd.unwrap_or_default();
    }

    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let autonomy = if step.read_only {
            Autonomy::ReadOnly
        } else {
            effective_autonomy(self.harness, self.autonomy, &self.env, &self.workdir)
        };
        let request = SessionRequest {
            harness: self.harness,
            workdir: self.workdir.clone(),
            task: with_tool_names(with_limits(&step.prompt, autonomy), &self.env),
            autonomy,
            resume: self.session_id.clone(),
            ask: false,
            steerable: false,
            attachments: Attached {
                shown: self.session_id.is_some(),
                ..self.attachments.clone()
            },
        };
        let command = build_command_with(
            &request,
            &quiet_guard(self.env.clone(), self.harness, autonomy),
        )
        .map_err(|e| FlowError::Agent(e.to_string()))?;
        self.meter
            .allow()
            .map_err(|stop| FlowError::Budget(stop.to_string()))?;
        // `start_command` prüft selbst; hier nur, damit der Grund erkennbar bleibt.
        crate::trust::check(&command.workdir).map_err(|e| FlowError::Untrusted(e.to_string()))?;
        let (tx, rx) = mpsc::channel();
        let process = SessionProcess::start_command(&command, move |e| {
            let _ = tx.send(e);
        })
        .map_err(|err| {
            FlowError::Agent(match err.kind() {
                std::io::ErrorKind::NotFound => {
                    format!(
                        "{} ist nicht installiert oder nicht im PATH.",
                        self.harness.label()
                    )
                }
                _ => format!("Der Agent konnte nicht gestartet werden: {err}"),
            })
        })?;
        let stopper = process.stopper();
        let mut stopped = false;
        let mut silent = false;
        let mut heard = Instant::now();
        let mut reply = None;
        let mut limit = None;
        loop {
            let event = rx.recv_timeout(Duration::from_millis(200));
            if event.is_ok() {
                heard = Instant::now();
            }
            match event {
                Ok(SessionEvent::Started { session_id, model }) => {
                    if !session_id.is_empty() {
                        self.session_id = Some(session_id);
                    }
                    if let Some(model) = model.filter(|m| !m.is_empty()) {
                        self.meter.uses(&model);
                        self.spent.model = Some(model);
                    }
                }
                Ok(SessionEvent::Tool { name, detail }) => activity(&name, &detail),
                Ok(SessionEvent::Limit { until }) => limit = Some(until),
                Ok(SessionEvent::Finished {
                    success,
                    summary,
                    session_id,
                    cost_usd,
                    tokens,
                }) => {
                    if let Some(id) = session_id.filter(|id| !id.is_empty()) {
                        self.session_id = Some(id);
                    }
                    let own = self.spent.add(self.harness, self.closed, cost_usd, tokens);
                    self.meter.add_for(step.phase, own, tokens);
                    reply = Some(match limit {
                        Some(until) => Err(FlowError::Limit {
                            message: summary,
                            until,
                        }),
                        None => Ok(AgentReply { success, summary }),
                    });
                    break;
                }
                Ok(SessionEvent::Quota { windows }) => self.meter.quota(windows),
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    silent |= !stopped && heard.elapsed() > self.patience;
                    if !stopped && (silent || self.cancel.load(Ordering::Relaxed)) {
                        stopper.stop();
                        stopped = true;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        process.wait_or_stop(&self.cancel);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(FlowError::Cancelled);
        }
        if silent {
            return Err(FlowError::Agent(format!(
                "Der Agent hat sich {} Minuten lang nicht gemeldet und wurde beendet.",
                self.patience.as_secs().div_ceil(60)
            )));
        }
        reply.unwrap_or_else(|| {
            Err(FlowError::Agent(
                "Der Agent hat sich ohne Ergebnis beendet.".into(),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fortgesetzte_schritte_zaehlen_nur_einmal() {
        let mut spent = Spent::default();
        let tokens = Some(Tokens {
            input: 10,
            output: 2,
        });
        // Claude Code meldet bei `--resume` die Summe der ganzen Unterhaltung.
        for reported in [0.26, 0.53, 0.82] {
            spent.add(HarnessKind::Claude, 0.0, Some(reported), tokens);
        }
        assert!((spent.cost_usd.unwrap() - 0.82).abs() < 1e-9);
        assert_eq!(spent.tokens.unwrap().input, 30);
        // Eine neue Unterhaltung beginnt wieder bei null, auch wenn sie teurer ist.
        let own = spent.add(HarnessKind::Claude, 0.82, Some(1.0), tokens);
        assert_eq!(own, Some(1.0));
        assert!((spent.cost_usd.unwrap() - 1.82).abs() < 1e-9);
    }

    #[test]
    fn gateguard_ruht_nur_ohne_befehle() {
        let off = |harness, autonomy| {
            quiet_guard(HarnessEnv::default(), harness, autonomy)
                .set
                .contains(&("ECC_GATEGUARD".into(), "off".into()))
        };
        assert!(off(HarnessKind::Claude, Autonomy::Careful));
        assert!(off(HarnessKind::Claude, Autonomy::ReadOnly));
        assert!(!off(HarnessKind::Claude, Autonomy::Autonomous));
        assert!(!off(HarnessKind::Codex, Autonomy::Careful));
    }

    #[test]
    fn vorsichtige_agenten_wissen_dass_devwerft_prueft() {
        assert!(with_limits("Baue", Autonomy::Careful).starts_with("Baue\n\nYou cannot run tests"));
        assert_eq!(with_limits("Baue", Autonomy::Autonomous), "Baue");
        assert_eq!(with_limits("Plane", Autonomy::ReadOnly), "Plane");
    }

    #[test]
    fn nur_eigene_modelle_bekommen_den_hinweis_zu_werkzeugnamen() {
        let mut env = HarnessEnv::default();
        assert_eq!(with_tool_names("Baue".into(), &env), "Baue");
        env.put("ANTHROPIC_BASE_URL", "http://192.168.1.20:8096");
        assert!(with_tool_names("Baue".into(), &env).contains("never `Read.Read`"));
    }
}
