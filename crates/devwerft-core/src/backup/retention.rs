//! Welche Stände bleiben: die neuesten 10, dazu je einer für die letzten 14
//! Tage, 8 Wochen und 12 Monate. Ältere dünnen aus, damit der Platz reicht.

use std::collections::HashSet;

const NEWEST: usize = 10;
const DAY: i64 = 86_400;

/// Stände (Sekunden seit 1970), die entfernt werden können. Aus jedem Zeitraum
/// bleibt der neueste.
pub fn outdated(times: &[i64], now: i64) -> Vec<i64> {
    let mut sorted = times.to_vec();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let mut keep: HashSet<i64> = sorted.iter().take(NEWEST).copied().collect();
    for (length, count) in [(DAY, 14), (7 * DAY, 8), (30 * DAY, 12)] {
        let mut seen = HashSet::new();
        for time in &sorted {
            let slot = time.div_euclid(length);
            if now.div_euclid(length) - slot < count && seen.insert(slot) {
                keep.insert(*time);
            }
        }
    }
    sorted.into_iter().filter(|t| !keep.contains(t)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wenige_staende_bleiben_alle() {
        let times: Vec<i64> = (0..10).map(|i| i * 60).collect();
        assert!(outdated(&times, 1000 * DAY).is_empty());
    }

    #[test]
    fn stuendliche_staende_duennen_aus_und_der_neueste_bleibt() {
        let now = 20_000 * DAY + 5;
        let times: Vec<i64> = (0..24 * 400).map(|h| now - h * 3600).collect();
        let gone: HashSet<i64> = outdated(&times, now).into_iter().collect();
        let kept: Vec<i64> = times
            .iter()
            .copied()
            .filter(|t| !gone.contains(t))
            .collect();
        assert!(kept.contains(&now));
        assert!(kept.len() <= NEWEST + 14 + 8 + 12, "{}", kept.len());
        // Gestern, vor sechs Wochen und vor zehn Monaten gibt es noch etwas.
        for days in [1, 42, 300] {
            assert!(
                kept.iter()
                    .any(|t| (now - days * DAY - t).abs() <= 30 * DAY),
                "vor {days} Tagen"
            );
        }
        assert!(kept.iter().all(|t| now - t < 13 * 30 * DAY));
    }
}
