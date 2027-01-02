//! Name und Symbol für den Startbildschirm (ADR-0109). Ergänzt wird nur die
//! vorbereitete Kopie, nie das Projekt. Was das Produkt selbst mitbringt, gilt.

use std::borrow::Cow;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use ab_glyph::{Font, FontRef, ScaleFont, point};
use regex::Regex;
use serde_json::json;

use super::host::{PublishError, title};
use super::markup::{plain, quoted};
use crate::design::{self, Rgb, Value};

const MANIFEST: &str = "app-manifest.json";
const SMALL: (&str, u32) = ("app-icon-192.png", 192);
pub(super) const LARGE: (&str, u32) = ("app-icon-512.png", 512);
/// Kleinere Bilder nimmt kein Handy als Symbol.
const LEAST: u32 = 180;
/// Farbe ohne gewähltes Design.
const PLAIN: Rgb = Rgb(0x1d, 0x4e, 0xd8);
/// Inter Extra Bold, nur Großbuchstaben und Ziffern.
const LETTERS: &[u8] = include_bytes!("symbol/inter.ttf");

static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").expect("Muster"));
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<link\b[^>]*>").expect("Muster"));
static REL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\brel\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"']+))"#).expect("Muster")
});
static HREF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>"']+))"#).expect("Muster")
});
/// Wohin die Angaben kommen: hinter den Titel, sonst so weit vorn wie möglich.
static PLACES: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    [
        r"(?is)^.*?</title\s*>",
        r"(?is)<head(?:\s[^>]*)?>",
        r"(?is)<html(?:\s[^>]*)?>",
        r"(?is)<!doctype[^>]*>",
    ]
    .map(|pattern| Regex::new(pattern).expect("Muster"))
});

struct Link {
    rel: String,
    href: String,
}

impl Link {
    fn is(&self, rel: &str) -> bool {
        self.rel
            .split_whitespace()
            .any(|r| r.eq_ignore_ascii_case(rel))
    }
}

/// Auskommentiertes zählt nicht. Gleich lang ersetzt, bleiben alle Stellen gültig.
fn visible(html: &str) -> Cow<'_, str> {
    COMMENT.replace_all(html, |c: &regex::Captures| " ".repeat(c[0].len()))
}

fn links(html: &str) -> Vec<Link> {
    let value = |pattern: &Regex, tag: &str| {
        pattern
            .captures(tag)
            .and_then(|c| {
                c.iter()
                    .skip(1)
                    .flatten()
                    .next()
                    .map(|m| m.as_str().to_string())
            })
            .unwrap_or_default()
    };
    LINK.find_iter(html)
        .map(|tag| Link {
            rel: value(&REL, tag.as_str()),
            href: value(&HREF, tag.as_str()),
        })
        .collect()
}

/// Ergänzt die Seite in `root` und nennt die neuen Dateien und ob sich die Seite
/// wie eine App ablegen lässt. `project` trägt das Design.
pub(super) fn add(
    root: &Path,
    project: &Path,
    folder: &str,
) -> Result<(Vec<String>, bool), PublishError> {
    let index = root.join("index.html");
    let plain = |file: &Path| fs::symlink_metadata(file).is_ok_and(|m| m.is_file());
    // Keine Startseite oder keine in UTF-8: nichts anfassen.
    let Some(html) = plain(&index)
        .then(|| fs::read_to_string(&index).ok())
        .flatten()
    else {
        return Ok((Vec::new(), false));
    };
    let seen = visible(&html);
    let links = links(&seen);
    if links.iter().any(|l| l.is("manifest")) {
        return Ok((Vec::new(), true));
    }
    let new = [MANIFEST, SMALL.0, LARGE.0];
    if new
        .iter()
        .any(|name| fs::symlink_metadata(root.join(name)).is_ok())
    {
        return Ok((Vec::new(), false));
    }

    let save = |name: &str, content: &[u8]| {
        fs::write(root.join(name), content).map_err(|e| PublishError::Local(format!("{name}: {e}")))
    };
    let name = app_name(title(&seen), folder);
    let color = primary(project);
    let mut added = vec![MANIFEST.to_string()];
    let (icons, touch) = match own_icon(root, &links) {
        Some((path, size)) => (
            json!([{"src": path, "sizes": format!("{size}x{size}"), "type": "image/png"}]),
            path,
        ),
        None => {
            let letter = name.chars().find(|c| c.is_alphanumeric());
            for (file, size) in [SMALL, LARGE] {
                save(file, &symbol(letter, color, size)?)?;
                added.push(file.to_string());
            }
            // Das Zeichen sitzt weit genug innen, um rund beschnitten zu werden.
            let icon = |(file, size): (&str, u32), purpose| json!({"src": file, "sizes": format!("{size}x{size}"), "type": "image/png", "purpose": purpose});
            (
                json!([
                    icon(SMALL, "any"),
                    icon(LARGE, "any"),
                    icon(SMALL, "maskable"),
                    icon(LARGE, "maskable")
                ]),
                SMALL.0.to_string(),
            )
        }
    };
    let manifest = json!({
        "name": name,
        // Relativ, damit es auch in einem Unterordner des Webspace stimmt.
        "start_url": "./",
        "scope": "./",
        "display": "standalone",
        "theme_color": color.hex(),
        "background_color": color.hex(),
        "icons": icons,
    });
    save(MANIFEST, format!("{manifest:#}\n").as_bytes())?;

    let mut tags = format!("\n<link rel=\"manifest\" href=\"{MANIFEST}\">");
    if !links.iter().any(|l| l.is("apple-touch-icon")) {
        tags.push_str(&format!(
            "\n<link rel=\"apple-touch-icon\" href=\"{}\">",
            quoted(&touch)
        ));
    }
    let at = place(&html);
    save(
        "index.html",
        format!("{}{tags}{}", &html[..at], &html[at..]).as_bytes(),
    )?;
    Ok((added, true))
}

/// Stelle in der Seite, an die Angaben für den Browser gehören.
pub(super) fn place(html: &str) -> usize {
    let seen = visible(html);
    PLACES
        .iter()
        .find_map(|place| place.find(&seen).filter(|m| !in_body(m.as_str())))
        .map_or(0, |found| found.end())
}

/// Auch Bilder haben Titel, die zählen nicht als Titel der Seite.
pub(super) fn in_body(before: &str) -> bool {
    let before = before.to_ascii_lowercase();
    before.contains("<body") || before.contains("<svg")
}

/// Der Name unter dem Symbol: der Titel ohne Zusätze wie „– Startseite“.
fn app_name(title: Option<&str>, folder: &str) -> String {
    const GENERIC: [&str; 5] = ["startseite", "start", "home", "willkommen", "welcome"];
    let title = plain(title.unwrap_or_default());
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    [" – ", " — ", " - ", " | ", " · "]
        .iter()
        .fold(vec![title.as_str()], |parts, by| {
            parts.into_iter().flat_map(|p| p.split(by)).collect()
        })
        .into_iter()
        .map(str::trim)
        .find(|part| !part.is_empty() && !GENERIC.contains(&part.to_lowercase().as_str()))
        .unwrap_or(folder)
        .to_string()
}

fn primary(project: &Path) -> Rgb {
    design::load(project)
        .ok()
        .flatten()
        .and_then(
            |choice| match design::derive(&choice).light.get("color-primary") {
                Some(Value::Color(color)) => Some(*color),
                _ => None,
            },
        )
        .unwrap_or(PLAIN)
}

/// Das größte eigene Symbol, das ein Handy annimmt: ein quadratisches PNG.
fn own_icon(root: &Path, links: &[Link]) -> Option<(String, u32)> {
    links
        .iter()
        .filter(|l| l.is("icon") || l.is("apple-touch-icon"))
        .filter_map(|l| {
            let path = l.href.split(['?', '#']).next()?;
            let path = path.trim_start_matches("./").trim_start_matches('/');
            let file = crate::trial::serve::find(root, path)?;
            let reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(file).ok()?))
                .read_info()
                .ok()?;
            let (width, height) = reader.info().size();
            (width == height && width >= LEAST).then(|| (path.to_string(), width))
        })
        .max_by_key(|(_, size)| *size)
}

/// Ein Buchstabe auf farbigem Grund, ohne passenden Buchstaben ein Ring.
fn symbol(letter: Option<char>, color: Rgb, size: u32) -> Result<Vec<u8>, PublishError> {
    let failed =
        |e: String| PublishError::Local(format!("Das Symbol ließ sich nicht zeichnen: {e}"));
    let ink = design::on(color);
    let side = size as f32;
    let mut cover = vec![0f32; (size * size) as usize];
    let font = FontRef::try_from_slice(LETTERS).map_err(|e| failed(e.to_string()))?;
    let glyph = letter
        .and_then(|c| c.to_uppercase().next())
        .map(|c| font.glyph_id(c))
        .filter(|id| id.0 != 0)
        .and_then(|id| {
            let scale = side * 0.62;
            let outline = font.outline_glyph(id.with_scale(scale))?;
            let height = font.as_scaled(scale).height();
            debug_assert!(height > 0.0);
            let bounds = outline.px_bounds();
            let middle = point(
                (side - bounds.width()) / 2.0 - bounds.min.x,
                (side - bounds.height()) / 2.0 - bounds.min.y,
            );
            font.outline_glyph(id.with_scale_and_position(scale, middle))
        });
    match glyph {
        Some(outline) => {
            let corner = outline.px_bounds().min;
            outline.draw(|x, y, amount| {
                let (x, y) = (x + corner.x.max(0.0) as u32, y + corner.y.max(0.0) as u32);
                if x < size && y < size {
                    cover[(y * size + x) as usize] = amount.min(1.0);
                }
            });
        }
        None => {
            for (i, amount) in cover.iter_mut().enumerate() {
                let (x, y) = (i as u32 % size, i as u32 / size);
                let away = |v: u32| v as f32 + 0.5 - side / 2.0;
                let radius = away(x).hypot(away(y));
                *amount = (side * 0.06 - (radius - side * 0.2).abs() + 0.5).clamp(0.0, 1.0);
            }
        }
    }
    let mix = |back: u8, front: u8, amount: f32| {
        (f32::from(back) + (f32::from(front) - f32::from(back)) * amount).round() as u8
    };
    let pixels: Vec<u8> = cover
        .iter()
        .flat_map(|a| {
            [
                mix(color.0, ink.0, *a),
                mix(color.1, ink.1, *a),
                mix(color.2, ink.2, *a),
            ]
        })
        .collect();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size, size);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|e| failed(e.to_string()))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::browser::Browser;
    use crate::trial::find_browser;
    use crate::trial::serve::Server;
    use std::sync::atomic::AtomicBool;

    fn page(html: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("index.html"), html).unwrap();
        dir
    }

    fn added(dir: &tempfile::TempDir) -> (Vec<String>, bool) {
        add(dir.path(), dir.path(), "mein-ordner").unwrap()
    }

    fn html(dir: &tempfile::TempDir) -> String {
        fs::read_to_string(dir.path().join("index.html")).unwrap()
    }

    fn manifest(dir: &tempfile::TempDir) -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.path().join(MANIFEST)).unwrap()).unwrap()
    }

    #[test]
    fn name_aus_dem_titel() {
        for (title, expected) in [
            (Some("Gießplan – Pflanzen im Blick"), "Gießplan"),
            (Some("Startseite | Obst &amp; Gemüse"), "Obst & Gemüse"),
            (Some("Koch-\n  Buch"), "Koch- Buch"),
            (Some("Home"), "mein-ordner"),
            (Some("  "), "mein-ordner"),
            (None, "mein-ordner"),
        ] {
            assert_eq!(app_name(title, "mein-ordner"), expected);
        }
    }

    #[test]
    fn ergaenzt_die_seite_an_der_richtigen_stelle() {
        for (before, start) in [
            (
                "<!doctype html><head><meta charset=utf-8><!-- <title>Alt</title> --><title>A</title><script></script></head><p>x",
                "<!doctype html><head><meta charset=utf-8><!-- <title>Alt</title> --><title>A</title>\n<link rel=\"manifest\"",
            ),
            (
                "<head lang=de></head><body><svg><title>Bild</title></svg>",
                "<head lang=de>\n<link rel=\"manifest\"",
            ),
            (
                "<!DOCTYPE html>\n<p>x",
                "<!DOCTYPE html>\n<link rel=\"manifest\"",
            ),
            ("<p>x", "\n<link rel=\"manifest\""),
        ] {
            let dir = page(before);
            let (files, app) = added(&dir);
            assert!(app);
            assert_eq!(files, [MANIFEST, SMALL.0, LARGE.0]);
            let after = html(&dir);
            assert!(after.starts_with(start), "{after}");
            assert_eq!(
                after.matches('\n').count(),
                before.matches('\n').count() + 2
            );
        }
    }

    #[test]
    fn eigenes_bleibt_unberuehrt() {
        let own = "<title>A</title><link href='x.json' rel='manifest'>";
        let dir = page(own);
        assert_eq!(added(&dir), (Vec::new(), true));
        assert_eq!(html(&dir), own);
        // Auskommentiert zählt es nicht.
        let dir = page("<title>A</title><!-- <link rel=manifest href=x.json> -->");
        assert_eq!(added(&dir).0.len(), 3);
        // Eine gleichnamige Datei des Produkts wird nie ersetzt.
        let dir = page("<title>A</title>");
        fs::write(dir.path().join(SMALL.0), "eigen").unwrap();
        assert_eq!(added(&dir), (Vec::new(), false));
        assert_eq!(html(&dir), "<title>A</title>");
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(added(&empty), (Vec::new(), false));
    }

    #[test]
    fn eigenes_symbol_geht_vor() {
        let dir = page(
            "<title>A</title><link rel=\"icon\" href=\"/klein.png\"><link rel='shortcut icon' href='./logo.png?v=2'>",
        );
        let draw = |name: &str, size| {
            fs::write(
                dir.path().join(name),
                symbol(Some('L'), PLAIN, size).unwrap(),
            )
            .unwrap();
        };
        draw("klein.png", 32);
        draw("logo.png", 256);
        assert_eq!(added(&dir).0, [MANIFEST]);
        assert_eq!(manifest(&dir)["icons"][0]["src"], "logo.png");
        assert_eq!(manifest(&dir)["icons"][0]["sizes"], "256x256");
        assert!(html(&dir).contains("<link rel=\"apple-touch-icon\" href=\"logo.png\">"));
        // Ein Bild außerhalb der Seite zählt nicht.
        let dir = page(
            "<title>A</title><link rel=icon href=../logo.png><link rel=apple-touch-icon href=weg.png>",
        );
        assert_eq!(added(&dir).0.len(), 3);
        assert_eq!(html(&dir).matches("apple-touch-icon").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symbolpfad_mit_anfuehrungszeichen_wird_maskiert() {
        let name = "logo\" onload=\"x.png";
        let dir = page(&format!("<title>A</title><link rel='icon' href='{name}'>"));
        fs::write(
            dir.path().join(name),
            symbol(Some('L'), PLAIN, 256).unwrap(),
        )
        .unwrap();
        assert_eq!(added(&dir).0, [MANIFEST]);
        let after = html(&dir);
        assert!(
            after
                .contains("<link rel=\"apple-touch-icon\" href=\"logo&quot; onload=&quot;x.png\">"),
            "{after}"
        );
        assert!(!after.contains("href=\"logo\" onload="), "{after}");
    }

    #[test]
    fn farbe_aus_dem_design() {
        let dir = page("<title>A</title>");
        let mut choice = design::styles().remove(0).choice;
        choice.primary = "#b91c1c".into();
        design::write(dir.path(), &choice).unwrap();
        added(&dir);
        let color = manifest(&dir)["theme_color"].as_str().unwrap().to_string();
        assert_eq!(color, primary(dir.path()).hex());
        assert_ne!(color, PLAIN.hex());
    }

    #[test]
    fn symbol_zeigt_ein_zeichen_in_der_mitte() {
        for letter in [
            Some('g'),
            Some('Ä'),
            Some('ß'),
            Some('Ж'),
            Some('7'),
            Some('猫'),
            None,
        ] {
            let png = symbol(letter, PLAIN, 192).unwrap();
            let mut reader = png::Decoder::new(std::io::Cursor::new(png))
                .read_info()
                .unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut pixels).unwrap();
            let inked: Vec<(i32, i32)> = pixels
                .chunks(3)
                .enumerate()
                .filter(|(_, p)| *p != [PLAIN.0, PLAIN.1, PLAIN.2])
                .map(|(i, _)| (i as i32 % 192, i as i32 / 192))
                .collect();
            assert!(inked.len() > 1500, "{letter:?}: {}", inked.len());
            // Innerhalb des Kreises, den Android höchstens stehen lässt.
            for (x, y) in inked {
                assert!((x - 96).pow(2) + (y - 96).pow(2) < 77 * 77, "{letter:?}");
            }
        }
    }

    /// Der Browser selbst urteilt, mit seinem Verhalten und nicht mit unserem.
    #[test]
    fn chromium_haelt_die_seite_fuer_installierbar() {
        let programs = find_browser(None);
        let Some(program) = programs.first() else {
            eprintln!("Kein Browser auf diesem Rechner, Test entfällt.");
            return;
        };
        let dir = page("<!doctype html><html lang=de><head><title>Gießplan</title></head><p>Hallo");
        let cancel = AtomicBool::new(false);
        let server = Server::start(dir.path()).unwrap();
        let mut browser =
            Browser::start(program, &cancel).unwrap_or_else(|err| panic!("kein Start: {err:?}"));
        let mut problems = || {
            browser
                .install_problems(&server.url())
                .unwrap_or_else(|_| panic!("keine Auskunft"))
        };
        assert_eq!(problems(), ["no-manifest"]);
        assert!(added(&dir).1);
        assert_eq!(problems(), Vec::<String>::new());
    }
}
