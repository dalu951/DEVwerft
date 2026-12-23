//! Zerlegt den Einrichtungsbefehl in Programme und Argumente. Eine Shell gibt
//! es nicht, damit er auf jedem System dasselbe bedeutet.

use super::CopyError;

/// Die Befehle in `text`: eine Zeile je Befehl, `#` leitet Kommentare ein.
pub(super) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

pub(super) fn parse(text: &str) -> Result<Vec<Vec<String>>, CopyError> {
    lines(text).map(words).collect()
}

fn words(line: &str) -> Result<Vec<String>, CopyError> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if "&|;<>`".contains(c) => return Err(CopyError::Shell(line.to_string())),
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err(CopyError::Quote(line.to_string()));
    }
    words.extend(word);
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eine_zeile_je_befehl_mit_anfuehrungszeichen() {
        let parsed =
            parse("# Pakete\nnpm ci\n\n  node 'mein skript.js' --a=\"b c\" \"\"\n").unwrap();
        assert_eq!(
            parsed,
            [
                vec!["npm", "ci"],
                vec!["node", "mein skript.js", "--a=b c", ""]
            ]
        );
        assert!(parse("").unwrap().is_empty());
    }

    #[test]
    fn shell_zeichen_und_offene_anfuehrungszeichen_fallen_auf() {
        for line in [
            "npm ci && npm run build",
            "a | b",
            "a > b",
            "a; b",
            "echo `x`",
        ] {
            assert!(matches!(parse(line), Err(CopyError::Shell(_))), "{line}");
        }
        assert!(parse("echo 'a && b'").is_ok());
        assert!(matches!(parse("echo 'a"), Err(CopyError::Quote(_))));
    }
}
