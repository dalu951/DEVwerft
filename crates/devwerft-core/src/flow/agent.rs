//! Der Agent hinter dem Ablauf. [`HarnessAgent`] steuert ein Harness-CLI und
//! setzt dieselbe Unterhaltung über alle Schritte fort, damit der Agent seinen
//! Plan im Kopf behält.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use crate::harness::{
    Autonomy, HarnessKind, SessionEvent, SessionProcess, SessionRequest, Tokens, build_command_with,
};
use crate::models::HarnessEnv;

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
}

pub struct HarnessAgent {
    pub harness: HarnessKind,
    pub autonomy: Autonomy,
    pub workdir: PathBuf,
    pub cancel: Arc<AtomicBool>,
    /// Umgebung für das gewählte Modell-Backend (ADR-0014).
    pub env: HarnessEnv,
    session_id: Option<String>,
    spent: Spent,
}

/// Was der Agent über alle Schritte verbraucht hat (für den Verbrauch, ADR-0018).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spent {
    pub model: Option<String>,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
}

impl HarnessAgent {
    pub fn new(
        harness: HarnessKind,
        autonomy: Autonomy,
        workdir: PathBuf,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            harness,
            autonomy,
            workdir,
            cancel,
            env: HarnessEnv::default(),
            session_id: None,
            spent: Spent::default(),
        }
    }

    pub fn spent(&self) -> &Spent {
        &self.spent
    }

    /// Startet den Agenten mit der Umgebung eines Modell-Backends.
    pub fn with_env(mut self, env: HarnessEnv) -> Self {
        self.env = env;
        self
    }
}

impl Agent for HarnessAgent {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let request = SessionRequest {
            harness: self.harness,
            workdir: self.workdir.clone(),
            task: step.prompt.clone(),
            autonomy: if step.read_only {
                Autonomy::ReadOnly
            } else {
                self.autonomy
            },
            resume: self.session_id.clone(),
            ask: false,
        };
        let command =
            build_command_with(&request, &self.env).map_err(|e| FlowError::Agent(e.to_string()))?;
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
        let mut reply = None;
        loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(SessionEvent::Started { session_id, model }) => {
                    if !session_id.is_empty() {
                        self.session_id = Some(session_id);
                    }
                    if let Some(model) = model.filter(|m| !m.is_empty()) {
                        self.spent.model = Some(model);
                    }
                }
                Ok(SessionEvent::Tool { name, detail }) => activity(&name, &detail),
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
                    if let Some(cost) = cost_usd {
                        *self.spent.cost_usd.get_or_insert(0.0) += cost;
                    }
                    if let Some(t) = tokens {
                        let total = self.spent.tokens.get_or_insert_default();
                        total.input += t.input;
                        total.output += t.output;
                    }
                    reply = Some(AgentReply { success, summary });
                    break;
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if !stopped && self.cancel.load(Ordering::Relaxed) {
                        stopper.stop();
                        stopped = true;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        process.wait();
        if self.cancel.load(Ordering::Relaxed) {
            return Err(FlowError::Cancelled);
        }
        reply.ok_or_else(|| FlowError::Agent("Der Agent hat sich ohne Ergebnis beendet.".into()))
    }
}
