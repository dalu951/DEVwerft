//! Teilt den Diff eines Pull Requests in Portionen, die ein Agent am Stück
//! prüfen kann (ADR-0087). Was nicht geprüft wird, steht mit Grund daneben,
//! damit nichts still wegfällt.

use serde::{Deserialize, Serialize};

use super::source::PrDiff;
use crate::foreign::{Hidden, Source, clean_diff, clean_line};
use crate::harness::HarnessKind;

/// Wie viel ein Auftrag und eine ganze Prüfung umfassen dürfen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Bytes Diff je Auftrag.
    pub part: usize,
    pub parts: usize,
}

impl Limits {
    /// Für Agenten, die auf diesem Rechner laufen.
    pub fn for_agents(agents: &[HarnessKind], alone: bool) -> Self {
        Self::on(cfg!(windows), agents, alone)
    }

    fn on(windows: bool, agents: &[HarnessKind], alone: bool) -> Self {
        // Windows nimmt höchstens 32.767 Zeichen je Befehl an. Nur wer lange
        // Aufträge über stdin bekommt, ist davon nicht betroffen.
        let short = windows && !agents.iter().all(|h| h.long_tasks());
        let part = if short { 20_000 } else { 80_000 };
        // Ohne Aufsicht weniger: Jeder kann einem öffentlichen Projekt riesige
        // Pull Requests schicken, und jeder neue Commit beginnt von vorn.
        let total = if alone { 480_000 } else { 960_000 };
        Self {
            part,
            parts: total / part,
        }
    }
}

/// Längere Zeilen sind erzeugt und werden gekürzt.
const MAX_LINE: usize = 5_000;
const LINE_MARK: &str = " [line cut by DEVwerft]";
/// Zeilen, die sich zwei Teile eines großen Abschnitts teilen.
const OVERLAP: usize = 10;

/// Warum eine Datei nicht oder nicht ganz geprüft wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// Sperrdatei oder verkleinerter Code.
    Generated,
    Binary,
    /// Passte nicht mehr in die Höchstzahl an Portionen.
    TooLarge,
    /// Überlange Zeilen sind gekürzt.
    LongLines,
    /// Der Agent hat vorher aufgehört.
    Interrupted,
}

impl SkipReason {
    pub fn label(self) -> &'static str {
        match self {
            SkipReason::Generated => "erzeugte Datei",
            SkipReason::Binary => "Binärdatei",
            SkipReason::TooLarge => "zu viel für einen Durchgang",
            SkipReason::LongLines => "überlange Zeilen gekürzt",
            SkipReason::Interrupted => "Prüfung abgebrochen",
        }
    }

    /// Hier fehlt eine Prüfung, die nötig gewesen wäre.
    pub(crate) fn is_gap(self) -> bool {
        !matches!(self, SkipReason::Generated | SkipReason::Binary)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub file: String,
    pub reason: SkipReason,
}

/// Eine Datei oder ein Stück davon, immer mit dem Kopf der Datei.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub file: String,
    pub text: String,
    /// Zeilen der neuen Fassung, die das Stück zeigt.
    pub from: u32,
    pub to: u32,
}

/// Was ein Agent in einem Lauf prüft.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Part {
    pub(crate) pieces: Vec<Piece>,
}

impl Part {
    pub fn len(&self) -> usize {
        self.pieces.iter().map(|p| p.text.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn text(&self) -> String {
        self.pieces.iter().map(|p| p.text.as_str()).collect()
    }
}

/// Der bereinigte Diff (ADR-0046) in Portionen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub head_sha: String,
    /// Bytes Diff je Auftrag.
    pub(crate) limit: usize,
    pub parts: Vec<Part>,
    /// Dateien, die vollständig in den Portionen stehen.
    pub files: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub hidden: Vec<Hidden>,
}

/// Teilt den Diff in Portionen.
pub fn plan(diff: &PrDiff, limits: Limits) -> Plan {
    let (max, max_parts) = (limits.part, limits.parts);
    let mut hidden = Vec::new();
    let mut skipped = Vec::new();
    let mut pieces = Vec::new();
    // Erst teilen, dann bereinigen: Beim Bereinigen können neue Zeilen
    // entstehen, und die dürfen keinen Dateikopf vortäuschen.
    for section in sections(&diff.diff) {
        let file = clean_line(Source::PullRequest, &path_of(section)).collect(&mut hidden);
        if is_binary(section) {
            push_skip(&mut skipped, &file, SkipReason::Binary);
            continue;
        }
        let text = clean_diff(section).collect(&mut hidden);
        let (text, cut) = cut_lines(&text);
        if cut {
            push_skip(&mut skipped, &file, SkipReason::LongLines);
        }
        pieces.extend(split_file(&file, &text, max));
    }
    let mut parts = pack(pieces, max);
    if parts.len() > max_parts {
        // Reicht der Platz nicht, fallen Texte und Testdaten zuerst weg.
        let mut all: Vec<Piece> = parts.into_iter().flat_map(|p| p.pieces).collect();
        all.sort_by_key(|p| rank(&p.file));
        parts = pack(all, max);
        for piece in parts.drain(max_parts..).flat_map(|p| p.pieces) {
            push_skip(&mut skipped, &piece.file, SkipReason::TooLarge);
        }
    }
    let mut files = Vec::new();
    for piece in parts.iter().flat_map(|p| &p.pieces) {
        let known = files.contains(&piece.file) || skipped.iter().any(|s| s.file == piece.file);
        if !known && !piece.file.is_empty() {
            files.push(piece.file.clone());
        }
    }
    for file in &diff.generated {
        let file = clean_line(Source::PullRequest, file).collect(&mut hidden);
        push_skip(&mut skipped, &file, SkipReason::Generated);
    }
    Plan {
        head_sha: diff.head_sha.clone(),
        limit: max,
        parts,
        files,
        skipped,
        hidden,
    }
}

pub(crate) fn push_skip(skipped: &mut Vec<Skipped>, file: &str, reason: SkipReason) {
    if !skipped.iter().any(|s| s.file == file) {
        skipped.push(Skipped {
            file: file.to_string(),
            reason,
        });
    }
}

/// Ein Abschnitt je Datei. Inhaltszeilen beginnen immer mit ' ', '+', '-' oder
/// '\', ein Pull Request kann den Dateikopf deshalb nicht vortäuschen.
fn sections(diff: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    if !diff.trim().is_empty() {
        // Auch ohne Dateikopf: lieber namenlos prüfen als weglassen.
        starts.push(0);
    }
    starts.extend(diff.match_indices("\ndiff --git ").map(|(i, _)| i + 1));
    starts
        .iter()
        .enumerate()
        .map(|(i, &start)| &diff[start..starts.get(i + 1).copied().unwrap_or(diff.len())])
        .collect()
}

/// Die Kopfzeilen vor dem ersten Abschnitt mit Inhalt.
fn head(section: &str) -> impl Iterator<Item = &str> {
    section.split('\n').take_while(|l| !l.starts_with("@@"))
}

fn is_binary(section: &str) -> bool {
    head(section).any(|l| l.starts_with("Binary files ") || l == "GIT binary patch")
}

fn path_of(section: &str) -> String {
    let named = |mark: &str, prefix: &str| {
        head(section).find_map(|l| {
            let name = l.strip_prefix(mark)?.trim_end_matches(['\t', '\r']);
            let name = name.trim_matches('"');
            name.strip_prefix(prefix).map(str::to_string)
        })
    };
    named("+++ ", "b/")
        .or_else(|| named("--- ", "a/"))
        .or_else(|| named("rename to ", ""))
        .or_else(|| {
            // Ohne Umbenennung steht derselbe Name zweimal da: `a/x b/x`.
            let both = head(section).next()?.strip_prefix("diff --git ")?;
            let both = both.trim_end_matches('\r');
            both.get(both.len() / 2 + 1..)
                .map(|n| n.trim_matches('"'))
                .map(|n| n.strip_prefix("b/").unwrap_or(n).to_string())
        })
        .unwrap_or_default()
}

fn cut_lines(text: &str) -> (String, bool) {
    if text.split('\n').all(|l| l.len() <= MAX_LINE) {
        return (text.to_string(), false);
    }
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.len() <= MAX_LINE {
                return line.to_string();
            }
            let mut end = MAX_LINE;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            format!("{}{LINE_MARK}", &line[..end])
        })
        .collect();
    (lines.join("\n"), true)
}

/// Zeilennummern am Anfang eines Abschnitts: alt und neu.
fn hunk_start(line: &str) -> (u32, u32) {
    let mut words = line.split_whitespace().skip(1);
    let mut number = |sign: char| {
        words
            .next()
            .and_then(|w| w.strip_prefix(sign))
            .and_then(|w| w.split(',').next())
            .and_then(|w| w.parse().ok())
            .unwrap_or(1)
    };
    (number('-'), number('+'))
}

/// Eine Datei bleibt ganz, wenn sie in eine Portion passt. Sonst wird sie
/// zwischen Abschnitten geteilt und nur notfalls mitten darin.
fn split_file(file: &str, text: &str, max: usize) -> Vec<Piece> {
    let text = format!("{}\n", text.trim_end_matches('\n'));
    let piece = |text: String, from, to| Piece {
        file: file.to_string(),
        text,
        from,
        to,
    };
    if text.len() <= max {
        return vec![piece(text, 0, u32::MAX)];
    }
    let lines: Vec<&str> = text.lines().collect();
    let first = lines
        .iter()
        .position(|l| l.starts_with("@@"))
        .unwrap_or(lines.len());
    let top = joined(&lines[..first]);
    let room = max.saturating_sub(top.len()).max(max / 2);
    let mut pieces = Vec::new();
    let mut open: Option<(String, u32, u32)> = None;
    let mut at = first;
    while at < lines.len() {
        let end = lines[at + 1..]
            .iter()
            .position(|l| l.starts_with("@@"))
            .map_or(lines.len(), |n| at + 1 + n);
        for (body, from, to) in split_hunk(lines[at], &lines[at + 1..end], room) {
            open = match open.take() {
                Some((mut text, start, _)) if text.len() + body.len() <= room => {
                    text.push_str(&body);
                    Some((text, start, to))
                }
                full => {
                    pieces.extend(full.map(|(t, a, b)| piece(format!("{top}{t}"), a, b)));
                    Some((body, from, to))
                }
            };
        }
        at = end;
    }
    pieces.extend(open.map(|(t, a, b)| piece(format!("{top}{t}"), a, b)));
    pieces
}

fn joined(lines: &[&str]) -> String {
    lines.iter().flat_map(|l| [*l, "\n"]).collect()
}

/// Teilt einen Abschnitt, der allein zu groß ist. Jedes Stück bekommt einen
/// eigenen Kopf mit den richtigen Zeilennummern.
fn split_hunk(title: &str, body: &[&str], room: usize) -> Vec<(String, u32, u32)> {
    let (mut old, mut new) = hunk_start(title);
    // Nummern vor jeder Zeile, am Ende die nach der letzten.
    let mut numbers = vec![(old, new)];
    for line in body {
        match line.as_bytes().first() {
            Some(b'+') => new += 1,
            Some(b'-') => old += 1,
            Some(b' ') => (old, new) = (old + 1, new + 1),
            _ => {}
        }
        numbers.push((old, new));
    }
    let size = |lines: &[&str]| lines.iter().map(|l| l.len() + 1).sum::<usize>();
    if title.len() + 1 + size(body) <= room {
        let text = format!("{title}\n{}", joined(body));
        return vec![(text, numbers[0].1, new)];
    }
    // Platz für den Kopf, den jedes Stück bekommt.
    let room = room.saturating_sub(64);
    let mut out = Vec::new();
    let mut start = 0;
    while start < body.len() {
        let mut end = start;
        let mut used = 0;
        while end < body.len() && (end == start || used + body[end].len() < room) {
            used += body[end].len() + 1;
            end += 1;
        }
        let (a, b) = (numbers[start], numbers[end]);
        out.push((
            format!(
                "@@ -{},{} +{},{} @@\n{}",
                a.0,
                b.0 - a.0,
                a.1,
                b.1 - a.1,
                joined(&body[start..end])
            ),
            a.1,
            b.1,
        ));
        if end == body.len() {
            break;
        }
        // Lange Zeilen wiederholen sich nicht, sonst ginge es nicht voran.
        let back = end.saturating_sub(OVERLAP);
        let repeat = back > start && size(&body[back..end]) < room / 4;
        start = if repeat { back } else { end };
    }
    out
}

/// Füllt Portionen in der gegebenen Reihenfolge. Git sortiert nach Pfad,
/// Dateien aus einem Ordner bleiben also beieinander.
fn pack(pieces: Vec<Piece>, max: usize) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for piece in pieces {
        match parts.last_mut() {
            Some(part) if part.len() + piece.text.len() <= max => part.pieces.push(piece),
            _ => parts.push(Part {
                pieces: vec![piece],
            }),
        }
    }
    parts
}

/// Was zuerst geprüft wird, wenn der Platz nicht reicht.
fn rank(file: &str) -> u8 {
    let file = file.to_ascii_lowercase();
    match file.rsplit('.').next().unwrap_or_default() {
        "md" | "txt" | "rst" | "svg" | "csv" | "snap" | "po" | "xlf" => 2,
        "json" => 1,
        _ if file.contains("test") || file.contains("spec") => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_file(name: &str, lines: usize) -> String {
        let body: String = (1..=lines).map(|n| format!("+Zeile {n}\n")).collect();
        format!(
            "diff --git a/{name} b/{name}\nnew file mode 100644\n--- /dev/null\n+++ b/{name}\n\
             @@ -0,0 +1,{lines} @@\n{body}"
        )
    }

    fn diff(text: &str) -> PrDiff {
        PrDiff {
            head_sha: "abc".into(),
            generated: vec!["Cargo.lock".into()],
            diff: text.into(),
        }
    }

    fn plan_with(diff: &PrDiff, part: usize, parts: usize) -> Plan {
        plan(diff, Limits { part, parts })
    }

    #[test]
    fn unter_windows_passen_kurze_auftraege_in_einen_befehl() {
        let on = |windows, agents: &[HarnessKind]| Limits::on(windows, agents, false).part;
        assert_eq!(on(false, &[HarnessKind::Codex]), 80_000);
        assert_eq!(on(true, &[HarnessKind::Claude]), 80_000);
        assert_eq!(on(true, &[HarnessKind::Claude, HarnessKind::Codex]), 20_000);
    }

    #[test]
    fn grosse_datei_wird_mit_richtigen_zeilennummern_geteilt() {
        let plan = plan_with(&diff(&new_file("a.rs", 400)), 1_000, 100);
        assert!(plan.parts.len() > 3);
        assert_eq!(plan.files, ["a.rs"]);
        let mut seen = std::collections::HashSet::new();
        for part in &plan.parts {
            assert!(part.len() <= 1_000, "{}", part.len());
            let text = part.text();
            assert!(text.starts_with("diff --git a/a.rs b/a.rs\n"));
            let mut number = 0;
            for line in text.lines() {
                if line.starts_with("@@") {
                    number = hunk_start(line).1;
                } else if let Some(n) = line.strip_prefix("+Zeile ") {
                    assert_eq!(n, number.to_string());
                    seen.insert(number);
                    number += 1;
                }
            }
        }
        assert_eq!(seen.len(), 400);
    }

    #[test]
    fn kleine_dateien_bleiben_ganz_und_beieinander() {
        let text = format!("{}{}", new_file("a.rs", 20), new_file("b c.rs", 20));
        let plan = plan_with(&diff(&text), 500, 10);
        assert_eq!(plan.parts.len(), 2);
        assert_eq!(plan.files, ["a.rs", "b c.rs"]);
        assert_eq!(plan_with(&diff(&text), 5_000, 10).parts.len(), 1);
    }

    #[test]
    fn ausgelassenes_steht_mit_grund_dabei_und_code_geht_vor() {
        let text = [
            new_file("a.md", 60),
            "diff --git a/bild.png b/bild.png\nnew file mode 100644\nindex 0..1\n\
             Binary files /dev/null and b/bild.png differ\n"
                .into(),
            new_file("tests/x.rs", 60),
            new_file("z.rs", 60),
        ]
        .concat();
        let plan = plan_with(&diff(&text), 1_000, 1);
        assert_eq!(plan.files, ["z.rs"]);
        let skipped: Vec<_> = plan
            .skipped
            .iter()
            .map(|s| (s.file.as_str(), s.reason))
            .collect();
        assert_eq!(
            skipped,
            [
                ("bild.png", SkipReason::Binary),
                ("tests/x.rs", SkipReason::TooLarge),
                ("a.md", SkipReason::TooLarge),
                ("Cargo.lock", SkipReason::Generated),
            ]
        );
    }

    #[test]
    fn ueberlange_zeilen_werden_gekuerzt_und_gemeldet() {
        let long = "ä".repeat(MAX_LINE);
        let text = format!(
            "{}+{long}\n+danach\n",
            new_file("a.js", 1).replace("+1,1 ", "+1,3 ")
        );
        let plan = plan_with(&diff(&text), 80_000, 1);
        assert!(plan.parts[0].text().contains(LINE_MARK));
        assert!(plan.parts[0].text().contains("+danach"));
        assert_eq!(plan.skipped[0].reason, SkipReason::LongLines);
        assert!(plan.files.is_empty());
    }

    #[test]
    fn namen_ohne_inhalt_werden_erkannt() {
        let name = |text: &str| path_of(text);
        assert_eq!(
            name("diff --git a/x y.sh b/x y.sh\nold mode 100644\nnew mode 100755\n"),
            "x y.sh"
        );
        assert_eq!(
            name("diff --git a/alt b/neu\nsimilarity index 100%\nrename from alt\nrename to neu\n"),
            "neu"
        );
        assert_eq!(
            name(
                "diff --git a/x b/x\ndeleted file mode 1\n--- a/x\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n"
            ),
            "x"
        );
    }

    #[test]
    fn inhalt_kann_keine_binaerdatei_vortaeuschen() {
        // U+2028 wird beim Bereinigen zum Zeilenumbruch.
        let text = format!(
            "{}+x\u{2028}diff --git a/y b/y\u{2028}Binary files a/y and b/y differ\n+boese()\n",
            new_file("a.rs", 1)
        );
        let plan = plan_with(&diff(&text), 80_000, 1);
        assert_eq!(plan.files, ["a.rs"]);
        assert!(plan.parts[0].text().contains("+boese()"));
    }
}
