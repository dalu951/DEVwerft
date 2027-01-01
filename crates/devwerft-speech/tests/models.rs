//! Sprachmodelle laden, wählen und löschen, mit einem Server auf diesem Rechner.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use devwerft_speech::{Models, SpeechError, SpeechModel, catalog, voice};

const DATA: &[u8] = b"0123456789";
/// sha256 von `DATA`
const SUM: &str = "84d89877f0d4041efb6bf91a16f0248f2fd573e6af05c19f96bedb9f882f7882";

/// Liefert `DATA` und beachtet, ab welcher Stelle gefragt wird.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/modell.bin", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut from = 0;
            for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
                    from = range.trim_end_matches('-').parse().unwrap();
                }
                if line.is_empty() {
                    break;
                }
            }
            let rest = &DATA[from..];
            let end = DATA.len() - 1;
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                DATA.len(),
                rest.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(rest);
        }
    });
    address
}

fn model(id: &str, url: &str, sha256: &str) -> SpeechModel {
    SpeechModel {
        id: id.into(),
        url: url.into(),
        sha256: sha256.into(),
        size: DATA.len() as u64,
    }
}

fn one(dir: &std::path::Path, sha256: &str) -> Models {
    let url = serve();
    Models::new(
        dir.into(),
        vec![model("klein", &url, sha256)],
        model("stimme", &url, SUM),
    )
}

#[test]
fn laedt_prueft_waehlt_und_loescht() {
    let dir = tempfile::tempdir().unwrap();
    let url = serve();
    let models = Models::new(
        dir.path().join("neu"),
        vec![model("klein", &url, SUM), model("gross", &url, SUM)],
        model("stimme", &url, SUM),
    );
    assert_eq!(models.chosen(), None);
    assert_eq!(models.choose("klein"), Err(SpeechError::NoModel));
    let stop = Arc::default();
    let mut seen = Vec::new();
    models
        .install("klein", &stop, &mut |n| seen.push(n))
        .unwrap();
    assert_eq!(seen.last(), Some(&10));
    models.install("gross", &stop, &mut |_| {}).unwrap();
    assert_eq!(models.chosen().as_deref(), Some("gross"));
    models.choose("klein").unwrap();
    assert_eq!(models.chosen().as_deref(), Some("klein"));
    // Das kleine Hilfsmodell gehört dazu.
    assert!(dir.path().join("neu/stimme.bin").exists());
    // Fehlt das gewählte, hilft das andere aus.
    models.remove("klein").unwrap();
    assert_eq!(models.chosen().as_deref(), Some("gross"));
    models.remove("gross").unwrap();
    assert_eq!(models.chosen(), None);
    assert_eq!(models.remove("fremd"), Err(SpeechError::UnknownModel));
}

#[test]
fn setzt_einen_angefangenen_download_fort() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("klein.part"), &DATA[..6]).unwrap();
    let models = one(dir.path(), SUM);
    assert!(!models.installed("klein"));
    let mut seen = Vec::new();
    models
        .install("klein", &Arc::default(), &mut |n| seen.push(n))
        .unwrap();
    assert_eq!(seen.first(), Some(&6));
    assert_eq!(std::fs::read(dir.path().join("klein.bin")).unwrap(), DATA);
    assert!(!dir.path().join("klein.part").exists());
}

#[test]
fn falscher_inhalt_wird_nie_benutzt() {
    let dir = tempfile::tempdir().unwrap();
    let models = one(dir.path(), "falsch");
    let result = models.install("klein", &Arc::default(), &mut |_| {});
    assert_eq!(result, Err(SpeechError::Checksum));
    assert!(!dir.path().join("klein.bin").exists() && !dir.path().join("klein.part").exists());
}

#[test]
fn anhalten_ist_kein_fehler_im_modell() {
    let dir = tempfile::tempdir().unwrap();
    let models = one(dir.path(), SUM);
    let stop = Arc::new(AtomicBool::new(false));
    stop.store(true, Ordering::Relaxed);
    let result = models.install("klein", &stop, &mut |_| {});
    assert_eq!(result, Err(SpeechError::Stopped));
    assert!(!models.installed("klein"));
}

#[test]
fn die_liste_zeigt_auf_einen_festen_stand() {
    for model in catalog().into_iter().chain([voice()]) {
        assert!(model.url.starts_with("https://huggingface.co/"));
        assert!(!model.url.contains("/main/"));
        assert_eq!(model.sha256.len(), 64);
    }
}
