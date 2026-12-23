//! Umstellungen der Datenbank zuerst an einer Kopie (ADR-0069). Erst wenn alle
//! Einträge sie überstehen, kommt die Änderung in das Produkt.

use std::collections::BTreeMap;
use std::path::Path;

use crate::care::DirRunner;
use crate::vault::{Copy, DATABASE, Vault, tables};

/// Führt die Umstellungen mit dem Code des Produkts selbst aus, ohne es zu
/// starten: Ein Start könnte mit den echten Einträgen schon etwas tun.
const SCRIPT: &str = r#"
import path from "node:path";
import { pathToFileURL } from "node:url";
const [data, migrations] = process.argv.slice(1);
const { openDatabase } = await import(pathToFileURL(path.resolve("server/db.js")).href);
if (typeof openDatabase === "function") openDatabase(data, path.resolve(migrations)).close();
else console.log("ohne openDatabase");
"#;
const MIGRATIONS: &str = "migrations";
const MAX_REASON: usize = 1500;

/// Bringt der Code in `root` Umstellungen mit, die die Kopie noch nicht kennt?
fn has_new(root: &Path, copy: &Copy) -> bool {
    let Some(done) = &copy.migrations else {
        return false;
    };
    std::fs::read_dir(root.join(MIGRATIONS))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .any(|name| name.ends_with(".sql") && !done.contains_key(&name))
}

/// Probiert neue Umstellungen an einer Kopie aus. Der Fehler sagt, woran es
/// liegt, und ist zugleich der Hinweis für den nächsten Anlauf des Agenten.
pub(super) fn rehearse(
    root: &Path,
    git_dir: &Path,
    vault: &Vault,
    copy: &Copy,
    runner: &impl DirRunner,
) -> Result<(), String> {
    if !has_new(root, copy) || !root.join("server/db.js").is_file() {
        return Ok(());
    }
    // Im Git-Ordner kann die Kopie nie in einen Commit geraten.
    let place = tempfile::Builder::new()
        .prefix("devwerft-probe-")
        .tempdir_in(git_dir)
        .map_err(|e| e.to_string())?;
    let data = place.path().join("data");
    vault.lay_out(&copy.id, &data).map_err(|e| e.to_string())?;
    let database = data.join(DATABASE);
    let before = tables(&database).unwrap_or_default();
    let out = runner
        .run_in(
            root,
            "node",
            &[
                "--disable-warning=ExperimentalWarning",
                "--input-type=module",
                "-e",
                SCRIPT,
                &data.to_string_lossy(),
                MIGRATIONS,
            ],
        )
        .map_err(|e| e.to_string())?;
    if !out.success {
        let reason: String = out.stderr.trim().chars().take(MAX_REASON).collect();
        return Err(format!(
            "Die neue Fassung der Datenbank passt nicht zu den vorhandenen Einträgen. Die \
             Umstellung brach an einer Kopie ab, an den echten Daten ist nichts geschehen.\n{reason}"
        ));
    }
    let after = tables(&database).ok_or("Nach der Umstellung war die Datenbank nicht lesbar.")?;
    let lost = lost(&before, &after);
    if lost.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Bei der Umstellung der Datenbank gingen Einträge verloren. Das zeigte die Probe an einer \
         Kopie, an den echten Daten ist nichts geschehen. Betroffen: {}. Die Umstellung muss \
         alle vorhandenen Einträge behalten.",
        lost.join(", ")
    ))
}

/// Tabellen, die Zeilen verloren haben. Eine verschwundene Tabelle ist in
/// Ordnung, wenn eine neue mindestens so viele Zeilen hat, etwa nach dem Umbenennen.
fn lost(before: &BTreeMap<String, u64>, after: &BTreeMap<String, u64>) -> Vec<String> {
    let mut fresh: Vec<u64> = after
        .iter()
        .filter(|(name, _)| !before.contains_key(*name))
        .map(|(_, count)| *count)
        .collect();
    fresh.sort_unstable();
    before
        .iter()
        .filter(|(name, count)| **count > 0 && !name.starts_with('_'))
        .filter_map(|(name, count)| match after.get(name) {
            Some(now) if now >= count => None,
            Some(now) => Some(format!("{name} ({count} vorher, {now} nachher)")),
            None => match fresh.iter().position(|n| n >= count) {
                Some(at) => {
                    fresh.remove(at);
                    None
                }
                None => Some(format!("{name} ({count} vorher, 0 nachher)")),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(list: &[(&str, u64)]) -> BTreeMap<String, u64> {
        list.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    }

    #[test]
    fn erkennt_verlorene_zeilen_und_umbenannte_tabellen() {
        let before = counts(&[
            ("entries", 3),
            ("leer", 0),
            ("users", 1),
            ("_migrations", 2),
        ]);
        let renamed = counts(&[("recipes", 3), ("users", 1), ("tags", 0)]);
        assert!(lost(&before, &renamed).is_empty());
        let fewer = counts(&[("entries", 1), ("users", 1)]);
        assert_eq!(lost(&before, &fewer), ["entries (3 vorher, 1 nachher)"]);
        let dropped = counts(&[("users", 1), ("tags", 0)]);
        assert_eq!(lost(&before, &dropped), ["entries (3 vorher, 0 nachher)"]);
    }
}
