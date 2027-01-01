//! Ein Bild der Startseite zum Weitergeben (ADR-0158): so, wie ein neuer Besucher sie
//! sieht, und ohne Einträge. Der Browser hat ein leeres Profil und erreicht nur die
//! vorbereiteten Dateien, keinen Dienst im Netz und keinen anderen auf diesem Rechner.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::browser::{Broken, Browser, Size};
use super::find::find_browser;
use super::page;
use super::serve::Server;
use super::visit::locale;

/// Dieses Seitenverhältnis zeigen WhatsApp, Signal und soziale Netze ungekürzt.
pub(crate) const WIDTH: u32 = 1200;
pub(crate) const HEIGHT: u32 = 630;
/// Größere Bilder zeigt WhatsApp nicht, die Grenze liegt bei 600 KB.
const MOST: usize = 500 * 1024;

pub(crate) struct Portrait {
    /// Die Seite, wie sie nach dem Laden im Browser steht.
    pub html: String,
    /// Fehlt, wenn nichts zu sehen ist.
    pub jpeg: Option<Vec<u8>>,
}

/// `None` ohne Browser oder wenn er versagt. Dann geht es ohne Bild weiter.
pub(crate) fn portrait(
    root: &Path,
    language: &str,
    own: Option<&Path>,
    cancel: &AtomicBool,
) -> Option<Portrait> {
    let server = Server::start(root).ok()?;
    let mut browser = find_browser(own)
        .iter()
        .find_map(|program| Browser::start_apart(program, server.port(), cancel).ok())?;
    draw(&mut browser, &server.url(), language).ok()
}

fn draw(browser: &mut Browser, url: &str, language: &str) -> Result<Portrait, Broken> {
    let size = Size {
        width: WIDTH,
        height: HEIGHT,
        scale: 1,
        mobile: false,
    };
    browser.open(url, size, locale(language))?;
    let empty = page::stays_empty(browser)?;
    let html = browser.evaluate("document.documentElement.outerHTML")?;
    let mut jpeg = None;
    if !empty {
        // Bringt Einblendungen zu Ende.
        page::moving(browser)?;
        for quality in [85, 65, 40] {
            let picture = browser.jpeg(quality)?;
            if picture.len() <= MOST {
                jpeg = Some(picture);
                break;
            }
        }
    }
    Ok(Portrait {
        html: html.as_str().unwrap_or_default().to_string(),
        jpeg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn zeigt_die_seite_und_erreicht_sonst_nichts() {
        if find_browser(None).is_empty() {
            eprintln!("Kein Browser auf diesem Rechner, Test entfällt.");
            return;
        }
        // Ein Dienst auf demselben Rechner, der echte Einträge hätte.
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = other.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in other.incoming().flatten() {
                let _ = stream.read(&mut [0; 1024]);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 6\r\nConnection: close\r\n\r\nGeheim",
                );
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let page = format!(
            "<!doctype html><title>x</title><h1>Hallo</h1><p id=a></p><p id=b></p><script>\
             for (const [host, id] of [['localhost', 'a'], ['127.0.0.1', 'b']])\
               fetch(`http://${{host}}:{port}/`).then(r => r.text(), () => 'gesperrt').then(t => document.getElementById(id).textContent = t);\
             </script>"
        );
        fs::write(dir.path().join("index.html"), page).unwrap();
        let seen = portrait(dir.path(), "de", None, &AtomicBool::new(false)).unwrap();
        assert!(!seen.html.contains("Geheim"), "{}", seen.html);
        assert_eq!(seen.html.matches(">gesperrt<").count(), 2, "{}", seen.html);
        let jpeg = seen.jpeg.unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg.len() <= MOST);

        // Eine leere Seite gibt kein Bild ab.
        fs::write(dir.path().join("index.html"), "<title>x</title>").unwrap();
        let seen = portrait(dir.path(), "de", None, &AtomicBool::new(false)).unwrap();
        assert!(seen.jpeg.is_none());
    }
}
