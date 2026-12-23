//! Änderungen ansehen am Handy (ADR-0078): erst die Liste, dann eine Datei. Das
//! Handy nennt sie mit einem Schlüssel aus der Liste. Zugangsdaten bleiben hier.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use serde::Serialize;

use super::review::{ReviewFile, ReviewHunk, ReviewLine, ReviewSide};
use super::{ChangeKind, GitError, Repo};
use crate::care::mask_secrets;

const MAX_FILES: usize = 200;
/// Längere Zeilen, etwa aus gebündeltem Code, liest am Handy niemand.
const MAX_LINE_CHARS: usize = 400;
const MASK: &str = "••••••";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    pub key: String,
    pub path: String,
    pub change: ChangeKind,
    /// Am Rechner schon angenommen.
    pub accepted: bool,
    pub added: usize,
    pub removed: usize,
    pub binary: bool,
    /// Enthält wahrscheinlich Zugangsdaten. Den Inhalt zeigt nur der Rechner.
    pub withheld: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeList {
    pub files: Vec<ChangedFile>,
    /// Alle geänderten Dateien, auch die in `files` fehlenden.
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeDetail {
    pub file: ChangedFile,
    pub hunks: Vec<ReviewHunk>,
    /// Der Rest passte nicht mehr und steht nur am Rechner.
    pub cut: bool,
}

impl Repo {
    pub fn changes_from_afar(&self) -> Result<ChangeList, GitError> {
        let all = self.all_changes()?;
        Ok(ChangeList {
            total: all.len(),
            files: all
                .into_iter()
                .take(MAX_FILES)
                .map(|(file, _)| file)
                .collect(),
        })
    }

    /// Eine Datei aus der Liste, höchstens `max_bytes` als JSON. `None`, wenn es
    /// die Änderung nicht mehr gibt.
    pub fn change_from_afar(
        &self,
        key: &str,
        max_bytes: usize,
    ) -> Result<Option<ChangeDetail>, GitError> {
        let found = self.all_changes()?.into_iter().find(|(f, _)| f.key == key);
        Ok(found.map(|(file, hunks)| {
            if file.withheld {
                return ChangeDetail {
                    file,
                    hunks: Vec::new(),
                    cut: false,
                };
            }
            let (hunks, cut) = fitting(hunks, max_bytes);
            ChangeDetail { file, hunks, cut }
        }))
    }

    fn all_changes(&self) -> Result<Vec<(ChangedFile, Vec<ReviewHunk>)>, GitError> {
        let mut all = Vec::new();
        for (side, accepted) in [(ReviewSide::Open, false), (ReviewSide::Accepted, true)] {
            for file in self.review(side)? {
                all.push((listed(&file, accepted), file.hunks));
            }
        }
        Ok(all)
    }
}

fn listed(file: &ReviewFile, accepted: bool) -> ChangedFile {
    let mut hasher = DefaultHasher::new();
    (&file.path, accepted).hash(&mut hasher);
    ChangedFile {
        key: format!("{:016x}", hasher.finish()),
        path: file.path.clone(),
        change: file.change,
        accepted,
        added: file.hunks.iter().map(|h| h.added).sum(),
        removed: file.hunks.iter().map(|h| h.removed).sum(),
        binary: file.binary,
        withheld: holds_secrets(&file.path),
    }
}

/// Dateien, die üblicherweise ganz aus Zugangsdaten bestehen. Vorlagen wie
/// `.env.example` sind dafür da, gelesen zu werden.
fn holds_secrets(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ending = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let template = matches!(ending, "example" | "sample" | "template" | "dist");
    let env = name == ".env" || name.starts_with(".env.") || ending == "env";
    (env && !template)
        || matches!(
            ending,
            "pem" | "key" | "p12" | "pfx" | "jks" | "keystore" | "kdbx"
        )
        || matches!(
            name.as_str(),
            ".npmrc" | ".netrc" | ".pypirc" | "id_rsa" | "id_ed25519" | "id_ecdsa"
        )
}

fn fitting(hunks: Vec<ReviewHunk>, max_bytes: usize) -> (Vec<ReviewHunk>, bool) {
    let mut left = max_bytes;
    let mut out = Vec::new();
    for hunk in hunks {
        let mut lines = Vec::new();
        let mut cut = false;
        for line in cleaned(hunk.lines) {
            let size = serde_json::to_string(&line).map_or(0, |t| t.len() + 1);
            if size > left {
                cut = true;
                break;
            }
            left -= size;
            lines.push(line);
        }
        if !cut || !lines.is_empty() {
            out.push(ReviewHunk { lines, ..hunk });
        }
        if cut {
            return (out, true);
        }
    }
    (out, false)
}

fn cleaned(lines: Vec<ReviewLine>) -> impl Iterator<Item = ReviewLine> {
    // Ein privater Schlüssel geht über viele Zeilen, die einzeln harmlos aussehen.
    let mut in_key = false;
    lines.into_iter().map(move |mut line| {
        let begins = line.text.contains("-----BEGIN ") && line.text.contains("PRIVATE KEY");
        let ends = line.text.contains("-----END ");
        if in_key || begins {
            line.text = MASK.into();
        } else {
            line.text = mask_secrets(&line.text, MASK);
        }
        in_key = (in_key || begins) && !ends;
        if let Some((cut, _)) = line.text.char_indices().nth(MAX_LINE_CHARS) {
            line.text.truncate(cut);
            line.text.push_str(" …");
        }
        line
    })
}
