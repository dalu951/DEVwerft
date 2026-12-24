//! Schreibt die Stückliste eines Ordners, für die Releases von DEVwerft selbst
//! (ADR-0092). Bricht ab, wenn etwas fehlt: Ein Release mit lückenhafter Liste
//! soll niemand übersehen. Bekannte Lücken nennt der Aufruf einzeln; sie stehen in
//! der Liste als nicht erfasst. Gibt es eine davon nicht mehr, bricht es ebenfalls ab.
//!
//! `cargo run -p devwerft-core --example stueckliste -- <ordner> <name> <version> <ziel> [bekannte Lücke …]`

use std::path::Path;
use std::process::ExitCode;

use devwerft_core::care::bill_of_materials;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, name, version, target, known @ ..] = args.as_slice() else {
        eprintln!("Aufruf: stueckliste <ordner> <name> <version> <ziel> [bekannte Lücke …]");
        return ExitCode::from(2);
    };
    let bom = bill_of_materials(Path::new(folder), name, version, chrono::Utc::now());
    if let Err(error) = std::fs::write(target, bom.text()) {
        eprintln!("{target}: {error}");
        return ExitCode::FAILURE;
    }
    println!("{} Pakete in {target}", bom.packages);
    for open in &bom.unchecked {
        eprintln!(
            "Nicht erfasst: {} ({:?}, {})",
            open.file, open.reason, open.count
        );
    }
    let surprise = bom.unchecked.iter().any(|open| !known.contains(&open.file));
    let gone: Vec<&String> = known
        .iter()
        .filter(|file| !bom.unchecked.iter().any(|open| open.file == **file))
        .collect();
    if !gone.is_empty() {
        eprintln!("Keine Lücke mehr, bitte aus dem Aufruf streichen: {gone:?}");
    }
    if bom.packages == 0 || surprise || !gone.is_empty() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
