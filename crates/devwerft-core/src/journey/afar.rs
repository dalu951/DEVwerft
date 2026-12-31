//! „Mein Produkt“ am Handy (ADR-0078): was davon über die Leitung geht und wie
//! eine Entscheidung von dort zurückkommt. Das Handy nennt nur Nummern aus dem
//! Bild, das es gesehen hat.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};

use super::{Journey, Need, ProductPicture, Status};
use crate::explain::{Choice, ChoiceOption};
use crate::trial::{Report, picture_file};

/// So viele Ereignisse zeigt auch der Rechner.
const LOG: usize = 8;
/// Längere Texte kürzt der Auszug.
const MAX_CHARS: usize = 2_000;
/// Ein Stück eines Bildes. Durch drei teilbar, damit sich die Stücke auch in
/// Base64 aneinanderhängen lassen.
const PIECE: usize = 120_000;
/// Größere Bilder schickt der Rechner nicht.
const MAX_IMAGE: usize = 8 * 1024 * 1024;

const STALE: &str = "Das hat sich inzwischen geändert. Sieh es dir noch einmal an.";

impl Journey {
    /// Der Weg ohne Ordner, Idee und Sicherungen, in der Form der Oberfläche.
    pub fn from_afar(&self) -> Value {
        let mut view = json!({
            "name": self.name,
            "stage": self.stage,
            "status": self.status,
            "picture": self.picture,
            "taste": self.taste,
            "taken": self.taken,
            "wishes": self.wishes,
            "inbox": self.inbox,
            "released": self.released,
            "trial": self.trial.as_ref().map(brief),
            "log": self.log.iter().take(LOG).collect::<Vec<_>>(),
        });
        tidy(&mut view, &self.project.display().to_string(), &self.name);
        view
    }

    /// Geht es mit „Weitermachen“ weiter? Bild und gescheiterte Schritte
    /// brauchen eine eigene Entscheidung.
    pub fn can_continue(&self) -> Result<(), String> {
        match (&self.status, self.needs()) {
            (_, Some(Need::Confirm | Need::Stuck { .. })) => Err(STALE.into()),
            (_, Some(Need::Keys { .. })) => {
                Err("Zugangsschlüssel trägst du am Rechner ein.".into())
            }
            // Auch vor dem Ende einer Pause: Das Kontingent kann schon wieder da sein.
            (Status::Paused | Status::Waiting { .. }, _) | (_, Some(_)) => Ok(()),
            _ => Err(STALE.into()),
        }
    }

    /// Wartet der Weg auf eine Entscheidung zu gescheiterten Schritten?
    pub fn is_stuck(&self) -> Result<(), String> {
        match self.needs() {
            Some(Need::Stuck { .. }) => Ok(()),
            _ => Err(STALE.into()),
        }
    }
}

/// Die Stellen zur Bedienbarkeit sind am Handy nicht zu sehen und können viele
/// sein. Dass es sie gibt, zählt für die Überschrift.
fn brief(report: &Report) -> Report {
    let mut report = report.clone();
    report.commit.clear();
    for shot in report.shots.iter_mut().chain(&mut report.earlier) {
        shot.commit.clear();
        shot.moving.clear();
        shot.overlaps.clear();
    }
    for weight in report.weight.iter_mut().chain(&mut report.weighed) {
        weight.files.clear();
    }
    if let Some(usability) = &mut report.usability {
        usability.unsure.clear();
        for barrier in &mut usability.barriers {
            barrier.places.truncate(1);
        }
    }
    report
}

/// Nennt statt des Ordners nur das Projekt und kürzt lange Texte.
pub(crate) fn tidy(value: &mut Value, folder: &str, name: &str) {
    match value {
        Value::String(text) => {
            // Unter Windows schreiben Agenten Ordner auch mit `/`.
            for folder in [folder, &folder.replace('\\', "/")] {
                if !folder.is_empty() && text.contains(folder) {
                    *text = text.replace(folder, name);
                }
            }
            if let Some((cut, _)) = text.char_indices().nth(MAX_CHARS) {
                text.truncate(cut);
                text.push_str(" …");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| tidy(v, folder, name)),
        Value::Object(fields) => fields.values_mut().for_each(|v| tidy(v, folder, name)),
        _ => {}
    }
}

impl ProductPicture {
    /// Kennzeichen dieser Fassung. Gilt nur, solange die App läuft.
    pub fn mark(&self) -> String {
        let mut hasher = DefaultHasher::new();
        serde_json::to_string(self)
            .unwrap_or_default()
            .hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    /// Frage Nummer `nr` samt Thema, um sie erklären zu lassen (ADR-0107).
    pub fn question(&self, seen: &str, nr: usize) -> Result<Choice, String> {
        let asked = self.questions.get(nr).filter(|_| seen == self.mark());
        let asked = asked.ok_or(STALE)?;
        let options = asked.options.iter().map(|label| ChoiceOption {
            label: label.clone(),
            description: String::new(),
        });
        Ok(Choice {
            question: asked.question.clone(),
            options: options.collect(),
            topic: format!("{}: {}", self.title, self.summary),
        })
    }

    /// Das bestätigte Bild: `keep` nennt die gewünschten Funktionen, `answers`
    /// je Frage die gewählte Antwort. `seen` ist das [`Self::mark`] der Fassung,
    /// die der Mensch vor sich hatte.
    pub fn choose(&self, seen: &str, keep: &[usize], answers: &[usize]) -> Result<Self, String> {
        if seen != self.mark() || answers.len() != self.questions.len() {
            return Err(STALE.into());
        }
        let mut chosen = self.clone();
        let (kept, left): (Vec<_>, Vec<_>) = self
            .features
            .iter()
            .cloned()
            .enumerate()
            .partition(|(i, _)| keep.contains(i));
        if kept.is_empty() {
            return Err("Lass mindestens eine Funktion übrig.".into());
        }
        chosen.features = kept.into_iter().map(|(_, f)| f).collect();
        chosen.later.extend(left.into_iter().map(|(_, f)| f.title));
        for (question, answer) in chosen.questions.iter_mut().zip(answers) {
            let option = question.options.get(*answer).ok_or(STALE)?;
            question.answer = Some(option.clone());
        }
        Ok(chosen)
    }
}

/// Ein Stück eines Bildes aus dem Probelauf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Piece {
    #[serde(serialize_with = "as_base64")]
    pub data: Vec<u8>,
    /// Bytes des ganzen Bildes.
    pub total: usize,
    /// Wechselt, wenn ein neuer Probelauf das Bild ersetzt hat.
    pub mark: String,
}

fn as_base64<S: serde::Serializer>(data: &[u8], out: S) -> Result<S::Ok, S::Error> {
    use base64::Engine;
    out.serialize_str(&base64::engine::general_purpose::STANDARD.encode(data))
}

/// Liest ab `from` das nächste Stück des Bildes `name`.
pub fn picture_piece(project: &Path, name: &str, from: usize) -> Result<Piece, String> {
    const GONE: &str = "Dieses Bild gibt es nicht mehr.";
    let file = picture_file(project, name).ok_or(GONE)?;
    let size = fs::metadata(&file).map_err(|_| GONE)?.len();
    if size > MAX_IMAGE as u64 {
        return Err("Dieses Bild ist zu groß fürs Handy.".into());
    }
    let bytes = fs::read(&file).map_err(|e: io::Error| e.to_string())?;
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let start = from.min(bytes.len());
    let end = (start + PIECE).min(bytes.len());
    Ok(Piece {
        data: bytes[start..end].to_vec(),
        total: bytes.len(),
        mark: format!("{:016x}", hasher.finish()),
    })
}
