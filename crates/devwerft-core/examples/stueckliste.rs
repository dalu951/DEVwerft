//! Schreibt die Stückliste eines Ordners, für die Releases von DEVwerft selbst
//! (ADR-0092). Bricht ab, wenn etwas fehlt: Ein Release mit lückenhafter Liste
//! soll niemand übersehen.
//!
//! `cargo run -p devwerft-core --example stueckliste -- <ordner> <name> <version> <ziel>`

use std::path::Path;
use std::process::ExitCode;

use devwerft_core::care::bill_of_materials;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, name, version, target] = args.as_slice() else {
        eprintln!("Aufruf: stueckliste <ordner> <name> <version> <ziel>");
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
    if bom.packages == 0 || !bom.unchecked.is_empty() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
