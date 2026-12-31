//! Kleine Startbilder der gesicherten Stände (ADR-0130), je Commit eines.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::folder;
use crate::storage::write_atomic;

/// Breite, bis zu der ein Bild verkleinert wird. Reicht für die Liste und zum
/// Vergrößern.
const WIDTH: usize = 640;
/// Mehr Speicher bekommt ein Bild beim Lesen nicht.
const MAX_MEMORY: usize = 128 * 1024 * 1024;

pub struct Album {
    dir: PathBuf,
}

fn is_commit(text: &str) -> bool {
    text.len() >= 7 && text.chars().all(|c| c.is_ascii_hexdigit())
}

impl Album {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn place(&self, commit: &str) -> Option<PathBuf> {
        is_commit(commit).then(|| self.dir.join(format!("{commit}.png")))
    }

    /// Legt ein verkleinertes Bild zu diesem Stand. Bilder von Ständen, die nicht
    /// in `known` stehen, gehen.
    pub fn take(&self, commit: &str, picture: &Path, known: &[&str]) -> io::Result<()> {
        let place = self
            .place(commit)
            .ok_or_else(|| io::Error::other("Dieser Stand ist nicht bekannt."))?;
        let small = shrink(&fs::read(picture)?)
            .ok_or_else(|| io::Error::other("Das Bild ließ sich nicht lesen."))?;
        folder::private_dir(&self.dir)?;
        write_atomic(&place, &small)?;
        for old in self.list().iter().filter(|c| !known.contains(&c.as_str())) {
            fs::remove_file(self.dir.join(format!("{old}.png")))?;
        }
        Ok(())
    }

    /// Nach dem Zurückgehen sieht der neue Stand aus wie der alte.
    pub fn again(&self, from: &str, to: &str) {
        if let (Some(from), Some(to)) = (self.find(from), self.place(to))
            && from != to
            && let Err(err) = fs::copy(from, to)
        {
            crate::diagnostics::fault("Startbild des Stands nicht übernommen", err);
        }
    }

    /// Die Commits, zu denen es ein Bild gibt.
    pub fn list(&self) -> Vec<String> {
        fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let commit = name.strip_suffix(".png")?;
                is_commit(commit).then(|| commit.to_string())
            })
            .collect()
    }

    pub fn find(&self, commit: &str) -> Option<PathBuf> {
        self.place(commit).filter(|file| file.is_file())
    }
}

/// Verkleinert ein PNG um ganze Faktoren, jeder Punkt ist der Mittelwert seines
/// Quadrats. Das Bild liegt im Projekt und könnte beschädigt oder riesig sein.
fn shrink(png: &[u8]) -> Option<Vec<u8>> {
    let limits = png::Limits { bytes: MAX_MEMORY };
    let mut decoder = png::Decoder::new_with_limits(io::Cursor::new(png), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let size = reader.output_buffer_size().filter(|s| *s <= MAX_MEMORY)?;
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).ok()?;
    let (width, height) = (info.width as usize, info.height as usize);
    let (depth, line) = (info.color_type.samples(), info.line_size);
    let by = width.div_ceil(WIDTH);
    let (w, h) = (width / by, height / by);
    if w == 0 || h == 0 {
        return None;
    }
    let mut small = Vec::with_capacity(w * h * depth);
    for y in 0..h {
        for x in 0..w {
            for channel in 0..depth {
                let sum: usize = (0..by * by)
                    .map(|i| {
                        let (px, py) = (x * by + i % by, y * by + i / by);
                        usize::from(pixels[py * line + px * depth + channel])
                    })
                    .sum();
                small.push(u8::try_from(sum / (by * by)).unwrap_or(u8::MAX));
            }
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, u32::try_from(w).ok()?, u32::try_from(h).ok()?);
    encoder.set_color(info.color_type);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&small).ok()?;
    writer.finish().ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        // Abwechselnd schwarze und weiße Spalten.
        let row = [[0u8; 3], [255; 3]].concat().repeat(width as usize / 2);
        writer
            .write_image_data(&row.repeat(height as usize))
            .unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn verkleinert_mit_mittelwerten_und_laesst_kleines_stehen() {
        let read = |png: &[u8]| {
            let mut reader = png::Decoder::new(io::Cursor::new(png.to_vec()))
                .read_info()
                .unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut pixels).unwrap();
            (info.width, info.height, pixels[0], pixels[3])
        };
        assert_eq!(
            read(&shrink(&picture(1280, 800)).unwrap()),
            (640, 400, 127, 127)
        );
        assert_eq!(
            read(&shrink(&picture(320, 200)).unwrap()),
            (320, 200, 0, 255)
        );
        assert!(shrink(b"kein Bild").is_none());
    }

    #[test]
    fn bilder_gehoeren_zu_bekannten_staenden() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("start.png");
        fs::write(&file, picture(4, 4)).unwrap();
        let album = Album::new(dir.path().join("bilder"));
        let (old, new) = ("aaaaaaa1", "aaaaaaa2");
        album.take(old, &file, &[old]).unwrap();
        album.again(old, new);
        assert!(album.find(new).is_some());
        album.take(new, &file, &[new]).unwrap();
        assert_eq!(album.list(), [new]);
        assert!(album.take("../boese", &file, &[]).is_err());
        assert!(album.find("../../start").is_none());
    }
}
