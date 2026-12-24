//! Was eine Prüfung ungefähr kostet, bevor sie beginnt (ADR-0087).

use serde::Serialize;

use super::Plan;

/// Auftrag, Werkzeuge und Regeln, die jeder Lauf zusätzlich liest, samt Antwort.
const PER_RUN: u64 = 20_000;
/// Quelltext hat etwas mehr Tokens je Zeichen als Fließtext.
const BYTES_PER_TOKEN: u64 = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Estimate {
    /// So oft startet höchstens ein Agent.
    pub runs: u64,
    pub tokens: u64,
    /// `None`, wenn es für einen der Agenten noch keine Erfahrungswerte gibt.
    pub cost_usd: Option<f64>,
}

/// `rates`: Dollar je Token für jeden prüfenden Agenten, siehe
/// [`crate::history::UsageLedger::rate`].
pub fn estimate(plan: &Plan, rates: &[Option<f64>]) -> Estimate {
    let parts = plan.parts.len() as u64;
    let bytes: u64 = plan.parts.iter().map(|p| p.len() as u64).sum();
    let two = parts > 0 && rates.len() > 1;
    let mut total = Estimate {
        runs: 0,
        tokens: 0,
        cost_usd: Some(0.0),
    };
    for (i, rate) in rates.iter().enumerate() {
        // Der erste Agent führt die Portionen zusammen.
        let runs = parts + u64::from(i == 0 && parts > 1) + u64::from(two);
        let tokens = bytes / BYTES_PER_TOKEN
            + runs * PER_RUN
            + if two {
                // Der Vergleich liest höchstens eine Portion noch einmal.
                bytes.min(plan.limit as u64) / BYTES_PER_TOKEN
            } else {
                0
            };
        total.runs += runs;
        total.tokens += tokens;
        total.cost_usd = total
            .cost_usd
            .zip(*rate)
            .map(|(sum, rate)| sum + rate * tokens as f64);
    }
    total
}
