//! Die Beispielideen der Oberfläche passen zu den Bausteinen (ADR-0135).

use std::fs;
use std::path::Path;

use devwerft_core::journey::Storage;
use devwerft_core::project::{Block, add_block};
use serde::Deserialize;
use tempfile::TempDir;

#[derive(Deserialize)]
struct Example {
    id: String,
    storage: Storage,
    needs: Vec<Need>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Need {
    /// Einträge anlegen, ändern und finden.
    List,
    Tick,
    /// Andere einladen und Einträge mit ihnen teilen.
    Share,
    /// Einträge, die sonst niemand sieht, obwohl mehrere Konten haben.
    Private,
}

impl Need {
    /// Wo der Baustein das mitbringt: Datei und eine Stelle darin.
    fn evidence(self, block: Block) -> &'static [(&'static str, &'static str)] {
        match (self, block) {
            (Self::List, Block::Data) => &[("migrations/0001_entries.sql", "CREATE TABLE entries")],
            (Self::List, Block::Login) => {
                &[("migrations/0003_entries.sql", "CREATE TABLE entries")]
            }
            (Self::Tick, Block::Data) => &[("migrations/0001_entries.sql", "done INTEGER")],
            (Self::Tick, Block::Login) => &[("migrations/0003_entries.sql", "done INTEGER")],
            (Self::Share, _) => &[
                ("migrations/0002_groups.sql", "CREATE TABLE invitations"),
                ("migrations/0003_entries.sql", "group_id TEXT NOT NULL"),
            ],
            (Self::Private, _) => &[("migrations/0002_groups.sql", "personal INTEGER NOT NULL")],
        }
    }
}

#[test]
fn jede_beispielidee_passt_zu_ihrem_baustein() {
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/lib/exampleIdeas.json");
    let examples: Vec<Example> = serde_json::from_str(&fs::read_to_string(list).unwrap()).unwrap();
    assert_eq!(examples.len(), 12);
    for Example { id, storage, needs } in examples {
        let block = storage
            .block()
            .unwrap_or_else(|| panic!("{id} hat keinen Baustein"));
        let dir = TempDir::new().unwrap();
        assert!(add_block(dir.path(), &id, block).unwrap());
        assert_eq!(Block::of(dir.path()), Some(block), "{id}");
        assert!(!needs.is_empty(), "{id}");
        for (file, text) in needs.iter().flat_map(|n| n.evidence(block)) {
            let found = fs::read_to_string(dir.path().join(file)).unwrap_or_default();
            assert!(found.contains(text), "{id}: {file} ohne „{text}“");
        }
    }
}
