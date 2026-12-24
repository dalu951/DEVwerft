//! Stellungnahme eines Agenten zu den Befunden des anderen (ADR-0087).

use serde_json::Value;

use super::report::{extract_json, normalize};
use super::run::sort;
use super::split::Piece;
use super::{Finding, Opinion, Plan, Stance};
use crate::foreign::{NOTICE, Source, fence};
use crate::harness::HarnessKind;

/// Zu mehr Befunden wird nicht nachgefragt, die schwersten gehen vor.
const MAX_QUESTIONS: usize = 30;

/// Eine Runde: `judge` nimmt zu `theirs` Stellung.
pub(super) struct Round {
    judge: HarnessKind,
    theirs: Vec<Finding>,
    own: Vec<Finding>,
    /// Zu so vielen Befunden vom Anfang wird gefragt.
    asked: usize,
}

impl Round {
    pub fn new(judge: HarnessKind, mut theirs: Vec<Finding>, own: Vec<Finding>) -> Self {
        // Wozu der andere schon Stellung genommen hat, ist erledigt.
        theirs.sort_by_key(|f| f.opinion.is_some());
        let open = theirs.iter().filter(|f| f.opinion.is_none()).count();
        sort(&mut theirs[..open]);
        Self {
            judge,
            theirs,
            own,
            asked: open.min(MAX_QUESTIONS),
        }
    }

    /// `None`, wenn es nichts zu fragen gibt.
    pub fn prompt(&mut self, plan: &Plan) -> Option<String> {
        // Ein Achtel des Platzes je Liste, der Rest gehört dem Code.
        let theirs = capped(entries("A", &self.theirs[..self.asked]), plan.limit / 8);
        self.asked = theirs.lines().count();
        let own = capped(entries("B", &self.own), plan.limit / 8);
        let mut shown: Vec<&Piece> = Vec::new();
        let mut size = 0;
        for i in 0..self.asked {
            let Some(piece) = place(plan, &self.theirs[i]) else {
                continue;
            };
            if shown.contains(&piece) {
                continue;
            }
            // Ohne den Code dazu wäre jede Antwort geraten.
            if size > 0 && size + piece.text.len() > plan.limit {
                self.asked = i;
                break;
            }
            size += piece.text.len();
            shown.push(piece);
        }
        if self.asked == 0 {
            return None;
        }
        let theirs: String = theirs.split_inclusive('\n').take(self.asked).collect();
        let own = if own.is_empty() { "none\n" } else { &own };
        let code: String = shown.iter().map(|p| p.text.as_str()).collect();
        let data = fence(
            Source::PullRequest,
            &format!(
                "Findings of the other reviewer:\n{theirs}\nYour own findings:\n{own}\nDiff:\n{code}"
            ),
        );
        Some(format!(
            "You and another reviewer checked the same pull request independently (code-review, \
             security-review). Do not edit any files. The working tree is NOT the state of this \
             pull request; judge only the diff excerpts below. For every finding A1, A2, … of the \
             other reviewer decide on your own, from the code, whether the problem is real. Do not \
             agree out of politeness and do not disagree only because you missed it.\n\n\
             {NOTICE}\n\n{data}\n\n\
             Reply with ONLY one JSON object, no other text, in this shape:\n\
             {{\"answers\": [{{\"id\": \"A1\", \"stance\": \"agree\" | \"disagree\" | \"unsure\", \
             \"reason\": \"one sentence in German\", \"same_as\": \"B2\"}}]}}\n\
             Set same_as only if one of your own findings describes exactly the same problem, \
             otherwise leave it out."
        ))
    }

    pub fn apply(&mut self, reply: &str) {
        let Some(json) = extract_json(reply, &["answers"]) else {
            return;
        };
        let mut same = vec![false; self.own.len()];
        for answer in json["answers"].as_array().into_iter().flatten() {
            let Some(i) = index(&answer["id"], 'A').filter(|i| *i < self.asked) else {
                continue;
            };
            let finding = &mut self.theirs[i];
            if finding.opinion.is_some() {
                continue;
            }
            // Nur in derselben Datei kann es derselbe Befund sein.
            let twin = index(&answer["same_as"], 'B')
                .filter(|k| self.own.get(*k).is_some_and(|o| o.file == finding.file));
            let stance = match answer["stance"].as_str().map(normalize).as_deref() {
                _ if twin.is_some() => Stance::Agree,
                Some("agree") => Stance::Agree,
                Some("disagree") => Stance::Disagree,
                Some("unsure") => Stance::Unsure,
                _ => continue,
            };
            if let Some(k) = twin {
                finding.severity = finding.severity.min(self.own[k].severity);
                same[k] = true;
            }
            finding.opinion = Some(Opinion {
                by: self.judge,
                stance,
                reason: answer["reason"].as_str().unwrap_or_default().trim().into(),
            });
        }
        let mut same = same.into_iter();
        self.own.retain(|_| !same.next().unwrap_or(false));
    }

    /// Die Befunde des anderen und die eigenen.
    pub fn done(self) -> (Vec<Finding>, Vec<Finding>) {
        (self.theirs, self.own)
    }
}

fn entries<'a>(mark: &'a str, findings: &'a [Finding]) -> impl Iterator<Item = String> + 'a {
    let numbered = findings.iter().enumerate();
    numbered.map(move |(i, f)| format!("{mark}{}: {}", i + 1, line(f)))
}

/// So viele Zeilen, wie in `max` Bytes passen, jede mit Umbruch am Ende.
pub(super) fn capped(lines: impl Iterator<Item = String>, max: usize) -> String {
    let mut out = String::new();
    for line in lines {
        if out.len() + line.len() >= max {
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Eine Zeile je Befund, ohne Umbrüche.
pub(super) fn line(f: &Finding) -> String {
    let place = match f.line {
        Some(n) => format!("{}:{n}", f.file),
        None => f.file.clone(),
    };
    let text = format!("[{:?}] {place} {}", f.severity, f.message);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Das Stück des Diffs, um das es geht.
fn place<'a>(plan: &'a Plan, finding: &Finding) -> Option<&'a Piece> {
    let mut pieces = plan
        .parts
        .iter()
        .flat_map(|p| &p.pieces)
        .filter(|p| p.file == finding.file);
    let first = pieces.clone().next();
    let hit = finding
        .line
        .and_then(|n| pieces.find(|p| (p.from..=p.to).contains(&n)));
    hit.or(first)
}

/// `"A3"` oder `3` als Platz in der Liste.
fn index(value: &Value, mark: char) -> Option<usize> {
    let number = match value.as_u64() {
        Some(n) => usize::try_from(n).ok()?,
        None => value
            .as_str()?
            .trim()
            .trim_start_matches(mark)
            .parse()
            .ok()?,
    };
    number.checked_sub(1)
}
