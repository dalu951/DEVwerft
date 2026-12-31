//! Misst, wie viel die Startseite am Handy lädt und wie lange das bei
//! langsamem Netz dauert (ADR-0155). Beurteilt wird nur die Größe: Zeiten
//! schwanken von Rechner zu Rechner.

use std::path::Path;
use std::time::Duration;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha1::{Digest, Sha1};

use super::browser::{Broken, Browser, PATIENCE, SLOW_DOWN};
use super::model::DIR;
use super::visit::PHONE;
use crate::storage::write_atomic;

const MB: u64 = 1_000_000;
/// Um so viel muss die Seite mindestens wachsen, damit es auffällt.
const NOTICED: u64 = MB;
/// So groß darf ein einzelnes Bild beim ersten Bauen sein.
const LARGE_PICTURE: u64 = MB;
/// Ab hier lohnt sich eine kleinere Fassung eines Bildes.
const WORTH_SHRINKING: u64 = 300_000;
/// So viele Dateien werden festgehalten, die größten zuerst.
const MAX_FILES: usize = 10;
const MAX_PATH: usize = 200;
/// Längste Kante einer kleineren Fassung.
const EDGE: u32 = 1600;
/// So lange darf die Seite nach dem Laden noch Dateien holen.
const AFTERWARDS: Duration = Duration::from_secs(3);

/// Was die Startseite am Handy lädt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weight {
    pub bytes: u64,
    /// So lange dauert das bei langsamem Netz. Fehlt, wenn es nicht zu messen war.
    #[serde(default)]
    pub millis: Option<u64>,
    /// Es dauert länger als 20 Sekunden.
    #[serde(default)]
    pub endless: bool,
    /// Die größten Dateien.
    #[serde(default)]
    pub files: Vec<Load>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Load {
    /// Ohne den eigenen Server davor. Fremde Adressen stehen ganz da.
    pub path: String,
    pub bytes: u64,
    #[serde(default)]
    pub picture: bool,
    /// Eine kleinere Fassung liegt beim Probelauf.
    #[serde(default)]
    pub light: Option<Light>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Light {
    pub name: String,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
}

impl Load {
    fn own(&self) -> bool {
        self.path.starts_with('/')
    }
}

impl Weight {
    /// Ist die Seite deutlich schwerer als `before`? Beim ersten Bauen gibt es
    /// kein Vorher, dort zählen nur einzelne zu große Bilder.
    pub(crate) fn burdens(&self, before: Option<&Weight>) -> bool {
        match before {
            Some(before) => {
                let more = self.bytes.saturating_sub(before.bytes);
                more >= NOTICED && more * 2 >= before.bytes
            }
            None => {
                let mut files = self.files.iter();
                files.any(|f| f.picture && f.own() && f.bytes >= LARGE_PICTURE)
            }
        }
    }

    /// Für den Agenten, der die Seite leichter macht.
    pub(crate) fn order(&self, before: Option<&Weight>) -> String {
        let then = before.map_or(String::new(), |b| {
            format!(
                " When the product was last finished it was {}.",
                size(b.bytes)
            )
        });
        let files: Vec<String> = self
            .files
            .iter()
            .map(|f| {
                let known = before.and_then(|b| b.files.iter().find(|old| old.path == f.path));
                let was = match known {
                    Some(old) if old.bytes != f.bytes => format!(" (before: {})", size(old.bytes)),
                    _ => String::new(),
                };
                let light = f.light.as_ref().map_or(String::new(), |l| {
                    format!(
                        " A version with {} and {} x {} pixels is ready: {DIR}/{}",
                        size(l.bytes),
                        l.width,
                        l.height,
                        l.name
                    )
                });
                format!("- {}: {}{was}.{light}", f.path, size(f.bytes))
            })
            .collect();
        format!(
            "On a phone the start page loads {}.{then} On a slow connection visitors wait far too \
             long. Make it lighter, and keep everything it shows and does. Where a smaller version \
             of a picture is ready, copy it into the project in place of the original; if its file \
             type differs, give it the matching extension and change every reference. Never delete \
             or change entries of the user: if a picture was uploaded there, let the product shrink \
             pictures when they are added or shown. Load what is further down the page only when it \
             is needed.\nLargest files:\n{}",
            size(self.bytes),
            files.join("\n")
        )
    }
}

fn size(bytes: u64) -> String {
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else {
        format!("{} KB", bytes.div_ceil(1000))
    }
}

/// Zählt, was die offene Seite geladen hat.
pub(super) fn weigh(browser: &mut Browser) -> Result<Weight, Broken> {
    browser.settle(AFTERWARDS)?;
    let mut files: Vec<Load> = browser
        .loads()
        .map(|(path, bytes, picture)| Load {
            path: path.into(),
            bytes,
            picture,
            light: None,
        })
        .collect();
    let bytes = files.iter().map(|f| f.bytes).sum();
    files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    files.truncate(MAX_FILES);
    Ok(Weight {
        bytes,
        files,
        ..Weight::default()
    })
}

/// Legt zu großen eigenen Bildern eine kleinere Fassung in `dir`. Der Agent hat
/// oft kein Programm dafür, der Browser kann es.
pub(super) fn lighten(
    browser: &mut Browser,
    dir: &Path,
    weight: &mut Weight,
) -> Result<(), Broken> {
    let large = weight.bytes >= NOTICED;
    for file in weight
        .files
        .iter_mut()
        .filter(|f| large && f.picture && f.own() && f.bytes >= WORTH_SHRINKING)
    {
        let call = format!("({SHRINK})({}, {EDGE})", json!(file.path));
        let made = match browser.evaluate(&call) {
            Ok(made) => made,
            // Verbietet die Seite es, muss der Agent selbst einen Weg finden.
            Err(Broken::Refused(_)) => continue,
            Err(err) => return Err(err),
        };
        let data = made["data"].as_str().unwrap_or_default();
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() as u64 * 2 > file.bytes {
            continue;
        }
        let hash = Sha1::digest(file.path.as_bytes());
        let hex: String = hash.iter().take(5).map(|b| format!("{b:02x}")).collect();
        let kind = if made["jpeg"] == true { "jpg" } else { "webp" };
        let name = format!("{PREFIX}{hex}.{kind}");
        if write_atomic(&dir.join(&name), &bytes).is_ok() {
            let edge = |key: &str| made[key].as_u64().unwrap_or_default() as u32;
            file.light = Some(Light {
                name,
                bytes: bytes.len() as u64,
                width: edge("width"),
                height: edge("height"),
            });
        }
    }
    // Erst jetzt kürzen: Zum Holen braucht es die ganze Adresse.
    for file in &mut weight.files {
        if file.path.chars().count() > MAX_PATH {
            file.path = file.path.chars().take(MAX_PATH).chain(['…']).collect();
        }
    }
    Ok(())
}

const PREFIX: &str = "leicht-";

/// Eine kleinere Fassung aus [`lighten`]?
pub(super) fn is_light(name: &str) -> bool {
    name.starts_with(PREFIX) && (name.ends_with(".jpg") || name.ends_with(".webp"))
}

/// Verkleinert ein Bild in der Seite. Bewegte Bilder stünden danach still und
/// bleiben deshalb, wie sie sind.
const SHRINK: &str = r#"async (path, edge) => {
  const file = await (await fetch(path)).blob();
  const type = file.type.split(";")[0];
  const head = new TextDecoder("latin1").decode(await file.slice(0, 4096).arrayBuffer());
  if (!["image/jpeg", "image/png", "image/webp"].includes(type) || /acTL|ANIM/.test(head)) return null;
  const image = await createImageBitmap(file);
  const part = Math.min(1, edge / Math.max(image.width, image.height));
  const width = Math.max(1, Math.round(image.width * part));
  const height = Math.max(1, Math.round(image.height * part));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const pen = canvas.getContext("2d");
  pen.imageSmoothingQuality = "high";
  pen.drawImage(image, 0, 0, width, height);
  const jpeg = type === "image/jpeg";
  const data = canvas.toDataURL(jpeg ? "image/jpeg" : "image/webp", 0.82).split(",")[1];
  return { data, jpeg, width, height };
}"#;

/// Öffnet die Seite noch einmal wie ein Handy mit langsamem Netz.
pub(super) fn time(
    browser: &mut Browser,
    url: &str,
    locale: &str,
    weight: &mut Weight,
) -> Result<(), Broken> {
    // Dafür braucht es keinen Versuch, schon die Leitung gibt nicht mehr her.
    if weight.bytes > SLOW_DOWN * PATIENCE.as_secs() {
        weight.endless = true;
        return Ok(());
    }
    browser.slow = true;
    let opened = browser.open(url, PHONE, locale);
    let settled = opened.and_then(|()| browser.settle(AFTERWARDS));
    browser.slow = false;
    match settled {
        Ok(quiet) => {
            weight.endless = !browser.noise.loaded;
            weight.millis = browser.took(quiet).map(|t| t.as_millis() as u64);
            Ok(())
        }
        // Dann fehlt nur die Zeit.
        Err(Broken::Refused(_)) => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weight(files: &[(&str, u64, bool)]) -> Weight {
        let load = |(path, bytes, picture): &(&str, u64, bool)| Load {
            path: path.to_string(),
            bytes: *bytes,
            picture: *picture,
            light: None,
        };
        Weight {
            bytes: files.iter().map(|f| f.1).sum(),
            files: files.iter().map(load).collect(),
            ..Weight::default()
        }
    }

    #[test]
    fn nur_deutlich_mehr_ist_eine_last() {
        let before = weight(&[("/", 300_000, false)]);
        let grown = |more| weight(&[("/", 300_000, false), ("/a.jpg", more, true)]);
        assert!(grown(8 * MB).burdens(Some(&before)));
        assert!(!grown(900_000).burdens(Some(&before)));
        assert!(!before.burdens(Some(&grown(8 * MB))), "leichter geworden");
        // Auf einer großen Seite fällt ein weiteres Megabyte nicht auf.
        let big = weight(&[("/", 5 * MB, false)]);
        assert!(!weight(&[("/", 6 * MB, false)]).burdens(Some(&big)));
        assert!(weight(&[("/", 8 * MB, false)]).burdens(Some(&big)));
    }

    #[test]
    fn beim_ersten_bauen_zaehlen_nur_zu_grosse_eigene_bilder() {
        assert!(weight(&[("/a.jpg", 8 * MB, true)]).burdens(None));
        assert!(!weight(&[("/a.jpg", 900_000, true)]).burdens(None));
        assert!(!weight(&[("/app.js", 8 * MB, false)]).burdens(None));
        assert!(!weight(&[("https://b.de/a.jpg", 8 * MB, true)]).burdens(None));
    }

    #[test]
    fn der_auftrag_nennt_groessen_und_die_kleinere_fassung() {
        let before = weight(&[("/a.jpg", 200_000, true)]);
        let mut now = weight(&[("/a.jpg", 8 * MB, true), ("/", 1_200, false)]);
        now.files[0].light = Some(Light {
            name: "leicht-ab.jpg".into(),
            bytes: 250_000,
            width: 1600,
            height: 900,
        });
        let text = now.order(Some(&before));
        assert!(text.contains("loads 8.0 MB. When the product was last finished it was 200 KB."));
        assert!(
            text.contains(
                "- /a.jpg: 8.0 MB (before: 200 KB). A version with 250 KB and 1600 x 900"
            )
        );
        assert!(text.contains(&format!("{DIR}/leicht-ab.jpg")));
        assert!(text.contains("- /: 2 KB."));
        assert!(!now.order(None).contains("last finished"));
        assert!(is_light("leicht-ab.webp") && !is_light("leicht-ab.png") && !is_light("a.jpg"));
    }
}
