//! Was ein Lauf mit Gemini CLI kostet, aus den Unterhaltungen, die es selbst
//! unter `~/.gemini/tmp` mitschreibt. Zählt jede neue Unterhaltung auf dem
//! Rechner mit, also eher zu viel als zu wenig.

use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::Value;

const PAUSE: Duration = Duration::from_secs(2);
/// So oft wird neu gelesen, wenn dabei eine Datei verschwindet.
const TRIES: usize = 10;

/// Dollar je Million Tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prices {
    input: f64,
    cached: f64,
    output: f64,
}

impl FromStr for Prices {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let numbers: Vec<f64> = text
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .filter(|n: &f64| n.is_finite() && *n > 0.0)
            .collect();
        match numbers[..] {
            [input, cached, output] if text.split(',').count() == 3 => Ok(Self {
                input,
                cached,
                output,
            }),
            _ => {
                Err("PROBELAUF_PREISE braucht drei Zahlen: Eingabe,Zwischenspeicher,Ausgabe".into())
            }
        }
    }
}

/// Ordner, in dem Gemini CLI seine Unterhaltungen ablegt.
pub fn records() -> Result<PathBuf, Box<dyn Error>> {
    let home = ["GEMINI_CLI_HOME", "HOME", "USERPROFILE"]
        .iter()
        .find_map(std::env::var_os)
        .ok_or("Der Benutzerordner ist unbekannt.")?;
    Ok(PathBuf::from(home).join(".gemini/tmp"))
}

/// Verbrauch jeder Antwort. Dieselbe Antwort steht oft mehrmals in der Datei,
/// es gilt der letzte Stand.
type Answers = HashMap<(PathBuf, String), f64>;

/// Gemini CLI ersetzt und entfernt Mitschriften, während hier gelesen wird. Dann
/// gilt der ganze Ordner noch einmal: Nur auslassen könnte Kosten übersehen.
fn read(folder: &Path, prices: Prices, answers: &mut Answers) -> std::io::Result<()> {
    for _ in 1..TRIES {
        match read_once(folder, prices, answers) {
            // Windows meldet eine gerade gelöschte Datei als gesperrt.
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
    read_once(folder, prices, answers)
}

fn read_once(folder: &Path, prices: Prices, answers: &mut Answers) -> std::io::Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            read_once(&path, prices, answers)?;
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            let text = std::fs::read(&path)?;
            for line in String::from_utf8_lossy(&text).lines() {
                // Die letzte Zeile ist vielleicht erst halb geschrieben.
                let Ok(line) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                if let (Some(id), Some(cost)) = (line["id"].as_str(), cost(&line["tokens"], prices))
                {
                    answers.insert((path.clone(), id.to_string()), cost);
                }
            }
        }
    }
    Ok(())
}

/// `input` enthält die zwischengespeicherte Eingabe, `output` das Nachdenken nicht.
fn cost(tokens: &Value, prices: Prices) -> Option<f64> {
    let count = |name: &str| tokens[name].as_u64().unwrap_or_default() as f64;
    tokens.as_object()?;
    let cached = count("cached").min(count("input"));
    let fresh = count("input") - cached + count("tool");
    let output = count("output") + count("thoughts");
    Some((fresh * prices.input + cached * prices.cached + output * prices.output) / 1e6)
}

pub struct Bill {
    folder: PathBuf,
    prices: Prices,
}

impl Bill {
    pub fn new(folder: PathBuf, prices: Prices) -> Self {
        Self { folder, prices }
    }

    /// Alles, was bisher mitgeschrieben ist.
    pub fn total(&self) -> std::io::Result<f64> {
        let mut answers = Answers::new();
        read(&self.folder, self.prices, &mut answers)?;
        Ok(answers.values().sum())
    }

    /// Was seit dem letzten Stand (`stand_usd`) ohne Abrechnung (`kosten_usd`)
    /// im Ablauf dazukam. `None`, wenn jeder Schritt abgerechnet ist.
    pub fn unpaid(&self, log: &str) -> std::io::Result<Option<f64>> {
        let mut open = None;
        for line in log.lines() {
            let entry = serde_json::from_str::<Value>(line).unwrap_or_default();
            let entry = &entry["eintrag"];
            if let Some(start) = entry["stand_usd"].as_f64() {
                // Der erste offene Stand zählt, sonst fehlte ein Schritt davor.
                open = open.or(Some(start));
            } else if entry["kosten_usd"].is_f64() {
                open = None;
            }
        }
        open.map(|start| Ok((self.total()? - start).max(0.0)))
            .transpose()
    }

    /// Rechnet ab jetzt mit und setzt `cancel`, sobald `left` Dollar weg sind
    /// oder sich nicht mehr mitrechnen lässt.
    pub fn watch(&self, left: f64, cancel: Arc<AtomicBool>) -> Watch {
        let (folder, prices) = (self.folder.clone(), self.prices);
        let spent = move |answers: &mut Answers| {
            read(&folder, prices, answers).map(|()| answers.values().sum::<f64>())
        };
        // Was einmal gezählt ist, bleibt gezählt, auch wenn die Mitschrift geht.
        let mut answers = Answers::new();
        let before = spent(&mut answers).map_err(|e| e.to_string());
        let done = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&done);
        let counting = std::thread::spawn(move || {
            let before = before?;
            loop {
                let last = ended.load(Ordering::Relaxed);
                let own = spent(&mut answers).map(|sum| sum - before);
                if own.as_ref().map_or(true, |own| *own >= left) {
                    cancel.store(true, Ordering::Relaxed);
                }
                match own {
                    Err(err) => return Err(err.to_string()),
                    // Ohne Mitschrift gälte jeder Schritt als umsonst.
                    Ok(own) if last && own <= 0.0 => {
                        return Err("Gemini CLI hat keinen Verbrauch mitgeschrieben.".into());
                    }
                    Ok(own) if last => return Ok(own),
                    Ok(_) => std::thread::park_timeout(PAUSE),
                }
            }
        });
        Watch { done, counting }
    }
}

pub struct Watch {
    done: Arc<AtomicBool>,
    counting: JoinHandle<Result<f64, String>>,
}

impl Watch {
    /// Kosten seit [`Bill::watch`].
    pub fn finish(self) -> Result<f64, String> {
        self.done.store(true, Ordering::Relaxed);
        self.counting.thread().unpark();
        self.counting
            .join()
            .unwrap_or_else(|_| Err("Das Mitrechnen ist abgebrochen.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const PRICES: &str = "2, 0.1, 10";

    fn answer(id: &str, input: u64) -> String {
        format!(
            r#"{{"id":"{id}","type":"gemini","tokens":{{"input":{input},"output":100000,"cached":500000,"thoughts":100000,"tool":0,"total":0}}}}"#
        )
    }

    fn chats(root: &Path) -> PathBuf {
        let dir = root.join("projekt/chats");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn preise_brauchen_drei_zahlen() {
        assert!(PRICES.parse::<Prices>().is_ok());
        for wrong in ["", "1,2", "1,x,3", "1,2,3,4", "1,2,x,4", "0,1,2", "NaN,1,2"] {
            assert!(wrong.parse::<Prices>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn zaehlt_nur_neues_und_jede_antwort_einmal() {
        let root = tempfile::tempdir().unwrap();
        let dir = chats(root.path());
        std::fs::write(dir.join("alt.jsonl"), answer("a", 9_000_000)).unwrap();
        let bill = Bill::new(root.path().into(), PRICES.parse().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let watch = bill.watch(100.0, Arc::clone(&cancel));
        // Der erste Stand der Antwort wird ersetzt, die halbe Zeile zählt nicht.
        let lines = [
            answer("b", 600_000),
            answer("b", 1_500_000),
            "{\"id\":".into(),
        ];
        std::fs::write(dir.join("neu.jsonl"), lines.join("\n")).unwrap();
        // 1 Mio. neu = 2 $, 0,5 Mio. gespeichert = 0,05 $, 0,2 Mio. Ausgabe = 2 $.
        assert!((watch.finish().unwrap() - 4.05).abs() < 1e-9);
        assert!(!cancel.load(Ordering::Relaxed));
    }

    #[test]
    fn verschwindende_mitschriften_halten_nicht_an() {
        let root = tempfile::tempdir().unwrap();
        let dir = chats(root.path());
        // 1 Mio. neu, 0,5 Mio. gespeichert, 0,2 Mio. Ausgabe.
        std::fs::write(dir.join("bleibt.jsonl"), answer("a", 1_500_000)).unwrap();
        let prices: Prices = PRICES.parse().unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let file = dir.join("wechselt.jsonl");
                    let _ = std::fs::write(&file, "{}");
                    let _ = std::fs::remove_file(&file);
                    std::thread::sleep(Duration::from_micros(200));
                }
            });
            let sums: Vec<_> = (0..300)
                .map(|_| Bill::new(root.path().into(), prices).total())
                .collect();
            done.store(true, Ordering::Relaxed);
            for sum in sums {
                assert!((sum.unwrap() - 4.05).abs() < 1e-9);
            }
        });
    }

    #[test]
    fn gezaehltes_bleibt_gezaehlt() {
        let root = tempfile::tempdir().unwrap();
        let file = chats(root.path()).join("neu.jsonl");
        let bill = Bill::new(root.path().into(), PRICES.parse().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let watch = bill.watch(4.0, Arc::clone(&cancel));
        // Erst nach dem ersten Lesen, sonst gälte die Antwort als alt.
        std::fs::write(&file, answer("a", 1_500_000)).unwrap();
        let since = Instant::now();
        while !cancel.load(Ordering::Relaxed) {
            assert!(since.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_file(&file).unwrap();
        assert!((watch.finish().unwrap() - 4.05).abs() < 1e-9);
    }

    #[test]
    fn haelt_mitten_im_schritt_an() {
        let root = tempfile::tempdir().unwrap();
        let bill = Bill::new(root.path().into(), PRICES.parse().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let watch = bill.watch(4.0, Arc::clone(&cancel));
        std::fs::write(chats(root.path()).join("neu.jsonl"), answer("b", 1_500_000)).unwrap();
        let started = Instant::now();
        while !cancel.load(Ordering::Relaxed) {
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(watch.finish().unwrap() > 4.0);
    }

    #[test]
    fn rechnet_abgebrochene_schritte_nach() {
        let root = tempfile::tempdir().unwrap();
        let bill = Bill::new(root.path().into(), PRICES.parse().unwrap());
        std::fs::write(chats(root.path()).join("a.jsonl"), answer("a", 1_500_000)).unwrap();
        let entry = |value: &str| format!("{{\"zeit\":1,\"eintrag\":{value}}}\n");
        let begun = entry(r#"{"stand_usd":1.0}"#);
        let paid = entry(r#"{"kosten_usd":0.5}"#);
        let unknown = entry(r#"{"kosten_usd":null}"#);

        assert_eq!(bill.unpaid("").unwrap(), None);
        assert_eq!(bill.unpaid(&format!("{begun}{paid}")).unwrap(), None);
        for open in [
            begun.clone(),
            format!("{begun}{unknown}"),
            format!("{paid}{begun}"),
        ] {
            let missing = bill.unpaid(&open).unwrap().unwrap();
            assert!((missing - 3.05).abs() < 1e-9, "{open}");
        }
    }

    #[test]
    fn ohne_mitschrift_sind_die_kosten_unbekannt() {
        let root = tempfile::tempdir().unwrap();
        let bill = Bill::new(root.path().into(), PRICES.parse().unwrap());
        let watch = bill.watch(4.0, Arc::new(AtomicBool::new(false)));
        assert!(watch.finish().is_err());
    }
}
