//! Lernschleife (ADR-0021): Devwerft zeigt, was die Agenten in einem Projekt
//! gelernt haben, und übernimmt bestätigte Erkenntnisse als Regeln in die
//! `AGENTS.md` des Projekts.
//!
//! Das Lernen selbst macht ECC (continuous-learning-v2): Hooks beobachten die
//! Sitzungen, ein Beobachter leitet daraus Erkenntnisse ab. Devwerft liest sie
//! nur über das offizielle Werkzeug von ECC aus (ADR-0003) und schaltet das
//! Lernen über die Benutzer-Einstellung von ECC ein und aus.

mod insights;
mod rules;
mod switch;

pub use insights::{Insight, InsightScope, Learning, LearningError, parse_export};
pub(crate) use rules::link_claude_md;
pub use rules::{
    AdoptedRule, Dismissed, RULES_FILE, adopt_rule, adopted_rules, read_rules_file, remove_rule,
    rule_id_for, update_rule,
};
pub use switch::{LearningSwitch, data_dir};
