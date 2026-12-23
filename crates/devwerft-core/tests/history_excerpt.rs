//! Auszüge einer Unterhaltung für das Handy (ADR-0078).

use std::path::PathBuf;

use devwerft_core::harness::{HarnessKind, SessionEvent};
use devwerft_core::history::{QueueError, SessionRecord, Window};

const PLENTY: usize = 1_000_000;

fn record(texts: usize) -> SessionRecord {
    let mut record = SessionRecord::new("s", PathBuf::from("/geheim"), HarnessKind::Claude, 1);
    record.begin_turn("Auftrag", 1);
    for n in 1..texts {
        let text = format!("Text {n}");
        record.apply(&SessionEvent::Text { text }, 1);
    }
    record
}

#[test]
fn zeigt_erst_das_ende_und_dann_was_davor_steht() {
    let r = record(100);
    let end = r.excerpt(Window::End, PLENTY);
    assert_eq!((end.first, end.total, end.entries.len()), (40, 100, 60));
    assert_eq!(end.entries[59]["text"], "Text 99");
    let earlier = r.excerpt(Window::Before(end.first), PLENTY);
    assert_eq!((earlier.first, earlier.entries.len()), (0, 40));
    assert_eq!(earlier.entries[0]["type"], "task");
    assert!(!end.shifting);
}

#[test]
fn frischt_ab_einer_stelle_auf() {
    let r = record(100);
    let tail = r.excerpt(Window::From(97), PLENTY);
    assert_eq!((tail.first, tail.entries.len()), (97, 3));
    assert!(r.excerpt(Window::From(100), PLENTY).entries.is_empty());
    // Der Verlauf ist inzwischen kürzer: Dann kommt das Ende.
    assert_eq!(r.excerpt(Window::From(101), PLENTY).first, 40);
}

#[test]
fn bleibt_unter_der_grenze_und_kuerzt_lange_texte() {
    let mut r = record(3);
    let text = "ü\"".repeat(50_000);
    for _ in 0..10 {
        r.apply(&SessionEvent::Text { text: text.clone() }, 1);
    }
    let cut = r.excerpt(Window::End, 50_000);
    assert!(serde_json::to_string(&cut.entries).unwrap().len() <= 50_000);
    assert!(!cut.entries.is_empty() && cut.first + cut.entries.len() == cut.total);
    let shown = cut.entries[0]["text"].as_str().unwrap();
    assert!(shown.ends_with(" …") && shown.chars().count() < 6_010);
}

#[test]
fn nennt_weder_ordner_noch_kennung_beim_agenten() {
    let json = serde_json::to_string(&record(3).excerpt(Window::End, PLENTY)).unwrap();
    assert!(!json.contains("geheim"));
}

#[test]
fn nachrichten_vom_handy_sind_als_solche_erkennbar() {
    let mut r = record(1);
    r.enqueue("a", "vom Rechner", None).unwrap();
    r.enqueue_from_phone("b", "  vom Handy ").unwrap();
    assert_eq!(r.enqueue_from_phone("c", " "), Err(QueueError::Empty));
    // Auch nach einem Neustart der App.
    let mut r: SessionRecord = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert!(!r.begin_queued(2).unwrap().from_phone);
    let phone = r.begin_queued(3).unwrap();
    assert!(phone.from_phone);
    assert_eq!(phone.text, "vom Handy");
}
