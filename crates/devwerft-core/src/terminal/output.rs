//! Hilfen für die Ausgabe eines Terminals: Bytes sicher in Text wandeln und
//! die letzten Zeilen für ein späteres Wiederanhängen aufheben.

/// Wandelt Bytes in Text, ohne Zeichen zu zerreißen, die über zwei
/// Lesevorgänge verteilt ankommen.
#[derive(Debug, Default)]
pub struct Utf8Decoder {
    carry: Vec<u8>,
}

impl Utf8Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn decode(&mut self, bytes: &[u8]) -> String {
        self.carry.extend_from_slice(bytes);
        let cut = match std::str::from_utf8(&self.carry) {
            Ok(_) => self.carry.len(),
            Err(err) if err.error_len().is_none() => err.valid_up_to(),
            Err(_) => self.carry.len(),
        };
        let rest = self.carry.split_off(cut);
        let text = String::from_utf8_lossy(&self.carry).into_owned();
        self.carry = rest;
        text
    }
}

/// Die letzten `limit` Bytes Ausgabe.
#[derive(Debug)]
pub struct Scrollback {
    text: String,
    limit: usize,
}

impl Scrollback {
    pub fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
        }
    }

    pub fn push(&mut self, chunk: &str) {
        self.text.push_str(chunk);
        if self.text.len() > self.limit {
            let mut start = self.text.len() - self.limit;
            while !self.text.is_char_boundary(start) {
                start += 1;
            }
            // Möglichst an einem Zeilenanfang abschneiden.
            if let Some(nl) = self.text[start..].find('\n') {
                start += nl + 1;
            }
            self.text.drain(..start);
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_split_characters_together() {
        let mut d = Utf8Decoder::new();
        let bytes = "Grüße ➜".as_bytes();
        let (a, b) = bytes.split_at(3); // mitten im ü
        let mut text = d.decode(a);
        text.push_str(&d.decode(b));
        assert_eq!(text, "Grüße ➜");
    }

    #[test]
    fn replaces_invalid_bytes() {
        let mut d = Utf8Decoder::new();
        assert_eq!(d.decode(&[b'a', 0xff, b'b']), "a\u{fffd}b");
    }

    #[test]
    fn scrollback_keeps_the_end() {
        let mut s = Scrollback::new(20);
        s.push("zeile eins\nzeile zwei\n");
        s.push("zeile drei\n");
        assert!(s.text().len() <= 20);
        assert!(s.text().ends_with("zeile drei\n"));
        assert!(s.text().starts_with("zeile"));
        let mut s = Scrollback::new(5);
        s.push("äöüäöü");
        assert!(s.text().len() <= 5 || s.text().is_empty());
    }
}
