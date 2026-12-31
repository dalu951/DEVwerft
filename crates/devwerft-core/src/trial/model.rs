//! Was ein Probelauf festhält. Bilder und Ergebnis liegen am Projekt, aber
//! nicht im Verlauf von Git.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::route::Route;
use super::sight::{Shot, View};
use super::usable::Usability;
use super::weigh::{Weight, is_light};
use crate::storage::write_atomic;

/// Ordner im Projekt, relativ zur Wurzel.
pub const DIR: &str = ".devwerft/probelauf";
const RESULT: &str = "ergebnis.json";

/// Warum niemand nachsehen konnte. Das ist kein Fehler des Produkts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum Unseen {
    /// Kein passender Browser auf diesem Rechner.
    NoBrowser,
    /// Das Produkt hat keine Seite, etwa ein Programm für die Kommandozeile.
    NoPage,
    /// Es braucht eigene Zugangsdaten zum Starten, und die bleiben außen vor.
    NeedsSetup,
    /// Der Browser selbst ließ sich nicht benutzen.
    Browser { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FaultKind {
    /// Der Startbefehl scheitert.
    Start,
    /// Die Seite lässt sich nicht laden.
    Load,
    /// Es ist nichts zu sehen.
    Blank,
    /// Das Programm der Seite bricht ab oder meldet Fehler.
    Errors,
    /// Eigene Dateien fehlen.
    Missing,
    /// Auf dem Handy ragt etwas über den Rand oder alles ist winzig.
    Phone,
    /// Seit der letzten Änderung liegen Texte übereinander (ADR-0138).
    Overlap,
    /// Die Startseite lädt viel mehr als vorher (ADR-0155).
    Heavy,
}

impl FaultKind {
    /// Damit ist das Produkt nicht benutzbar.
    pub fn blocking(self) -> bool {
        matches!(self, Self::Start | Self::Load | Self::Blank)
    }
}

/// Etwas, das am Produkt nicht stimmt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub kind: FaultKind,
    /// Für den Agenten, der es behebt.
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailureKind {
    /// Das Element gibt es nicht oder es ist nicht zu sehen.
    NotFound,
    /// Etwas liegt darüber.
    Covered,
    /// Es ist gesperrt.
    Disabled,
    /// Der erwartete Text erscheint nicht.
    NotShown,
    /// Der Text sollte verschwinden und tut es nicht.
    StillShown,
    /// Der Klickweg beweist nichts: Was er erwartet, stand schon vorher da.
    ProvesNothing,
    /// Die Seite antwortet nicht mehr.
    Page,
}

/// Woran ein Klickweg scheitert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// Schritt, ab 1 gezählt.
    pub step: usize,
    pub kind: FailureKind,
    /// Das Element oder der Text, um den es geht.
    pub what: String,
    /// Einzelheiten für den Agenten.
    #[serde(default)]
    pub detail: String,
}

/// Eine Funktion und was der Probelauf dazu zeigen kann.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub feature: String,
    #[serde(default)]
    pub route: Option<Route>,
    #[serde(default)]
    pub failure: Option<Failure>,
    /// Warum sie sich im Browser nicht vorführen lässt.
    #[serde(default)]
    pub skip: Option<String>,
    /// Bilder vor dem ersten und nach dem letzten Schritt.
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub after: Option<String>,
    /// Der Klickweg hat schon bestanden und steht im Projekt (ADR-0125).
    #[serde(default)]
    pub kept: bool,
    /// Der Wunsch, wegen dem sich ein aufgehobener Klickweg ändert. Steht nur,
    /// bis der neue bestanden hat; so lange gilt im Projekt der alte.
    #[serde(default)]
    pub wish: Option<String>,
    /// Wünsche vor diesem Zeitpunkt ändern den Klickweg nicht mehr.
    #[serde(default)]
    pub seen: i64,
}

/// Der letzte Probelauf eines Produkts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub at: i64,
    /// Der geprüfte Stand.
    pub commit: String,
    #[serde(default)]
    pub unseen: Option<Unseen>,
    #[serde(default)]
    pub faults: Vec<Fault>,
    /// Startseite in Computer- und Handybreite.
    #[serde(default)]
    pub pictures: Vec<String>,
    #[serde(default)]
    pub features: Vec<Shown>,
    /// Bedienbarkeit (ADR-0072). `None`, wenn nichts gemessen wurde.
    #[serde(default)]
    pub usability: Option<Usability>,
    /// Die Startseite, wie sie jetzt aussieht (ADR-0138).
    #[serde(default)]
    pub shots: Vec<Shot>,
    /// Und wie sie aussah, als das Produkt zuletzt fertig war.
    #[serde(default)]
    pub earlier: Vec<Shot>,
    /// Wo beides deutlich voneinander abweicht.
    #[serde(default)]
    pub changed: Vec<View>,
    /// Das Produkt ist mit diesem Aussehen fertig geworden.
    #[serde(default)]
    pub settled: bool,
    /// Was die Startseite am Handy lädt (ADR-0155).
    #[serde(default)]
    pub weight: Option<Weight>,
    /// Und wie viel es war, als sie zuletzt in Ordnung war.
    #[serde(default)]
    pub weighed: Option<Weight>,
}

impl Report {
    /// So viele Funktionen klappten beim Vorführen.
    pub fn working(&self) -> usize {
        if self.unseen.is_some() {
            return 0;
        }
        self.features
            .iter()
            .filter(|f| f.route.is_some() && f.failure.is_none())
            .count()
    }

    pub(crate) fn heavy(&self) -> bool {
        self.faults.iter().any(|f| f.kind == FaultKind::Heavy)
    }

    fn files(&self) -> Vec<&str> {
        self.pictures
            .iter()
            .chain(
                self.features
                    .iter()
                    .flat_map(|f| [&f.before, &f.after])
                    .flatten(),
            )
            .chain(self.shots.iter().chain(&self.earlier).map(|s| &s.picture))
            .chain(
                self.weight
                    .iter()
                    .flat_map(|w| &w.files)
                    .filter_map(|f| Some(&f.light.as_ref()?.name)),
            )
            .map(String::as_str)
            .collect()
    }
}

/// Der Ordner für Bilder. Ein Verweis an seiner Stelle würde aus dem Projekt
/// hinausführen und wird entfernt; ein Agent könnte ihn gelegt haben.
pub(super) fn folder(project: &Path) -> io::Result<PathBuf> {
    let mut dir = project.to_path_buf();
    for part in DIR.split('/') {
        dir.push(part);
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                fs::remove_file(&dir)?;
                fs::create_dir(&dir)?;
            }
            Err(_) => fs::create_dir(&dir)?,
        }
    }
    // Bilder ändern sich bei jedem Lauf und gehören nicht in Commits.
    write_atomic(&dir.join(".gitignore"), b"*\n")?;
    Ok(dir)
}

/// Legt das Ergebnis neben die Bilder und räumt Bilder weg, die nicht mehr
/// dazugehören.
pub fn save(project: &Path, report: &Report) -> io::Result<()> {
    let dir = folder(project)?;
    let keep = report.files();
    for entry in fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (is_picture(&name) || is_light(&name)) && !keep.contains(&name.as_ref()) {
            let _ = fs::remove_file(entry.path());
        }
    }
    let json = serde_json::to_vec_pretty(report).map_err(io::Error::other)?;
    write_atomic(&dir.join(RESULT), &json)
}

fn is_picture(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

/// Pfad eines Bildes, nur für echte Bilder aus dem Ordner des Probelaufs.
pub fn picture_file(project: &Path, name: &str) -> Option<PathBuf> {
    if !is_picture(name) {
        return None;
    }
    let mut path = project.to_path_buf();
    for part in DIR.split('/') {
        path.push(part);
        if !fs::symlink_metadata(&path).ok()?.is_dir() {
            return None;
        }
    }
    path.push(name);
    fs::symlink_metadata(&path)
        .is_ok_and(|m| m.is_file())
        .then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raeumt_alte_bilder_weg_und_behaelt_das_ergebnis() {
        let dir = tempfile::tempdir().unwrap();
        let place = folder(dir.path()).unwrap();
        fs::write(place.join("alt.png"), "x").unwrap();
        fs::write(place.join("start-handy.png"), "x").unwrap();
        fs::write(place.join("leicht-ab.jpg"), "x").unwrap();
        let report = Report {
            pictures: vec!["start-handy.png".into()],
            ..Report::default()
        };
        save(dir.path(), &report).unwrap();
        assert!(!place.join("alt.png").exists());
        assert!(!place.join("leicht-ab.jpg").exists());
        let text = fs::read_to_string(place.join(RESULT)).unwrap();
        assert_eq!(serde_json::from_str::<Report>(&text).unwrap(), report);
        assert_eq!(fs::read_to_string(place.join(".gitignore")).unwrap(), "*\n");
        assert!(picture_file(dir.path(), "start-handy.png").is_some());
        for bad in ["../x.png", "ergebnis.json", ".png", "a/b.png", "fehlt.png"] {
            assert!(picture_file(dir.path(), bad).is_none(), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn verweise_fuehren_nicht_aus_dem_projekt() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".devwerft")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(DIR)).unwrap();
        fs::write(outside.path().join("fremd.png"), "x").unwrap();
        assert!(picture_file(dir.path(), "fremd.png").is_none());
        save(dir.path(), &Report::default()).unwrap();
        assert!(outside.path().join("fremd.png").exists());
        assert!(!outside.path().join(RESULT).exists());
    }
}
