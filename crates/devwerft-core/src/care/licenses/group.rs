//! Ordnet Lizenzangaben einer von drei Gruppen zu (ADR-0131).

use serde::{Deserialize, Serialize};
use spdx::expression::{ExprNode, Operator};
use spdx::{AdditionItem, Expression, LicenseReq, ParseMode};

/// Was eine Lizenz für jemanden bedeutet, der sein Produkt weitergibt oder
/// verkauft. Die Reihenfolge zählt: Weiter hinten wiegt schwerer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LicenseGroup {
    /// Verlangt höchstens, dass Name und Lizenztext dabei sind.
    Fine,
    /// Verlangt mehr, etwa den eigenen Quellcode offenzulegen, oder verbietet etwas.
    Duties,
    /// Keine Angabe oder keine, die DEVwerft einordnen kann.
    Unclear,
}

/// Bewusst eine Liste statt „alles ohne Copyleft“: Was hier fehlt, gilt nie als
/// unproblematisch.
const FINE: &[&str] = &[
    "0BSD",
    "AFL-2.1",
    "AFL-3.0",
    "Apache-1.1",
    "Apache-2.0",
    "BSD-1-Clause",
    "BSD-2-Clause",
    "BSD-2-Clause-Patent",
    "BSD-2-Clause-Views",
    "BSD-3-Clause",
    "BSD-3-Clause-Clear",
    "BSD-Source-Code",
    "BSL-1.0",
    "BlueOak-1.0.0",
    "CC-BY-3.0",
    "CC-BY-4.0",
    "CC0-1.0",
    "CDLA-Permissive-1.0",
    "CDLA-Permissive-2.0",
    "CNRI-Python",
    "HPND",
    "ISC",
    "Libpng",
    "MIT",
    "MIT-0",
    "MIT-Modern-Variant",
    "NCSA",
    "PHP-3.01",
    "PSF-2.0",
    "PostgreSQL",
    "Python-2.0",
    "Python-2.0.1",
    "Unicode-3.0",
    "Unicode-DFS-2015",
    "Unicode-DFS-2016",
    "Unlicense",
    "WTFPL",
    "X11",
    "Zlib",
    "libpng-2.0",
    "zlib-acknowledgement",
];

/// Pflichten oder Verbote, die SPDX nicht oder nicht durchgehend als Copyleft führt.
const DUTIES: &[&str] = &[
    "Artistic-",
    "BSD-4-Clause",
    "BUSL-",
    "CC-BY-NC",
    "CC-BY-ND",
    "CC-BY-SA",
    "CDDL-",
    "CECILL-",
    "CPL-",
    "EPL-",
    "EUPL-",
    "Elastic-",
    "Hippocratic-",
    "JSON",
    "MS-RL",
    "ODbL-",
    "OFL-",
    "OSL-",
    "PolyForm-",
    "SSPL-",
];

/// Verbreitete Schreibweisen, klein geschrieben. Nur ganze Angaben, denn aus
/// „MIT mit Zusatz“ darf nicht MIT werden. „BSD“ allein fehlt mit Absicht: Eine
/// der Fassungen verlangt mehr als die anderen.
const ALIASES: &[(&str, &str)] = &[
    ("mit license", "MIT"),
    ("mit license (mit)", "MIT"),
    ("the mit license", "MIT"),
    ("the mit license (mit)", "MIT"),
    ("apache", "Apache-2.0"),
    ("apache 2", "Apache-2.0"),
    ("apache 2.0", "Apache-2.0"),
    ("apache license 2.0", "Apache-2.0"),
    ("apache license version 2.0", "Apache-2.0"),
    ("apache license, version 2.0", "Apache-2.0"),
    ("apache software license", "Apache-2.0"),
    ("apache software license 2.0", "Apache-2.0"),
    ("apache-2", "Apache-2.0"),
    ("apache2", "Apache-2.0"),
    ("3-clause bsd license", "BSD-3-Clause"),
    ("bsd 3-clause", "BSD-3-Clause"),
    ("bsd 3-clause license", "BSD-3-Clause"),
    ("new bsd license", "BSD-3-Clause"),
    ("bsd 2-clause", "BSD-2-Clause"),
    ("bsd 2-clause license", "BSD-2-Clause"),
    ("simplified bsd license", "BSD-2-Clause"),
    ("isc license", "ISC"),
    ("isc license (iscl)", "ISC"),
    ("mozilla public license 2.0 (mpl 2.0)", "MPL-2.0"),
    ("python software foundation license", "PSF-2.0"),
    ("the unlicense (unlicense)", "Unlicense"),
];

/// Die Angabe in einheitlicher Schreibweise, soweit sie eindeutig ist.
pub(super) fn tidy(stated: &str) -> String {
    let stated = stated.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = stated.to_lowercase();
    if let Some((_, id)) = ALIASES.iter().find(|(name, _)| *name == low) {
        return (*id).into();
    }
    FINE.iter()
        .find(|id| id.eq_ignore_ascii_case(&stated))
        .map_or(stated, |id| (*id).to_string())
}

fn parse(stated: &str) -> Option<Expression> {
    let mode = ParseMode {
        // Der Schrägstrich heißt nur bei Cargo sicher „oder“, siehe `sources`.
        allow_slash_as_or_operator: false,
        // Vergleicht nur Wortanfänge und ordnet manches falsch zu.
        allow_imprecise_license_names: false,
        allow_unknown: true,
        ..ParseMode::LAX
    };
    Expression::parse_mode(stated, mode).ok()
}

fn one(req: &LicenseReq) -> LicenseGroup {
    // Die Ausnahmen aus dem Verzeichnis erlauben nur zusätzlich etwas,
    // unbekannte Zusätze können auch etwas verbieten.
    if matches!(req.addition, Some(AdditionItem::Other(_))) {
        return LicenseGroup::Unclear;
    }
    let Some(id) = req.license.id() else {
        return LicenseGroup::Unclear;
    };
    if FINE.contains(&id.name) {
        LicenseGroup::Fine
    } else if id.is_copyleft() || id.is_gnu() || DUTIES.iter().any(|d| id.name.starts_with(d)) {
        LicenseGroup::Duties
    } else {
        LicenseGroup::Unclear
    }
}

/// Bei „oder“ gilt die günstigste Wahl, bei „und“ alles zusammen.
pub(super) fn group(stated: &str) -> LicenseGroup {
    let Some(expression) = parse(stated) else {
        return in_words(stated);
    };
    let mut open: Vec<LicenseGroup> = Vec::new();
    for node in expression.iter() {
        let next = match node {
            ExprNode::Req(req) => one(&req.req),
            ExprNode::Op(op) => {
                let (Some(a), Some(b)) = (open.pop(), open.pop()) else {
                    return LicenseGroup::Unclear;
                };
                match op {
                    Operator::And => a.max(b),
                    Operator::Or => a.min(b),
                }
            }
        };
        open.push(next);
    }
    match open.as_slice() {
        [LicenseGroup::Unclear] => in_words(stated),
        [only] => *only,
        _ => LicenseGroup::Unclear,
    }
}

/// Ausgeschriebenes wie „GNU General Public License v3 (GPLv3)“. Hier fallen nur
/// Pflichten auf, „unproblematisch“ kommt nie heraus.
fn in_words(stated: &str) -> LicenseGroup {
    let low = stated.to_lowercase();
    let choice = low.split(|c: char| !c.is_alphanumeric()).any(|w| w == "or");
    let gnu = ["gpl", "lgpl", "agpl"].iter().any(|g| low.starts_with(g))
        || low.contains("general public license")
        || low.contains("mozilla public license");
    if gnu && !choice {
        LicenseGroup::Duties
    } else {
        LicenseGroup::Unclear
    }
}

/// Eine Angabe, die andere Programme als SPDX-Ausdruck lesen können.
pub(in crate::care) fn is_standard(stated: &str) -> bool {
    Expression::parse_mode(
        stated,
        ParseMode {
            allow_deprecated: true,
            ..ParseMode::STRICT
        },
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::LicenseGroup::{Duties, Fine, Unclear};
    use super::*;

    #[test]
    fn die_listen_enthalten_nur_kennungen_von_spdx() {
        for id in FINE.iter().chain(ALIASES.iter().map(|(_, id)| id)) {
            let known = spdx::license_id(id).unwrap_or_else(|| panic!("{id}"));
            assert!(!FINE.contains(id) || !known.is_copyleft(), "{id}");
        }
    }

    #[test]
    fn einfache_und_zusammengesetzte_angaben() {
        for (stated, expected) in [
            ("MIT", Fine),
            ("mit", Fine),
            ("MIT License", Fine),
            ("Apache License, Version 2.0", Fine),
            ("MIT OR GPL-3.0", Fine),
            ("(MIT OR GPL-3.0-only)", Fine),
            ("MIT AND GPL-3.0-only", Duties),
            // „und“ bindet stärker als „oder“.
            ("GPL-3.0-only AND MIT OR ISC", Fine),
            ("GPL-3.0-only AND (MIT OR ISC)", Duties),
            ("Apache-2.0 WITH LLVM-exception", Fine),
            ("GPL-2.0-only WITH Classpath-exception-2.0", Duties),
            ("GPL-3.0+", Duties),
            ("LGPL-2.1-or-later", Duties),
            ("MPL-2.0", Duties),
            ("OFL-1.1", Duties),
            ("AGPL-3.0", Duties),
            ("CC-BY-NC-4.0", Duties),
            ("BUSL-1.1", Duties),
            ("GPLv3", Duties),
            ("GNU General Public License v3 (GPLv3)", Duties),
            ("MIT OR Eigenbau", Fine),
            ("MIT AND Eigenbau", Unclear),
            ("MIT AND LicenseRef-Eigenbau", Unclear),
        ] {
            assert_eq!(group(&tidy(stated)), expected, "{stated}");
        }
    }

    #[test]
    fn im_zweifel_unklar() {
        for stated in [
            "",
            "UNLICENSED",
            "SEE LICENSE IN LICENSE.md",
            "BSD",
            "Public Domain",
            "MIT mit Zusatz",
            "MIT-Eigenbau",
            "MIT/GPL-3.0",
            "Apache-2.0 WITH Commons-Clause",
            "MIT OR",
            "dual: GNU General Public License or commercial",
            "NOASSERTION",
        ] {
            assert_eq!(group(&tidy(stated)), Unclear, "{stated}");
        }
    }
}
