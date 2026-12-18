//! Einfacher Secret-Scan über geänderte Dateien. Sucht nur nach Mustern mit
//! fester Vorsilbe, damit es kaum Fehlalarme gibt. Gefundene Werte werden nie
//! vollständig gemeldet.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SecretFinding {
    pub path: String,
    pub line: usize,
    pub kind: &'static str,
}

struct Pattern {
    prefix: &'static str,
    min_len: usize,
    kind: &'static str,
    charset: fn(char) -> bool,
}

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn upper_alnum(c: char) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit()
}

const PATTERNS: &[Pattern] = &[
    Pattern {
        prefix: "ghp_",
        min_len: 36,
        kind: "GitHub-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "gho_",
        min_len: 36,
        kind: "GitHub-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "ghs_",
        min_len: 36,
        kind: "GitHub-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "ghu_",
        min_len: 36,
        kind: "GitHub-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "github_pat_",
        min_len: 40,
        kind: "GitHub-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "glpat-",
        min_len: 20,
        kind: "GitLab-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "AKIA",
        min_len: 16,
        kind: "AWS-Schlüssel",
        charset: upper_alnum,
    },
    Pattern {
        prefix: "xoxb-",
        min_len: 20,
        kind: "Slack-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "xoxp-",
        min_len: 20,
        kind: "Slack-Token",
        charset: token_char,
    },
    Pattern {
        prefix: "sk-ant-",
        min_len: 32,
        kind: "API-Schlüssel",
        charset: token_char,
    },
    Pattern {
        prefix: "sk-proj-",
        min_len: 32,
        kind: "API-Schlüssel",
        charset: token_char,
    },
    Pattern {
        prefix: "ATATT",
        min_len: 40,
        kind: "Atlassian-Token",
        charset: token_char,
    },
];

/// Durchsucht den Text einer Datei.
pub fn scan_text(path: &str, text: &str) -> Vec<SecretFinding> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let hit = if line.contains("-----BEGIN") && line.contains("PRIVATE KEY-----") {
            Some("Privater Schlüssel")
        } else {
            PATTERNS.iter().find(|p| matches(line, p)).map(|p| p.kind)
        };
        if let Some(kind) = hit {
            found.push(SecretFinding {
                path: path.to_string(),
                line: index + 1,
                kind,
            });
        }
    }
    found
}

fn matches(line: &str, pattern: &Pattern) -> bool {
    line.match_indices(pattern.prefix).any(|(start, _)| {
        // Vorsilbe muss am Wortanfang stehen, sonst passt z. B. „task_ghp_“.
        let before_ok = line[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        let rest = &line[start + pattern.prefix.len()..];
        let len = rest.chars().take_while(|c| (pattern.charset)(*c)).count();
        before_ok && len >= pattern.min_len
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findet_typische_tokens() {
        let gh = format!("let t = \"ghp_{}\";", "a1".repeat(18));
        let aws = "key = AKIAABCDEFGHIJKLMNOP";
        let pem = "-----BEGIN OPENSSH PRIVATE KEY-----";
        let text = format!("ok\n{gh}\n{aws}\n{pem}\n");
        let found = scan_text("src/a.rs", &text);
        let kinds: Vec<_> = found.iter().map(|f| (f.line, f.kind)).collect();
        assert_eq!(
            kinds,
            [
                (2, "GitHub-Token"),
                (3, "AWS-Schlüssel"),
                (4, "Privater Schlüssel")
            ]
        );
        assert_eq!(found[0].path, "src/a.rs");
    }

    #[test]
    fn ignoriert_harmlose_zeilen() {
        let text = format!(
            "ghp_ zu kurz\nmask_ghp_{}\nAKIA klein\nsk-ant-kurz",
            "a".repeat(40)
        );
        assert!(scan_text("a", &text).is_empty());
    }
}
