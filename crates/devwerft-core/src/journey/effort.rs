//! Was ein Produkt voraussichtlich kostet und was es bisher gekostet hat
//! (ADR-0111). Geschätzt wird immer eine Spanne: aus eigenen früheren Produkten
//! mit demselben Agenten und Modell, sonst grob nach zwei echten Probeläufen.

use serde::{Deserialize, Serialize};

use super::overhaul::Guess;
use super::{Journey, ProductPicture, Storage, Thrift};
use crate::harness::HarnessKind;
use crate::history::{BudgetBlock, BudgetScope, BudgetStop, BudgetUnit};
use crate::logins::Login;

/// So viele frühere Produkte zählen, die ähnlichsten und neuesten zuerst.
const RECENT: usize = 8;
/// Um so viel zählt das jeweils ältere Produkt weniger. Agenten ändern sich.
const FADING: f64 = 0.85;
const EXTRA_STEPS: u32 = 2;
/// Eine große Umstellung braucht meist zwei Schritte und einen Blick auf Reste.
const OVERHAUL_STEPS: f64 = 3.0;
/// Wie viele es wirklich werden, weiß vorher niemand (ADR-0141).
const OVERHAUL_SPREAD: f64 = 0.6;
/// Weiter reicht keine Messung, danach wachsen die Schritte nicht mehr.
const MEASURED_STEPS: u32 = 9;
/// Tests und Prüfungen laufen zwischen den Aufträgen, in den Läufen rund 6 %.
const CHECKS: f64 = 1.06;
/// Sekunden und Cent für das Produktbild in den Probeläufen.
const PICTURE: (f64, f64) = (15.0, 21.0);
/// Übliche Streuung zwischen Agenten, Modellen und Rechnern.
const BETWEEN: f64 = 0.45;
/// Übliche Streuung von Produkt zu Produkt mit demselben Agenten.
const WITHIN: f64 = 0.3;
/// So viele Produkte braucht es, bis die eigene Streuung überwiegt.
const TRUST: f64 = 3.0;
/// So viel unsicherer ist „Ausgewogen“, solange kein eigenes Produkt damit fertig
/// ist. Ob es spart, weiß noch niemand, deshalb rückt nur der Rand, nicht die Mitte.
const UNTRIED: f64 = 0.3;
/// Vier von fünf Produkten sollen in der Spanne liegen.
const FOUR_OF_FIVE: f64 = 1.28;
/// Das Sechsfache oder ein Sechstel.
const FARTHEST: f64 = 1.8;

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
    /// So viele frühere Schätzungen lassen sich mit dem Ergebnis vergleichen.
    #[serde(default)]
    pub judged: usize,
    /// So viele davon trafen.
    #[serde(default)]
    pub hits: usize,
    /// „Ausgewogen“, und noch kein eigenes Produkt damit fertig (ADR-0137).
    #[serde(default)]
    pub untried: bool,
}

/// Die laufend nachgeführte Erwartung während des Baus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub minutes: Span,
    pub cents: Option<Span>,
}

/// Schätzung und mit wem gebaut wird.
pub type Estimate = (Forecast, Builder);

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
    /// `Balanced` nur, wenn es wirklich ein kleineres Modell gibt.
    pub thrift: Thrift,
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
    /// Aufwand für das Produktbild, der erste echte Messwert.
    #[serde(default)]
    pub probe: Option<Effort>,
    /// Fertige Schritte und der Aufwand bis dahin.
    #[serde(default)]
    pub steps: u32,
    #[serde(default)]
    pub reached: Option<Effort>,
    /// Steht fest, sobald die erste Fassung fertig ist.
    #[serde(default)]
    pub first: Option<Effort>,
    /// Womit gebaut wurde, vom Baubeginn.
    #[serde(default)]
    pub thrift: Thrift,
    /// Mitten im Bau umgestellt, taugt für beides nicht als Vergleich.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mixed: bool,
}

impl Tally {
    /// Lag die Schätzung richtig? `None`, wenn das niemand sagen kann, etwa weil
    /// danach noch Wünsche dazukamen.
    fn hit(&self) -> Option<bool> {
        let (guess, spent) = (self.forecast.as_ref()?, self.first?);
        if self.wishes > 0 {
            return None;
        }
        let within = |span: Span, value: f64| (span.from as f64..=span.to as f64).contains(&value);
        let money = match (guess.cents, spent.cents) {
            (Some(span), Some(cents)) => within(span, cents as f64),
            _ => true,
        };
        Some(money && within(guess.minutes, spent.seconds as f64 / 60.0))
    }

    /// Womit am Ende zu rechnen ist, wenn noch `open` Schritte offen sind. Zählt
    /// das eigene Tempo dieses Baus, sobald der erste Schritt fertig ist.
    pub fn outlook(&self, open: u32) -> Option<Outcome> {
        let (reached, forecast) = (self.reached?, self.forecast.as_ref()?);
        if self.steps == 0 || self.first.is_some() {
            return None;
        }
        let ahead = |rule: Rule, scale: f64, spent: f64, guess: Span| {
            let done = rule.until(self.steps) * scale;
            let whole = rule.whole(self.steps + open) * scale;
            // Die Schätzung vom Baubeginn ist der Ausgangspunkt.
            let middle = (guess.from.max(1) as f64 * guess.to as f64).sqrt();
            let expected = (middle / whole).ln().clamp(-FARTHEST, FARTHEST);
            let pace = seen(spent, done, f64::from(self.steps) / 2.0);
            let (off, half) = learn(expected, WITHIN, &pace.into_iter().collect::<Vec<_>>());
            let rest = whole - done;
            (
                spent + rest * (off - half).exp(),
                spent + rest * (off + half).exp(),
            )
        };
        let spent = reached.seconds as f64 / 60.0;
        let minutes = ahead(SECONDS, CHECKS / 60.0, spent, forecast.minutes);
        let cents = forecast.cents.zip(reached.cents);
        Some(Outcome {
            minutes: rounded_minutes(minutes),
            cents: cents
                .map(|(guess, spent)| rounded_cents(ahead(CENTS, 1.0, spent as f64, guess))),
        })
    }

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

/// Was die Größe eines Produkts bestimmt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Job {
    /// Funktionen, bei früheren Produkten samt der Wünsche vor der ersten Fassung.
    pub parts: u32,
    pub storage: Storage,
}

impl Job {
    fn of(picture: &ProductPicture) -> Self {
        Self {
            parts: picture.features.len().max(1) as u32,
            storage: picture.storage,
        }
    }

    /// Der Plan hat in den Probeläufen zwei bis drei Schritte mehr als Funktionen.
    fn steps(self) -> u32 {
        self.parts + EXTRA_STEPS
    }
}

/// Faustregel aus drei echten Probeläufen (ADR-0111): Planung, dann Schritte,
/// die mit wachsendem Code teurer werden. Den Abschluss hat noch kein Lauf
/// erreicht, er zählt wie ein mittlerer Schritt.
#[derive(Clone, Copy)]
struct Rule {
    planning: f64,
    step: f64,
    growth: f64,
}

const SECONDS: Rule = Rule {
    planning: 75.0,
    step: 96.0,
    growth: 71.0,
};
const CENTS: Rule = Rule {
    planning: 50.0,
    step: 53.0,
    growth: 24.0,
};

impl Rule {
    /// Planung und die ersten `done` Schritte.
    fn until(self, done: u32) -> f64 {
        let cost = |at: u32| self.step + self.growth * f64::from(at.min(MEASURED_STEPS));
        self.planning + (1..=done).map(cost).sum::<f64>()
    }

    fn whole(self, steps: u32) -> f64 {
        let until = self.until(steps);
        until + (until - self.planning) / f64::from(steps.max(1))
    }
}

/// Wie weit etwas Gemessenes von der Faustregel abwich, als Logarithmus, und
/// wie viel es für dieses Produkt zählt.
#[derive(Clone, Copy)]
struct Seen {
    off: f64,
    weight: f64,
}

fn seen(actual: f64, rule: f64, weight: f64) -> Option<Seen> {
    (actual > 0.0 && weight > 0.0).then(|| Seen {
        // Ein einzelner Ausreißer soll nicht alles verschieben.
        off: (actual / rule).ln().clamp(-FARTHEST, FARTHEST),
        weight,
    })
}

/// Lernt aus Abweichungen: Lag die Faustregel daneben, rückt die Mitte nach.
/// Lagen die Werte beieinander, wird die Spanne enger, streuten sie, wird sie
/// weiter. Ergebnis: Mitte und halbe Breite als Logarithmus.
fn learn(expected: f64, between: f64, seen: &[Seen]) -> (f64, f64) {
    let total: f64 = seen.iter().map(|s| s.weight).sum();
    let sum: f64 = seen.iter().map(|s| s.weight * (s.off - expected)).sum();
    let center = |noise: f64| {
        let left = 1.0 / (1.0 / (between * between) + total / noise);
        (expected + left * sum / noise, left)
    };
    let usual = WITHIN * WITHIN;
    let (first, _) = center(usual);
    let missed: f64 = seen
        .iter()
        .map(|s| s.weight * (s.off - first).powi(2))
        .sum();
    let noise = (TRUST * usual + missed) / (TRUST + total);
    let (middle, left) = center(noise);
    (middle, FOUR_OF_FIVE * (noise + left).sqrt())
}

/// Ein fertiges früheres Produkt und wie ähnlich es ist.
struct Past<'a> {
    journey: &'a Journey,
    tally: &'a Tally,
    job: Job,
    spent: Effort,
    same: bool,
    time: f64,
    money: f64,
}

fn past<'a>(earlier: &'a [Journey], by: &Builder, job: Job) -> Vec<Past<'a>> {
    let mut list: Vec<Past<'a>> = earlier
        .iter()
        .filter_map(|journey| {
            let tally = journey.tally.as_ref()?;
            let mut old = Job::of(journey.picture.as_ref()?);
            old.parts += tally.wishes;
            let own = |b: Billing| b == Billing::Own;
            let billing = tally.forecast.as_ref().map_or(by.billing, |f| f.billing);
            let alike = journey.harness == by.harness && tally.model == by.model;
            let same = alike && tally.thrift == by.thrift && !tally.mixed;
            // Andere Modelle sagen etwas über die Dauer, aber nichts über den Preis.
            let (time, money) = match () {
                () if own(billing) != own(by.billing) => (0.0, 0.0),
                () if same => (1.0, 1.0),
                // Dasselbe starke Modell, nur anders eingeteilt.
                () if alike => (0.3, 0.3),
                () if journey.harness == by.harness => (0.3, 0.0),
                () => (0.15, 0.0),
            };
            let kin = if old.storage == job.storage { 1.0 } else { 0.6 };
            Some(Past {
                journey,
                tally,
                job: old,
                spent: tally.first?,
                same: same && time > 0.0,
                time: time * kin,
                money: money * kin,
            })
        })
        .collect();
    list.sort_by_key(|p| (!p.same, std::cmp::Reverse(p.journey.created)));
    list.truncate(RECENT);
    for (age, past) in list.iter_mut().enumerate() {
        let fresh = FADING.powi(age as i32);
        past.time *= fresh;
        past.money *= fresh;
    }
    list
}

/// Schätzung für ein Produkt. `probe` ist der Aufwand für das Produktbild: Er
/// verrät schon vor dem ersten Produkt, wie schnell und teuer dieser Agent auf
/// diesem Rechner ist.
pub fn forecast(job: Job, by: &Builder, earlier: &[Journey], probe: Option<Effort>) -> Forecast {
    let known = past(earlier, by, job);
    let with_probe = |mut list: Vec<Seen>, actual: f64, usual: f64| {
        let total: f64 = list.iter().map(|s| s.weight).sum();
        list.extend(seen(actual, usual, 1.0 / (1.0 + 2.0 * total)));
        list
    };
    let times = known.iter().filter_map(|p| {
        let rule = SECONDS.whole(p.job.steps()) * CHECKS;
        seen(p.spent.seconds as f64, rule, p.time)
    });
    let seconds = probe.map_or(0, |p| p.seconds) as f64;
    let times = with_probe(times.collect(), seconds, PICTURE.0);
    let prices = known.iter().filter_map(|p| {
        let rule = CENTS.whole(p.job.steps());
        seen(p.spent.cents.unwrap_or(0) as f64, rule, p.money)
    });
    let paid = probe.and_then(|p| p.cents).unwrap_or(0) as f64;
    let prices = with_probe(prices.collect(), paid, PICTURE.1);

    let untried = by.thrift == Thrift::Balanced && !known.iter().any(|p| p.same);
    let span = |rule: f64, (middle, half): (f64, f64)| {
        let half = if untried {
            half.hypot(FOUR_OF_FIVE * UNTRIED)
        } else {
            half
        };
        (rule * (middle - half).exp(), rule * (middle + half).exp())
    };
    // Eigene Modelle sind meist langsamer.
    let slower = if by.billing == Billing::Own {
        2.0_f64.ln()
    } else {
        0.0
    };
    let minutes = SECONDS.whole(job.steps()) * CHECKS / 60.0;
    let minutes = rounded_minutes(span(minutes, learn(slower, BETWEEN, &times)));
    let pays = matches!(by.billing, Billing::Usage | Billing::Unknown);
    // Ohne jeden gemeldeten Preis gilt die Faustregel nur für Claude.
    let claude =
        by.harness == HarnessKind::Claude && by.model.as_ref().is_none_or(|m| m.contains("claude"));
    let cents = (pays && (claude || !prices.is_empty()))
        .then(|| rounded_cents(span(CENTS.whole(job.steps()), learn(0.0, BETWEEN, &prices))));
    let limit = match cents {
        Some(span) if by.billing == Billing::Usage => {
            Limit::Cents((span.to * 3 / 2).next_multiple_of(100))
        }
        _ => Limit::Minutes((minutes.to * 3 / 2).next_multiple_of(30)),
    };
    let judged = known
        .iter()
        .filter(|p| p.same)
        .filter_map(|p| p.tally.hit());
    let judged: Vec<bool> = judged.collect();
    Forecast {
        billing: by.billing,
        minutes,
        cents,
        learned_from: known.iter().filter(|p| p.same).count(),
        limit,
        judged: judged.len(),
        hits: judged.iter().filter(|hit| **hit).count(),
        untried,
    }
}

fn rounded_minutes(span: (f64, f64)) -> Span {
    rounded(span, |m| if m < 60.0 { 5 } else { 15 })
}

fn rounded_cents(span: (f64, f64)) -> Span {
    rounded(span, |c| if c < 1_000.0 { 50 } else { 100 })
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
pub fn forecasts(journey: &Journey, by: &Builder, earlier: &[Journey]) -> Vec<Forecast> {
    let Some(picture) = &journey.picture else {
        return Vec::new();
    };
    let whole = Job::of(picture);
    (1..=whole.parts)
        .map(|parts| forecast(Job { parts, ..whole }, by, earlier, journey.probe()))
        .collect()
}

impl Journey {
    /// Hält Schätzung, Modell und Einteilung zum Baubeginn fest.
    pub(super) fn expect(&mut self, forecast: Option<Estimate>) {
        if let (Some(tally), Some((forecast, by))) = (&mut self.tally, forecast) {
            tally.forecast = Some(forecast);
            tally.model = by.model;
            tally.thrift = by.thrift;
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

    fn probe(&self) -> Option<Effort> {
        self.tally.as_ref()?.probe
    }

    /// Merkt sich, was das Verstehen der Idee gekostet hat.
    pub(super) fn probed(&mut self, seconds: i64, cents: Option<u64>) {
        if let Some(tally) = &mut self.tally {
            tally.probe = Some(Effort {
                seconds: u64::try_from(seconds).unwrap_or_default(),
                cents,
            });
        }
    }

    /// Fertige Schritte bis zur ersten Fassung.
    pub(super) fn steps(&self) -> u32 {
        self.tally.as_ref().map_or(0, |t| t.steps)
    }

    pub(super) fn stepped(&mut self) {
        if let Some(tally) = self.tally.as_mut().filter(|t| t.first.is_none()) {
            tally.steps += 1;
        }
    }

    /// Der Aufwand bis zum letzten fertigen Schritt, für die Aussicht.
    pub(super) fn reached(&mut self, cents: Option<u64>) {
        if let Some(tally) = &mut self.tally {
            tally.reached = Some(Effort {
                seconds: tally.seconds,
                cents,
            });
        }
    }

    /// Was eine große Umstellung an diesem Produkt braucht: nach dem Aufwand der
    /// ersten Fassung und nach der letzten Umstellung. Fehlt der erste, zählt
    /// `forecast`, die Schätzung für ein Produkt dieser Größe.
    pub(super) fn overhaul_guess(&self, forecast: Option<&Forecast>) -> Guess {
        let tally = self.tally.as_ref();
        let first = tally.and_then(|t| t.first);
        let last = self.overhaul.spent;
        let steps = match self.steps() {
            0 => self
                .picture
                .as_ref()
                .map_or(EXTRA_STEPS, |p| Job::of(p).steps()),
            steps => steps,
        };
        let middle = |span: Span| (span.from.max(1) as f64 * span.to as f64).sqrt();
        let guess = |rule: Rule, scale: f64, whole: Option<f64>, last: Option<f64>| {
            let step = rule.step + rule.growth * f64::from(steps.min(MEASURED_STEPS));
            let usual = (rule.planning + OVERHAUL_STEPS * step) * scale;
            let pace = whole.and_then(|w| seen(w, rule.whole(steps) * scale, 1.0));
            let before: Vec<Seen> = last.and_then(|l| seen(l, usual, 1.0)).into_iter().collect();
            let (mid, half) = learn(pace.map_or(0.0, |p| p.off), OVERHAUL_SPREAD, &before);
            (usual * (mid - half).exp(), usual * (mid + half).exp())
        };
        let whole = first
            .map(|f| f.seconds as f64 / 60.0)
            .or_else(|| forecast.map(|f| middle(f.minutes)));
        let minutes = guess(
            SECONDS,
            CHECKS / 60.0,
            whole,
            last.map(|l| l.seconds as f64 / 60.0),
        );
        let billing = forecast
            .or_else(|| tally?.forecast.as_ref())
            .map_or(Billing::Unknown, |f| f.billing);
        let price = first
            .and_then(|f| f.cents)
            .map(|c| c as f64)
            .or_else(|| forecast.and_then(|f| f.cents).map(middle))
            .filter(|_| matches!(billing, Billing::Usage | Billing::Unknown));
        let paid = last.and_then(|l| l.cents).map(|c| c as f64);
        // Bei kleinen Zahlen rundet sich die Spanne sonst weg.
        let mut minutes = rounded_minutes(minutes);
        minutes.to = minutes.to.max(2 * minutes.from);
        Guess {
            billing,
            minutes,
            cents: price.map(|whole| rounded_cents(guess(CENTS, 1.0, Some(whole), paid))),
        }
    }

    /// Schätzung samt Modell für das bestätigte Bild.
    pub fn estimate(&self, by: &Builder, earlier: &[Journey]) -> Estimate {
        let job = self.picture.as_ref().map_or(
            Job {
                parts: 1,
                storage: Storage::default(),
            },
            Job::of,
        );
        let guess = forecast(job, by, earlier, self.probe());
        (guess, by.clone())
    }
}
