//! Mit welchen Agentenversionen diese App geprüft ist (ADR-0059). Die Spannen
//! stehen in `checked-versions.json` und kommen mit der App. Erweitert werden
//! sie nur nach einem Lauf von `scripts/agent-watch.mjs`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::command::HarnessKind;

/// Wie die installierte Version zu den geprüften steht. Eine Einschränkung ist
/// das nie: Ein ungeprüfter Agent startet wie jeder andere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Compat {
    Checked,
    /// Neuer als die Prüfung, oder eine Version, die nicht lesbar ist.
    Unchecked,
    /// Älter als jede geprüfte Version. Hier hilft es, den Agenten zu erneuern.
    Outdated,
}

#[derive(Debug, Deserialize)]
struct Span {
    agent: HarnessKind,
    package: String,
    from: String,
    to: String,
}

pub(super) type Version = (u64, u64, u64);

static SPANS: LazyLock<Vec<Span>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("checked-versions.json"))
        .expect("checked-versions.json ist gültig")
});

/// Das npm-Paket eines Agenten in der neuesten geprüften Fassung.
pub(crate) fn checked_package(harness: HarnessKind) -> Option<String> {
    SPANS
        .iter()
        .rfind(|span| span.agent == harness)
        .map(|span| format!("{}@{}", span.package, span.to))
}

/// Ordnet die Ausgabe von `--version` ein.
pub fn compat(harness: HarnessKind, output: &str) -> Compat {
    let spans: Vec<(Version, Version)> = SPANS
        .iter()
        .filter(|span| span.agent == harness)
        .filter_map(|span| Some((parse(&span.from)?, parse(&span.to)?)))
        .collect();
    classify(&spans, output)
}

fn classify(spans: &[(Version, Version)], output: &str) -> Compat {
    let Some(version) = parse(output) else {
        return Compat::Unchecked;
    };
    if spans
        .iter()
        .any(|(from, to)| (*from..=*to).contains(&version))
    {
        Compat::Checked
    } else if spans.iter().all(|(from, _)| version < *from) {
        Compat::Outdated
    } else {
        Compat::Unchecked
    }
}

/// Ob die Ausgabe von `--version` mindestens `wanted` nennt. Vorabversionen und
/// Unlesbares zählen nicht.
pub(super) fn at_least(output: &str, wanted: Version) -> bool {
    parse(output).is_some_and(|version| version >= wanted)
}

/// Die erste Versionsnummer im Text. Vorabversionen (`1.2.3-beta`) zählen
/// nicht, sie sind nie geprüft.
fn parse(text: &str) -> Option<Version> {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d+)\.(\d+)\.(\d+)([-+.]\w)?").expect("gültig"));
    let found = NUMBER.captures(text)?;
    if found.get(4).is_some() {
        return None;
    }
    let part = |index: usize| found[index].parse().ok();
    Some((part(1)?, part(2)?, part(3)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPANS: [(Version, Version); 2] = [((1, 10, 0), (1, 19, 6)), ((2, 4, 0), (2, 6, 7))];

    #[test]
    fn vergleicht_als_zahlen_mit_beiden_grenzen() {
        for (output, expected) in [
            ("1.10.0", Compat::Checked),
            ("opencode v1.19.6", Compat::Checked),
            ("codex-cli 1.9.9", Compat::Outdated),
            ("1.19.7", Compat::Unchecked),
            ("2.3.9", Compat::Unchecked),
            ("2.6.7 (Claude Code)", Compat::Checked),
            ("2.10.0", Compat::Unchecked),
        ] {
            assert_eq!(classify(&SPANS, output), expected, "{output}");
        }
    }

    #[test]
    fn vorabversionen_und_unlesbares_sind_ungeprueft() {
        for output in [
            "",
            "dev",
            "2.5.0-beta.1",
            "2.5.0+abc",
            "99999999999999999999.0.0",
        ] {
            assert_eq!(classify(&SPANS, output), Compat::Unchecked, "{output}");
        }
    }

    #[test]
    fn jeder_agent_hat_gueltige_spannen() {
        for kind in HarnessKind::ALL {
            let own: Vec<_> = super::SPANS.iter().filter(|s| s.agent == kind).collect();
            assert!(!own.is_empty(), "{kind:?}");
            for span in own {
                assert!(parse(&span.from).unwrap() <= parse(&span.to).unwrap());
                assert_eq!(compat(kind, &span.to), Compat::Checked);
            }
        }
    }
}
