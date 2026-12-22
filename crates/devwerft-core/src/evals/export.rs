//! Markdown-Export eines Vergleichsberichts im Format aus `docs/evals/modell-backends.md`.

use std::fmt::Write;

use super::{EvalReport, RubricAverages, TaskId};

/// Formatiert `report` als kompaktes Markdown zum Kopieren oder Speichern.
pub fn export_markdown(report: &EvalReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Modell-Vergleich {}", report.id);
    let _ = writeln!(out);
    let _ = writeln!(out, "- **Datum:** {}", report.created_at);
    let _ = writeln!(out, "- **Durchgänge je Aufgabe (k):** {}", report.attempts);
    if report.cancelled {
        let _ = writeln!(out, "- **Status:** abgebrochen (Zwischenstand)");
    }
    let _ = writeln!(out);

    for (idx, contender) in report.contenders.iter().enumerate() {
        let summary = report.summary.iter().find(|s| s.contender == idx);
        let _ = writeln!(out, "## {}", contender.label);
        let _ = writeln!(out);
        if let Some(s) = summary {
            let cost = s
                .cost_usd
                .map(|c| format!("${c:.4}"))
                .unwrap_or_else(|| "–".into());
            let _ = writeln!(
                out,
                "Bestanden: {}/{} ({:.0} %) · Ø Dauer: {} s · Kosten: {cost}",
                s.passed,
                s.runs,
                s.score * 100.0,
                (s.avg_duration_ms + 500) / 1000
            );
            if let Some(r) = s.avg_rubric {
                let _ = writeln!(out, "Achsen: {}", format_rubric(r));
            }
            let _ = writeln!(out);
        }

        for task_id in &report.tasks {
            let runs: Vec<_> = report
                .results
                .iter()
                .filter(|r| r.contender == idx && r.task == *task_id)
                .collect();
            let labels = if runs.is_empty() {
                "–".to_string()
            } else {
                runs.iter()
                    .map(|r| if r.passed { "PASS" } else { "FAIL" })
                    .collect::<Vec<_>>()
                    .join(" / ")
            };
            let pass_at_k = runs.iter().any(|r| r.passed);
            let pass_all = !runs.is_empty() && runs.iter().all(|r| r.passed);
            let yn = |b: bool| if b { "ja" } else { "nein" };
            let _ = writeln!(out, "```");
            let _ = writeln!(out, "[CAPABILITY EVAL: {}]", task_code(*task_id));
            let _ = writeln!(out, "Teilnehmer: {}", contender.label);
            let _ = writeln!(
                out,
                "Läufe: {labels}  →  pass@{} = {}, pass^{} = {}",
                report.attempts,
                yn(pass_at_k),
                report.attempts,
                yn(pass_all)
            );
            if let Some(avg) = average_rubric_for(&runs) {
                let _ = writeln!(out, "Achsen: {}", format_rubric(avg));
            }
            let _ = writeln!(out, "```");
            let _ = writeln!(out);
        }
    }
    out
}

fn task_code(id: TaskId) -> &'static str {
    match id {
        TaskId::Plan => "E1 PLAN",
        TaskId::TddRed => "E2 TDD-RED",
        TaskId::TddGreen => "E3 TDD-GREEN",
        TaskId::BuildFix => "E4 BUILD-FIX",
        TaskId::Review => "E5 REVIEW",
        TaskId::Security => "E6 SECURITY",
        TaskId::Rename => "E7 RENAME",
        TaskId::Handoff => "E8 HANDOFF",
    }
}

fn format_rubric(r: RubricAverages) -> String {
    format!(
        "K {:.1} · V {:.1} · Q {:.1} · S {:.1} · E {:.1}",
        r.correctness, r.completeness, r.quality, r.security, r.efficiency
    )
}

fn average_rubric_for(runs: &[&super::RunResult]) -> Option<RubricAverages> {
    let items: Vec<_> = runs.iter().filter_map(|r| r.rubric).collect();
    if items.is_empty() {
        return None;
    }
    let n = items.len() as f64;
    Some(RubricAverages {
        correctness: items.iter().map(|r| f64::from(r.correctness)).sum::<f64>() / n,
        completeness: items.iter().map(|r| f64::from(r.completeness)).sum::<f64>() / n,
        quality: items.iter().map(|r| f64::from(r.quality)).sum::<f64>() / n,
        security: items.iter().map(|r| f64::from(r.security)).sum::<f64>() / n,
        efficiency: items.iter().map(|r| f64::from(r.efficiency)).sum::<f64>() / n,
    })
}
