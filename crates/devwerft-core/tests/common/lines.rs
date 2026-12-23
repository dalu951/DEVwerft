//! Unter Windows schreibt Git Textdateien je nach Einstellung mit CRLF. Für
//! Tests, denen nur der Inhalt wichtig ist.

use std::path::Path;

pub fn text(file: impl AsRef<Path>) -> String {
    std::fs::read_to_string(file).unwrap().replace("\r\n", "\n")
}
