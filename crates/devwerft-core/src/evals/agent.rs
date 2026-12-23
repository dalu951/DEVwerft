//! Der Agent, der eine Aufgabe bearbeitet. [`HarnessEvalAgent`] startet das
//! Harness-CLI mit dem Modell-Backend des Teilnehmers, genau wie eine normale
//! Sitzung, nur ohne Verlauf und mit Zeitlimit.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use super::Contender;
use crate::harness::{
    Autonomy, HarnessKind, SessionEvent, SessionProcess, SessionRequest, build_command_with,
};
use crate::history::Meter;
use crate::models::HarnessEnv;

/// Was ein Durchgang des Agenten ergeben hat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentRun {
    pub success: bool,
    /// Schlussantwort des Agenten (wird nur bewertet, nie gespeichert).
    pub reply: String,
    pub cost_usd: Option<f64>,
    pub steps: u32,
    pub failed_steps: u32,
}

/// Ein Auftrag an den Agenten.
pub struct Assignment<'a> {
    /// Position des Teilnehmers im Plan.
    pub index: usize,
    pub contender: &'a Contender,
    pub workdir: &'a Path,
    pub prompt: &'a str,
    /// Nur lesen, nichts ändern.
    pub read_only: bool,
}

pub trait EvalAgent {
    /// Richtet den Agenten für das Übungsprojekt ein, falls nötig.
    fn prepare(&self, _contender: &Contender, _workdir: &Path) -> Result<(), String> {
        Ok(())
    }

    /// Bearbeitet den Auftrag. `activity` bekommt jeden Arbeitsschritt.
    fn run(
        &self,
        job: &Assignment<'_>,
        cancel: &AtomicBool,
        activity: &mut dyn FnMut(&str),
    ) -> Result<AgentRun, String>;
}

/// Steuert echte Harnesses. `envs[i]` ist die Umgebung für Teilnehmer `i`.
pub struct HarnessEvalAgent<P>
where
    P: Fn(HarnessKind, &Path) -> Result<(), String>,
{
    pub envs: Vec<HarnessEnv>,
    pub prepare: P,
    pub timeout: Duration,
    /// Der Zähler für einen Durchgang des Teilnehmers `i` (ADR-0049).
    pub meter: Box<dyn Fn(usize, HarnessKind) -> Meter>,
    /// Gesetzt, wenn das Budget den Vergleich beendet hat.
    pub budget_stop: Mutex<Option<String>>,
}

impl<P> EvalAgent for HarnessEvalAgent<P>
where
    P: Fn(HarnessKind, &Path) -> Result<(), String>,
{
    fn prepare(&self, contender: &Contender, workdir: &Path) -> Result<(), String> {
        (self.prepare)(contender.harness, workdir)
    }

    fn run(
        &self,
        job: &Assignment<'_>,
        cancel: &AtomicBool,
        activity: &mut dyn FnMut(&str),
    ) -> Result<AgentRun, String> {
        let harness = job.contender.harness;
        let autonomy = if job.read_only && harness.supports(Autonomy::ReadOnly) {
            Autonomy::ReadOnly
        } else {
            Autonomy::Autonomous
        };
        let request = SessionRequest {
            harness,
            workdir: job.workdir.to_path_buf(),
            task: job.prompt.to_string(),
            autonomy,
            resume: None,
            // Keine Rückfragen: der Vergleich läuft ohne Menschen.
            ask: false,
            steerable: false,
            attachments: Default::default(),
        };
        let env = self.envs.get(job.index).cloned().unwrap_or_default();
        let command = build_command_with(&request, &env).map_err(|e| e.to_string())?;
        let mut meter = (self.meter)(job.index, harness);
        if let Err(stop) = meter.allow() {
            // Weitere Durchgänge würden nur als Fehlschläge der Modelle zählen.
            let message = stop.to_string();
            *self.budget_stop.lock().unwrap_or_else(|e| e.into_inner()) = Some(message.clone());
            cancel.store(true, Ordering::Relaxed);
            return Err(message);
        }
        let (tx, rx) = mpsc::channel();
        let process = SessionProcess::start_command(&command, move |e| {
            let _ = tx.send(e);
        })
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                format!(
                    "{} ist nicht installiert oder nicht im PATH.",
                    harness.label()
                )
            }
            _ => format!("Der Agent konnte nicht gestartet werden: {err}"),
        })?;
        let stopper = process.stopper();
        let started = Instant::now();
        let mut result = AgentRun::default();
        let mut finished = false;
        let mut stopped: Option<&str> = None;
        loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(SessionEvent::Started { model: Some(m), .. }) => meter.uses(&m),
                Ok(SessionEvent::Tool { name, detail }) => {
                    result.steps += 1;
                    let line = if detail.is_empty() {
                        name
                    } else {
                        format!("{name}: {detail}")
                    };
                    activity(&line);
                }
                Ok(SessionEvent::ToolFailed) => result.failed_steps += 1,
                Ok(SessionEvent::Finished {
                    success,
                    summary,
                    cost_usd,
                    tokens,
                    ..
                }) => {
                    meter.add(cost_usd, tokens);
                    result.success = success;
                    result.reply = summary;
                    result.cost_usd = cost_usd;
                    finished = true;
                    break;
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if stopped.is_none() {
                        if cancel.load(Ordering::Relaxed) {
                            stopper.stop();
                            stopped = Some("Abgebrochen.");
                        } else if started.elapsed() > self.timeout {
                            stopper.stop();
                            stopped = Some("Zeitlimit überschritten.");
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        process.wait_or_stop(cancel);
        if let Some(reason) = stopped {
            return Err(reason.to_string());
        }
        if !finished {
            return Err("Der Agent hat sich ohne Ergebnis beendet.".into());
        }
        Ok(result)
    }
}
