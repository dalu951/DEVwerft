//! Vergleicht, wie die Startseite vor und nach einer Änderung aussieht
//! (ADR-0138). Uhrzeiten, Bewegtes und Zufälliges zählen nicht. Ob ein
//! Unterschied gewollt war, weiß nur der Mensch; er bekommt beide Bilder.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::browser::Size;
use super::model::{DIR, picture_file};
use super::visit::{COMPUTER, PHONE};
use crate::storage::write_atomic;

/// Kantenlänge eines Feldes in Pixeln der Seite. Verglichen wird der
/// Durchschnitt, damit eine andere Kantenglättung nicht auffällt.
const CELL: u32 = 16;
/// So weit darf ein Farbwert abweichen (von 255).
const TOLERANCE: u8 = 10;
/// Ab diesem Anteil der gestalteten Fläche sieht die Seite anders aus.
const NOTICED_PERCENT: usize = 15;
/// Weniger Felder sind immer nur eine Kleinigkeit.
const NOTICED_CELLS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum View {
    Computer,
    Phone,
}

impl View {
    pub(super) const ALL: [Self; 2] = [Self::Computer, Self::Phone];

    pub(super) fn size(self) -> Size {
        match self {
            Self::Computer => COMPUTER,
            Self::Phone => PHONE,
        }
    }

    pub(crate) fn width(self) -> u32 {
        self.size().width
    }

    pub(super) fn picture(self) -> &'static str {
        match self {
            Self::Computer => "start-computer.png",
            Self::Phone => "start-handy.png",
        }
    }
}

/// Ein Bereich der Seite: links, oben, rechts, unten.
pub type Area = [i32; 4];

/// Die Startseite, wie sie einmal aussah.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot {
    pub view: View,
    pub picture: String,
    /// Der gezeigte Stand.
    #[serde(default)]
    pub commit: String,
    /// Was sich auch ohne Änderung bewegt: Uhrzeiten, Animationen, Videos.
    #[serde(default)]
    pub moving: Vec<Area>,
    /// Texte, die sichtbar übereinanderliegen.
    #[serde(default)]
    pub overlaps: Vec<String>,
}

impl Shot {
    /// Übereinanderliegende Texte, die es auf `earlier` noch nicht gab.
    pub(crate) fn broken_since<'a>(
        &'a self,
        earlier: &'a Shot,
    ) -> impl Iterator<Item = &'a String> {
        let known: Vec<String> = earlier.overlaps.iter().map(|o| timeless(o)).collect();
        self.overlaps
            .iter()
            .filter(move |o| !known.contains(&timeless(o)))
    }
}

pub(crate) fn of(shots: &[Shot], view: View) -> Option<&Shot> {
    shots.iter().find(|s| s.view == view)
}

/// Zahlen ändern sich von selbst, etwa in einer Uhrzeit.
fn timeless(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect()
}

/// Legt die Bilder eines fertigen Stands beiseite, bevor der nächste Besuch sie
/// überschreibt. `at` gehört zum Probelauf: Nach einer Unterbrechung bleibt die
/// Kopie von damals, statt ein halb geändertes Produkt aufzunehmen.
pub(crate) fn put_aside(project: &Path, shots: &[Shot], earlier: &[Shot], at: i64) -> Vec<Shot> {
    let kept = |view| -> Option<Shot> {
        let old = of(earlier, view);
        let Some(shot) = of(shots, view) else {
            return old.cloned();
        };
        let Ok(picture) = copy(project, &shot.picture, at) else {
            return old.cloned();
        };
        // Was kaputtging und sich nicht reparieren ließ, bleibt ein Mangel.
        let overlaps = shot
            .overlaps
            .iter()
            .filter(|o| old.is_none_or(|old| !shot.broken_since(old).any(|new| new == *o)))
            .cloned()
            .collect();
        Some(Shot {
            picture,
            overlaps,
            ..shot.clone()
        })
    };
    View::ALL.into_iter().filter_map(kept).collect()
}

fn copy(project: &Path, name: &str, at: i64) -> io::Result<String> {
    let copy = format!("{}-{at}.png", name.trim_end_matches(".png"));
    if picture_file(project, &copy).is_none() {
        let from = picture_file(project, name).ok_or(io::ErrorKind::NotFound)?;
        write_atomic(&project.join(DIR).join(&copy), &fs::read(from)?)?;
    }
    Ok(copy)
}

/// Ein Bild, in Felder aufgeteilt.
pub(super) struct Mosaic {
    columns: usize,
    cells: Vec<[u8; 3]>,
    still: Vec<bool>,
}

impl Mosaic {
    /// `width` ist die Breite der Seite, `moving` steht in deren Pixeln.
    pub(super) fn new(png: &[u8], width: u32, moving: &[Area]) -> Option<Self> {
        let image = decode(png)?;
        let scale = (image.width / width).max(1);
        let edge = (CELL * scale) as usize;
        let columns = (image.width as usize).div_ceil(edge);
        let rows = (image.height as usize).div_ceil(edge);
        let mut sums = vec![[0u64; 4]; columns * rows];
        for (y, row) in image
            .pixels
            .chunks_exact(image.width as usize * image.samples)
            .enumerate()
        {
            for (x, pixel) in row.chunks_exact(image.samples).enumerate() {
                let sum = &mut sums[y / edge * columns + x / edge];
                for (i, part) in sum.iter_mut().take(3).enumerate() {
                    // Graue Bilder haben nur einen Wert.
                    let i = if image.samples < 3 { 0 } else { i };
                    *part += u64::from(pixel[i]);
                }
                sum[3] += 1;
            }
        }
        let cells = sums
            .iter()
            .map(|s| [0, 1, 2].map(|i| (s[i] / s[3].max(1)) as u8))
            .collect();
        let still = (0..columns * rows)
            .map(|i| {
                let at = |n: usize| (n * CELL as usize) as i32;
                let (left, top) = (at(i % columns), at(i / columns));
                let edge = CELL as i32;
                !moving.iter().any(|[l, t, r, b]| {
                    *l < left + edge && *r > left && *t < top + edge && *b > top
                })
            })
            .collect();
        Some(Self {
            columns,
            cells,
            still,
        })
    }

    /// Lässt weg, was zwischen zwei Aufnahmen desselben Stands anders ist, etwa
    /// ein zufälliger Spruch. Die Felder ringsum fallen mit weg: Dort ragt es nur ein
    /// wenig hinein, und zwei Aufnahmen können sich zufällig gleichen.
    pub(super) fn settle(&mut self, again: &Self) {
        if !self.fits(again) {
            return;
        }
        for i in (0..self.cells.len()).filter(|i| apart(self.cells[*i], again.cells[*i])) {
            let (row, column) = (i / self.columns, i % self.columns);
            for y in row.saturating_sub(1)..=row + 1 {
                for x in column.saturating_sub(1)..=(column + 1).min(self.columns - 1) {
                    if let Some(still) = self.still.get_mut(y * self.columns + x) {
                        *still = false;
                    }
                }
            }
        }
        for (still, again) in self.still.iter_mut().zip(&again.still) {
            *still &= again;
        }
    }

    fn fits(&self, other: &Self) -> bool {
        self.columns == other.columns && self.cells.len() == other.cells.len()
    }

    /// Sieht die Seite deutlich anders aus?
    pub(super) fn differs(&self, other: &Self) -> bool {
        if !self.fits(other) {
            return false;
        }
        let (mine, theirs) = (self.ground(), other.ground());
        let (mut changed, mut designed) = (0, 0);
        for i in (0..self.cells.len()).filter(|i| self.still[*i] && other.still[*i]) {
            let (a, b) = (self.cells[i], other.cells[i]);
            if apart(a, b) {
                changed += 1;
                designed += 1;
            } else if apart(a, mine) || apart(b, theirs) {
                designed += 1;
            }
        }
        changed >= NOTICED_CELLS && changed * 100 >= designed * NOTICED_PERCENT
    }

    /// Die häufigste Farbe: Leere Fläche soll den Anteil nicht verwässern.
    fn ground(&self) -> [u8; 3] {
        let mut counts = std::collections::BTreeMap::new();
        for cell in &self.cells {
            *counts.entry(*cell).or_insert(0) += 1;
        }
        let most = counts.into_iter().max_by_key(|(_, count)| *count);
        most.map(|(cell, _)| cell).unwrap_or_default()
    }
}

fn apart(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > TOLERANCE)
}

pub(super) struct Image {
    pub width: u32,
    pub height: u32,
    pub samples: usize,
    pub pixels: Vec<u8>,
}

pub(super) fn decode(png: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    Some(Image {
        width: info.width,
        height: info.height,
        samples: info.color_type.samples(),
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u32 = 320;

    /// Eine weiße Seite mit farbigen Flächen, `scale` Bildpunkte je Pixel.
    fn page(scale: u32, parts: &[(Area, u8)]) -> Vec<u8> {
        let (width, height) = (WIDTH * scale, 320 * scale);
        let mut pixels = vec![255u8; (width * height) as usize];
        for ([l, t, r, b], shade) in parts {
            for y in t * scale as i32..b * scale as i32 {
                for x in l * scale as i32..r * scale as i32 {
                    pixels[(y * width as i32 + x) as usize] = *shade;
                }
            }
        }
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    fn mosaic(png: &[u8], moving: &[Area]) -> Mosaic {
        Mosaic::new(png, WIDTH, moving).unwrap()
    }

    const TITLE: (Area, u8) = ([16, 16, 304, 48], 40);
    const LIST: (Area, u8) = ([16, 96, 304, 200], 120);

    #[test]
    fn verschobenes_faellt_auf_kleinigkeiten_nicht() {
        for scale in [1, 2] {
            let before = mosaic(&page(scale, &[TITLE, LIST]), &[]);
            let look = |parts: &[(Area, u8)]| mosaic(&page(scale, parts), &[]).differs(&before);
            assert!(!look(&[TITLE, LIST]));
            assert!(look(&[TITLE, ([16, 160, 304, 264], 120)]), "verschoben");
            assert!(look(&[TITLE]), "Liste fehlt");
            assert!(look(&[TITLE, LIST, ([0, 208, 320, 320], 0)]), "Neues");
            // Ein Knopf in anderer Farbe und eine andere Kantenglättung.
            assert!(!look(&[TITLE, LIST, ([16, 112, 80, 144], 60)]));
            assert!(!look(&[([16, 16, 304, 48], 44), LIST]));
        }
    }

    #[test]
    fn eine_andere_uhrzeit_zaehlt_nicht() {
        let clock = [0, 224, 320, 304];
        let nine = page(1, &[TITLE, ([100, 224, 200, 304], 0)]);
        let ten = page(1, &[TITLE, ([60, 224, 260, 304], 0)]);
        assert!(mosaic(&ten, &[]).differs(&mosaic(&nine, &[])));
        // Es genügt, wenn eine der beiden Aufnahmen die Uhr kennt.
        assert!(!mosaic(&ten, &[clock]).differs(&mosaic(&nine, &[])));
        assert!(!mosaic(&ten, &[]).differs(&mosaic(&nine, &[clock])));
    }

    #[test]
    fn zufaelliges_verraet_sich_beim_zweiten_blick() {
        let quote = |shade| page(1, &[TITLE, ([16, 224, 304, 304], shade)]);
        let before = mosaic(&quote(0), &[]);
        let mut now = mosaic(&quote(90), &[]);
        assert!(now.differs(&before));
        now.settle(&mosaic(&quote(180), &[]));
        assert!(!now.differs(&before));

        // Ragt es nur ein wenig in ein Feld, gleichen sich dort beide Aufnahmen.
        let bar = |shade| page(1, &[TITLE, ([0, 222, 320, 306], shade)]);
        let mut now = mosaic(&bar(120), &[]);
        now.settle(&mosaic(&bar(180), &[]));
        assert!(!now.differs(&mosaic(&bar(0), &[])));
        // Anderes auf der Seite zählt weiter.
        assert!(now.differs(&mosaic(&page(1, &[LIST]), &[])));
    }

    #[test]
    fn unpassende_bilder_gelten_nicht_als_anders() {
        let before = mosaic(&page(1, &[TITLE]), &[]);
        let double = page(2, &[LIST]);
        let other = Mosaic::new(&double, 2 * WIDTH, &[]).unwrap();
        assert!(!other.differs(&before));
        assert!(Mosaic::new(b"kein bild", WIDTH, &[]).is_none());
    }

    fn shot(overlaps: &[&str]) -> Shot {
        Shot {
            view: View::Computer,
            picture: View::Computer.picture().into(),
            commit: "a".into(),
            moving: Vec::new(),
            overlaps: overlaps.iter().map(|o| o.to_string()).collect(),
        }
    }

    #[test]
    fn nur_neue_ueberlappungen_sind_ein_bruch() {
        let before = shot(&["„9:59“ / „Logo“"]);
        let now = shot(&["„7:01“ / „Logo“", "„A“ / „B“"]);
        let broken: Vec<_> = now.broken_since(&before).collect();
        assert_eq!(broken, ["„A“ / „B“"]);
    }

    #[test]
    fn beiseitegelegt_wird_je_probelauf_nur_einmal() {
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join(DIR);
        fs::create_dir_all(&place).unwrap();
        let file = place.join("start-computer.png");
        let shots = [shot(&["„A“ / „B“"])];
        // Ohne Bild bleibt der frühere Vergleichsstand.
        let old = [shot(&[])];
        assert_eq!(put_aside(dir.path(), &shots, &old, 7), old);

        fs::write(&file, "gut").unwrap();
        let first = put_aside(dir.path(), &shots, &old, 7);
        assert_eq!(first[0].picture, "start-computer-7.png");
        // Ein Mangel, der seit dem früheren Stand dazukam, bleibt einer.
        assert_eq!(first[0].overlaps, Vec::<String>::new());
        assert_eq!(put_aside(dir.path(), &shots, &[], 7)[0].overlaps.len(), 1);

        // Nach einer Unterbrechung liegt hier schon das geänderte Produkt.
        fs::write(&file, "halb").unwrap();
        put_aside(dir.path(), &shots, &old, 7);
        let kept = place.join("start-computer-7.png");
        assert_eq!(fs::read_to_string(kept).unwrap(), "gut");
    }
}
