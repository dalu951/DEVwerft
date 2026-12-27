//! Was ein Produkt voraussichtlich kostet und was es bisher gekostet hat
//! (ADR-0111). Geschätzt wird immer eine Spanne: aus eigenen früheren Produkten
//! mit demselben Agenten und Modell, sonst grob nach zwei echten Probeläufen.

use serde::{Deserialize, Serialize};

use super::{Journey, ProductPicture};
use crate::harness::HarnessKind;
use crate::history::{BudgetBlock, BudgetScope, BudgetStop, BudgetUnit};
use crate::logins::Login;

/// So viele frühere Produkte zählen, die neuesten zuerst.
const RECENT: usize = 5;
/// Planung und Endkontrolle fallen bei jedem Produkt an, zusammen etwa so viel
/// wie zwei Funktionen.
const FIXED_PARTS: u32 = 2;

/// Wie der Anbieter abrechnet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Billing {
    /// Jeder Auftrag kostet Geld.
    Usage,
    /// Ein Abo. Gemeldete Dollar wären hier nur ein Rechenwert.
    Plan,
    /// Ein Modell auf eigenen Geräten.
    Own,
    Unknown,
}

impl From<Login> for Billing {
    fn from(login: Login) -> Self {
        match login {
            Login::ApiKey | Login::Cloud => Self::Usage,
            Login::ClaudePlan
            | Login::ChatGpt
            | Login::KimiPlan
            | Login::AlibabaPlan
            | Login::QwenAccount
            | Login::GoogleAccount => Self::Plan,
            Login::OwnServer => Self::Own,
            Login::Unknown => Self::Unknown,
        }
    }
}

/// Von wenig bis viel. Minuten oder Cent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from: u64,
    pub to: u64,
}

/// Wo der Bau der ersten Fassung anhält und fragt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "unit", content = "max", rename_all = "kebab-case")]
pub enum Limit {
    Cents(u64),
    Minutes(u64),
}

impl Limit {
    pub fn check(self) -> Result<Self, String> {
        match self {
            Self::Cents(0) | Self::Minutes(0) => {
                Err("Die Grenze muss größer als null sein.".into())
            }
            _ => Ok(self),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forecast {
    pub billing: Billing,
    pub minutes: Span,
    /// `None`, wenn Geld keine Rolle spielt oder es keinen Anhalt gibt.
    pub cents: Option<Span>,
    /// Aus so vielen eigenen Produkten. Null heißt grob geschätzt.
    pub learned_from: usize,
    /// Vorschlag für eine Grenze, mit Luft über der Spanne.
    pub limit: Limit,
}

/// Schätzung und das Modell, für das sie gilt.
pub type Estimate = (Forecast, Option<String>);

/// Was wirklich gebraucht wurde. Pausen und Wartezeiten zählen nicht.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effort {
    pub seconds: u64,
    /// `None`, wenn der Agent keine Kosten meldet.
    pub cents: Option<u64>,
}

/// Mit wem gebaut wird. Andere Agenten und Modelle sind anders schnell und teuer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Builder {
    pub harness: HarnessKind,
    /// Das eingestellte Modell, `None` bei der eigenen Vorgabe des Agenten.
    pub model: Option<String>,
    pub billing: Billing,
}

/// Aufwand der ersten Fassung, am Weg gespeichert.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    /// Arbeitszeit bis zur ersten Fassung.
    #[serde(default)]
    pub seconds: u64,
    /// Die Schätzung vom Baubeginn. Sie ändert sich danach nicht mehr.
    #[serde(default)]
    pub forecast: Option<Forecast>,
    #[serde(default)]
    pub model: Option<String>,
    /// Wünsche, die noch vor der ersten Fassung dazukamen.
    #[serde(default)]
    pub wishes: u32,
    #[serde(default)]
    pub limit: Option<Limit>,
    /// Steht fest, sobald die erste Fassung fertig ist.
    #[serde(default)]
    pub first: Option<Effort>,
}

impl Tally {
    /// Ist die Grenze erreicht? Nach der ersten Fassung gilt sie nicht mehr,
    /// sonst hielte sie irgendwann die tägliche Pflege an.
    pub fn check(&self, spent: Effort) -> Result<(), BudgetStop> {
        let Some(limit) = self.limit.filter(|_| self.first.is_none()) else {
            return Ok(());
        };
        let (unit, spent, limit) = match limit {
            Limit::Cents(max) => (
                BudgetUnit::Usd,
                spent.cents.unwrap_or_default() as f64 / 100.0,
                max as f64 / 100.0,
            ),
            Limit::Minutes(max) => (BudgetUnit::Minutes, (spent.seconds / 60) as f64, max as f64),
        };
        if spent < limit {
            return Ok(());
        }
        Err(BudgetStop::Exceeded(BudgetBlock {
            scope: BudgetScope::Product,
            unit,
            spent,
            limit,
        }))
    }
}

fn parts(picture: &ProductPicture) -> u32 {
    picture.features.len().max(1) as u32
}

/// Schätzung für ein Produkt mit `parts` Funktionen.
pub fn forecast(parts: u32, by: &Builder, earlier: &[Journey]) -> Forecast {
    let mut known: Vec<(&Journey, Effort, f64)> = earlier
        .iter()
        .filter(|j| j.harness == by.harness)
        .filter_map(|j| {
            let tally = j.tally.as_ref().filter(|t| t.model == by.model)?;
            let units = self::parts(j.picture.as_ref()?) + tally.wishes + FIXED_PARTS;
            Some((j, tally.first?, f64::from(units)))
        })
        .collect();
    known.sort_by_key(|(j, ..)| std::cmp::Reverse(j.created));
    known.truncate(RECENT);
    let units = f64::from(parts + FIXED_PARTS);
    let learn = |amounts: Vec<f64>| {
        let (low, high) = amounts
            .iter()
            .fold((f64::MAX, 0.0_f64), |(l, h), a| (l.min(*a), h.max(*a)));
        // Ein einzelnes Produkt sagt wenig über das nächste.
        let (less, more) = if amounts.len() == 1 {
            (0.6, 1.6)
        } else {
            (0.8, 1.25)
        };
        (high > 0.0).then_some((low * units * less, high * units * more))
    };
    let n = f64::from(parts);
    let times = known.iter().map(|(_, e, u)| e.seconds as f64 / 60.0 / u);
    let time = learn(times.collect());
    let learned_from = if time.is_some() { known.len() } else { 0 };
    let minutes = time.unwrap_or_else(|| {
        // Zwei Probeläufe mit Claude Sonnet: 33 Minuten und 7,92 $ für 5 von 8
        // Schritten, 73 Minuten und 16,87 $ für 8 von 9. Eigene Modelle sind oft
        // langsamer.
        let slow = if by.billing == Billing::Own { 3.0 } else { 1.0 };
        (15.0 + 5.0 * n, (35.0 + 15.0 * n) * slow)
    });
    let pays = matches!(by.billing, Billing::Usage | Billing::Unknown);
    let sonnet_like =
        by.harness == HarnessKind::Claude && by.model.as_ref().is_none_or(|m| m.contains("claude"));
    let costs = known
        .iter()
        .filter_map(|(_, e, u)| Some(e.cents.filter(|c| *c > 0)? as f64 / u));
    let cents = pays
        .then(|| {
            learn(costs.collect())
                .or_else(|| sonnet_like.then_some((300.0 + 140.0 * n, 800.0 + 440.0 * n)))
        })
        .flatten()
        .map(|span| rounded(span, |c| if c < 1_000.0 { 50 } else { 100 }));
    let minutes = rounded(minutes, |m| if m < 60.0 { 5 } else { 15 });
    let limit = match cents {
        Some(span) if by.billing == Billing::Usage => {
            Limit::Cents((span.to * 3 / 2).next_multiple_of(100))
        }
        _ => Limit::Minutes((minutes.to * 3 / 2).next_multiple_of(30)),
    };
    Forecast {
        billing: by.billing,
        minutes,
        cents,
        learned_from,
        limit,
    }
}

/// Eine Schätzung auf die Minute oder den Cent wäre vorgetäuscht genau.
fn rounded((from, to): (f64, f64), step: impl Fn(f64) -> u64) -> Span {
    let (down, up) = (step(from), step(to));
    Span {
        from: (from as u64 / down * down).max(down),
        to: (to.ceil() as u64).next_multiple_of(up),
    }
}

/// Je Zahl der Funktionen eine Schätzung, damit die Oberfläche beim Weglassen
/// gleich die passende zeigt. Die erste gilt für eine Funktion.
pub fn forecasts(picture: &ProductPicture, by: &Builder, earlier: &[Journey]) -> Vec<Forecast> {
    (1..=parts(picture))
        .map(|count| forecast(count, by, earlier))
        .collect()
}

impl Journey {
    /// Hält Schätzung und Modell zum Baubeginn fest.
    pub(super) fn expect(&mut self, forecast: Option<Estimate>) {
        if let (Some(tally), Some((forecast, model))) = (&mut self.tally, forecast) {
            tally.forecast = Some(forecast);
            tally.model = model;
        }
    }

    /// Zählt Arbeitszeit bis zur ersten Fassung. `true`, wenn sie gerade fertig
    /// wurde und ihr Aufwand noch festzuhalten ist.
    pub(super) fn worked(&mut self, seconds: i64) -> bool {
        let Some(tally) = self.tally.as_mut().filter(|t| t.first.is_none()) else {
            return false;
        };
        tally.seconds += u64::try_from(seconds).unwrap_or_default();
        self.released
    }

    pub(super) fn close_tally(&mut self, cents: Option<u64>) {
        if let Some(tally) = &mut self.tally {
            tally.first = Some(Effort {
                seconds: tally.seconds,
                cents,
            });
        }
    }

    /// Schätzung samt Modell für das bestätigte Bild.
    pub fn estimate(&self, by: &Builder, earlier: &[Journey]) -> Estimate {
        let count = self.picture.as_ref().map_or(1, parts);
        (forecast(count, by, earlier), by.model.clone())
    }
}
