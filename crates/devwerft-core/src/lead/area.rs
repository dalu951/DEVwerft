//! Der Bereich eines Threads: Dateien und Ordner, die nur er ändern darf.

use serde::{Deserialize, Serialize};

/// Pfade ab dem Projektordner, mit `/`. Ein Ordner umfasst alles darunter. Leer
/// heißt: das ganze Projekt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Area(Vec<String>);

/// Groß und klein zählt nicht: Unter Windows und macOS ist es dieselbe Datei.
fn covers(outer: &str, inner: &str) -> bool {
    let (outer, inner) = (outer.to_lowercase(), inner.to_lowercase());
    inner
        .strip_prefix(&outer)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `Ok(None)` steht für das ganze Projekt. Aus einem Muster wie `src/**/*.ts`
/// wird der Ordner davor. Eckige Klammern bleiben, so heißen Ordner in SvelteKit.
fn tidy(raw: &str) -> Result<Option<String>, ()> {
    let path = raw.trim().replace('\\', "/");
    if path.is_empty() || path.starts_with(['/', '~']) || path.contains(':') {
        return Err(());
    }
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(()),
            part if part.contains(['*', '?', '{']) => break,
            part => parts.push(part),
        }
    }
    Ok((!parts.is_empty()).then(|| parts.join("/")))
}

impl Area {
    /// Liest, was die Leitung angibt. Der zweite Wert nennt Angaben, die auf
    /// nichts im Projekt zeigen können.
    pub fn read<S: AsRef<str>>(raw: &[S]) -> (Self, Vec<String>) {
        let mut paths: Vec<String> = Vec::new();
        let mut wrong = Vec::new();
        let mut whole = false;
        for entry in raw.iter().map(AsRef::as_ref) {
            match tidy(entry) {
                Err(()) => wrong.push(entry.to_string()),
                Ok(None) => whole = true,
                Ok(Some(path)) => {
                    if !paths.iter().any(|known| covers(known, &path)) {
                        paths.retain(|known| !covers(&path, known));
                        paths.push(path);
                    }
                }
            }
        }
        if whole {
            paths.clear();
        }
        (Self(paths), wrong)
    }

    pub fn whole(&self) -> bool {
        self.0.is_empty()
    }

    pub fn paths(&self) -> &[String] {
        &self.0
    }

    pub fn contains(&self, file: &str) -> bool {
        self.whole() || self.0.iter().any(|path| covers(path, file))
    }

    /// Gibt es eine Datei, die in beiden liegen könnte?
    pub fn overlaps(&self, other: &Self) -> bool {
        self.whole()
            || other.whole()
            || self
                .0
                .iter()
                .any(|a| other.0.iter().any(|b| covers(a, b) || covers(b, a)))
    }

    /// Dieser Bereich und dazu einzelne Dateien.
    pub(super) fn with(&self, files: &[String]) -> Self {
        if self.whole() {
            return self.clone();
        }
        Self(self.0.iter().chain(files).cloned().collect())
    }
}
