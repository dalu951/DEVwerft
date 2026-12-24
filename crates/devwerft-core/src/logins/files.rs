//! Liest die Einstellungen der Agenten, so nachsichtig wie sie selbst.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

/// `Null`, wenn die Datei fehlt oder nicht lesbar ist.
pub(super) fn json(path: &Path) -> Value {
    text(path)
        .and_then(|t| serde_json::from_str(&without_comments(&t)).ok())
        .unwrap_or_default()
}

pub(super) fn toml(path: &Path) -> Option<toml_edit::DocumentMut> {
    text(path)?.parse().ok()
}

pub(super) fn dotenv(path: &Path) -> Option<HashMap<String, String>> {
    let pairs = text(path)?
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let (name, value) = line
                .strip_prefix("export ")
                .unwrap_or(line)
                .split_once('=')?;
            let value = value.trim();
            let value = ['"', '\'']
                .iter()
                .find_map(|q| value.strip_prefix(*q)?.split(*q).next())
                .unwrap_or_else(|| value.split(" #").next().unwrap_or_default().trim());
            (!name.trim_start().starts_with('#')).then(|| (name.trim().into(), value.into()))
        })
        .collect();
    Some(pairs)
}

fn text(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(text.trim_start_matches('\u{feff}').to_string())
}

/// Entfernt Kommentare und überzählige Kommas (JSONC).
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if quoted {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('/', Some('/')) => while chars.next_if(|c| *c != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
            }
            ('}' | ']', _) => {
                let end = out.trim_end().len();
                if out[..end].ends_with(',') {
                    out.truncate(end - 1);
                }
                out.push(c);
            }
            _ => {
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_mit_kommentaren_ist_lesbar() {
        let raw = "{ // oben\n \"a\": \"https://x/*y*/\\\"\", /* mitte */ \"b\": [1, 2, ], }";
        let value: Value = serde_json::from_str(&without_comments(raw)).unwrap();
        assert_eq!(value["a"], "https://x/*y*/\"");
        assert_eq!(value["b"][1], 2);
    }

    #[test]
    fn env_dateien_mit_anfuehrungszeichen_und_kommentaren() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".env");
        std::fs::write(
            &file,
            "# A=1\nexport B=\"zwei # drei\"\nC=vier # fünf\r\nD='x'\n",
        )
        .unwrap();
        let env = dotenv(&file).unwrap();
        assert_eq!(env.len(), 3);
        assert_eq!(
            (&*env["B"], &*env["C"], &*env["D"]),
            ("zwei # drei", "vier", "x")
        );
        assert!(dotenv(&dir.path().join("fehlt")).is_none());
    }
}
