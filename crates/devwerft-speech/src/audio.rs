//! Die Aufnahme im Arbeitsspeicher und ihre Umrechnung für die Erkennung.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Whisper hört nur 16.000 Werte je Sekunde.
pub const RATE: u32 = 16_000;

/// Darunter liefert das Mikrofon gar nichts, etwa weil macOS es stummschaltet.
const DEAD: f32 = 1e-5;
/// Darunter spricht niemand (rund -54 dB).
const QUIET: f32 = 0.002;

/// Nimmt auf, was das Mikrofon liefert, in einem Kanal und nur im Arbeitsspeicher.
pub struct Tape {
    samples: Mutex<Vec<f32>>,
    rate: AtomicU32,
    /// Lautstärke des letzten Stücks, als Bits eines `f32`.
    level: AtomicU32,
    limit_seconds: u32,
    full: AtomicBool,
    broken: AtomicBool,
}

impl Tape {
    pub fn new(limit_seconds: u32) -> Self {
        Self {
            samples: Mutex::default(),
            rate: AtomicU32::new(RATE),
            level: AtomicU32::new(0),
            limit_seconds,
            full: AtomicBool::new(false),
            broken: AtomicBool::new(false),
        }
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate.max(1), Ordering::Relaxed);
    }

    /// Hängt ein Stück an. Die Werte aller Kanäle stehen abwechselnd darin.
    pub fn push(&self, data: impl ExactSizeIterator<Item = f32>, channels: usize) {
        let channels = channels.max(1);
        let limit = self.limit_seconds as usize * self.rate.load(Ordering::Relaxed) as usize;
        let mut samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        let before = samples.len();
        samples.reserve(data.len() / channels);
        let (mut sum, mut seen) = (0.0, 0);
        for value in data {
            sum += value;
            seen += 1;
            if seen == channels {
                if samples.len() >= limit {
                    self.full.store(true, Ordering::Relaxed);
                    break;
                }
                samples.push(sum / channels as f32);
                (sum, seen) = (0.0, 0);
            }
        }
        if samples.len() > before {
            let level = loudness(&samples[before..]);
            self.level.store(level.to_bits(), Ordering::Relaxed);
        }
    }

    /// Das Mikrofon ist weg, etwa abgezogen. Was schon da ist, bleibt.
    pub fn mark_broken(&self) {
        self.broken.store(true, Ordering::Relaxed);
    }

    /// Ob nichts mehr dazukommt: Zeit abgelaufen oder Mikrofon weg.
    pub fn ended(&self) -> bool {
        self.full.load(Ordering::Relaxed) || self.broken.load(Ordering::Relaxed)
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn seconds(&self) -> f32 {
        let samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        samples.len() as f32 / self.rate.load(Ordering::Relaxed) as f32
    }

    /// Gibt die Aufnahme heraus. Danach ist das Band leer.
    pub fn take(&self) -> (Vec<f32>, u32) {
        let mut samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        (
            std::mem::take(&mut *samples),
            self.rate.load(Ordering::Relaxed),
        )
    }
}

fn loudness(samples: &[f32]) -> f32 {
    let power: f32 = samples.iter().map(|s| s * s).sum();
    (power / samples.len().max(1) as f32).sqrt()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    /// Nicht einmal Rauschen.
    Dead,
    Quiet,
    Something,
}

/// Ob in der Aufnahme überhaupt etwas zu hören ist. Aus Stille erfindet Whisper
/// sonst gern Sätze.
pub fn heard(samples: &[f32], rate: u32) -> Heard {
    let window = (rate as usize / 20).max(1);
    let loudest = samples.chunks(window).map(loudness).fold(0.0, f32::max);
    if loudest < DEAD {
        Heard::Dead
    } else if loudest < QUIET {
        Heard::Quiet
    } else {
        Heard::Something
    }
}

/// Nulldurchgänge des Filters je Seite.
const REACH: f64 = 12.0;

/// Rechnet auf 16.000 Werte je Sekunde um. Töne, die dabei nicht mehr
/// darstellbar sind, filtert ein Tiefpass heraus, sonst rauschen sie hinein.
pub fn resample(samples: &[f32], from: u32) -> Vec<f32> {
    if from == 0 || from == RATE || samples.is_empty() {
        return samples.to_vec();
    }
    let (from, to) = (from as usize, RATE as usize);
    // Grenzfrequenz im Verhältnis zur alten Rate.
    let cutoff = (to as f64 / from as f64).min(1.0) * 0.95;
    let side = (REACH / cutoff).ceil() as usize;
    // Der Bruchteil zwischen zwei alten Werten wiederholt sich, bei 48 kHz ist
    // es immer derselbe. Jeder Filter wird deshalb nur einmal berechnet.
    let mut filters: Vec<Option<Vec<f32>>> = vec![None; to];
    (0..samples.len() * to / from)
        .map(|i| {
            let (center, rest) = (i * from / to, i * from % to);
            let filter =
                filters[rest].get_or_insert_with(|| filter(rest as f64 / to as f64, cutoff, side));
            filter
                .iter()
                .enumerate()
                .filter_map(|(k, weight)| {
                    let at = (center + k).checked_sub(side)?;
                    Some(samples.get(at)? * weight)
                })
                .sum()
        })
        .collect()
}

/// Gewichte für `2 * side + 1` Werte um eine Stelle, die `offset` hinter dem
/// mittleren liegt (Sinc mit Hann-Fenster).
fn filter(offset: f64, cutoff: f64, side: usize) -> Vec<f32> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let reach = side as f64 + 1.0;
    let weights: Vec<f64> = (0..=2 * side)
        .map(|k| {
            let x = k as f64 - side as f64 - offset;
            let angle = PI * x * cutoff;
            let sinc = if angle.abs() < 1e-9 {
                1.0
            } else {
                angle.sin() / angle
            };
            sinc * (FRAC_PI_2 * x / reach).cos().powi(2)
        })
        .collect();
    let sum: f64 = weights.iter().sum();
    weights.iter().map(|w| (w / sum) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32, rate: u32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|i| 0.5 * (std::f32::consts::TAU * hertz * i as f32 / rate as f32).sin())
            .collect()
    }

    #[test]
    fn sprache_bleibt_und_zu_hohe_toene_verschwinden() {
        for rate in [44_100, 48_000, 96_000] {
            let kept = resample(&tone(1000.0, rate, 1.0), rate);
            assert!((kept.len() as i64 - 16_000).abs() <= 1, "{}", kept.len());
            let expected = tone(1000.0, RATE, 1.0);
            for i in 200..15_800 {
                assert!((kept[i] - expected[i]).abs() < 0.01, "{rate} {i}");
            }
            // 11 kHz erschiene ohne Filter als 5 kHz.
            let gone = resample(&tone(11_000.0, rate, 1.0), rate);
            assert!(loudness(&gone[200..15_800]) < 0.005, "{rate}");
        }
    }

    #[test]
    fn langsame_mikrofone_werden_hochgerechnet() {
        // Freisprecheinrichtungen über Bluetooth liefern oft nur 8 kHz.
        let out = resample(&tone(1000.0, 8000, 1.0), 8000);
        let expected = tone(1000.0, RATE, 1.0);
        for i in 400..15_600 {
            assert!((out[i] - expected[i]).abs() < 0.02, "{i}");
        }
        assert!(resample(&[], 48_000).is_empty());
    }

    #[test]
    fn unterscheidet_stumm_still_und_sprache() {
        assert_eq!(heard(&[0.0; 16_000], RATE), Heard::Dead);
        assert_eq!(heard(&[], RATE), Heard::Dead);
        assert_eq!(heard(&vec![0.0005; 16_000], RATE), Heard::Quiet);
        let mut word = vec![0.0; 48_000];
        word.extend(tone(300.0, RATE, 0.2));
        assert_eq!(heard(&word, RATE), Heard::Something);
    }

    #[test]
    fn mischt_kanaele_und_haelt_die_grenze() {
        let tape = Tape::new(1);
        tape.set_rate(4);
        tape.push([1.0, 0.0, 0.5, 0.5].into_iter(), 2);
        assert_eq!(tape.seconds(), 0.5);
        assert!(tape.level() > 0.4 && !tape.ended());
        tape.push([0.0; 8].into_iter(), 2);
        assert!(tape.ended());
        assert_eq!(tape.take(), (vec![0.5, 0.5, 0.0, 0.0], 4));
        assert_eq!(tape.seconds(), 0.0);
    }
}
