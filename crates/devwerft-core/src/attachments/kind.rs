//! Was eine Datei ist. Es zählt der Inhalt, nicht die Endung: Ein Agent, der
//! ein falsch benanntes Bild mitschickt, scheitert an der Schnittstelle.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// PNG, JPEG, GIF oder WebP. Diese vier nimmt jeder Agent an.
    Image,
    Pdf,
    Text,
    /// Alles andere, etwa Word, Excel oder HEIC. Das kann kaum ein Agent lesen.
    Other,
}

/// Medientyp und Endung eines Bildes, das Agenten annehmen.
pub(super) fn image_type(head: &[u8]) -> Option<(&'static str, &'static str)> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some(("image/jpeg", "jpg"))
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

/// `head` ist der Anfang der Datei.
pub fn kind_of(head: &[u8]) -> Kind {
    if image_type(head).is_some() {
        return Kind::Image;
    }
    if head.starts_with(b"%PDF-") {
        return Kind::Pdf;
    }
    let text = match std::str::from_utf8(head) {
        Ok(_) => true,
        // Am Ende des Ausschnitts darf ein Zeichen angeschnitten sein.
        Err(err) => err.error_len().is_none(),
    };
    if text && !head.contains(&0) {
        Kind::Text
    } else {
        Kind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_am_inhalt() {
        assert_eq!(kind_of(b"\x89PNG\r\n\x1a\nrest"), Kind::Image);
        assert_eq!(kind_of(b"\xff\xd8\xff\xe0"), Kind::Image);
        assert_eq!(kind_of(b"GIF89a"), Kind::Image);
        assert_eq!(kind_of(b"RIFF\0\0\0\0WEBPVP8 "), Kind::Image);
        assert_eq!(kind_of(b"RIFF\0\0\0\0WAVE"), Kind::Other);
        assert_eq!(kind_of(b"%PDF-1.7"), Kind::Pdf);
        assert_eq!(kind_of(b"PK\x03\x04\0\0"), Kind::Other);
        assert_eq!(kind_of("Größe".as_bytes()), Kind::Text);
        assert_eq!(kind_of(&"ö".as_bytes()[..1]), Kind::Text);
        assert_eq!(kind_of(b""), Kind::Text);
    }
}
