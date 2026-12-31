//! Ablage aller Wege in einer Datei im Datenordner der App, je Projektordner
//! ein Eintrag.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::model::Journey;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Der gespeicherte Stand ist nicht lesbar: {0}")]
    Format(String),
    #[error("Der Stand konnte nicht gespeichert werden: {0}")]
    Io(String),
    #[error("Für dieses Projekt läuft noch kein Weg.")]
    Missing,
}

pub struct JourneyStore {
    file: PathBuf,
}

type Entries = BTreeMap<String, Journey>;

fn key(project: &Path) -> String {
    project.to_string_lossy().into_owned()
}

impl JourneyStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn read(&self) -> Result<Entries, StoreError> {
        crate::damaged::read(&self.file).map_err(|e| StoreError::Io(e.to_string()))
    }

    fn change<T>(
        &self,
        work: impl FnOnce(&mut Entries) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        crate::storage::with_path_lock(&self.file, || {
            let mut entries = self.read()?;
            let out = work(&mut entries)?;
            let text = serde_json::to_string_pretty(&entries)
                .map_err(|e| StoreError::Format(e.to_string()))?;
            crate::storage::write_atomic(&self.file, text.as_bytes())
                .map_err(|e| StoreError::Io(e.to_string()))?;
            Ok(out)
        })
    }

    pub fn list(&self) -> Result<Vec<Journey>, StoreError> {
        Ok(self.read()?.into_values().collect())
    }

    pub fn get(&self, project: &Path) -> Result<Option<Journey>, StoreError> {
        Ok(self.read()?.remove(&key(project)))
    }

    pub fn put(&self, journey: &Journey) -> Result<(), StoreError> {
        self.change(|all| {
            all.insert(key(&journey.project), journey.clone());
            Ok(())
        })
    }

    /// Ändert einen ruhenden Weg.
    pub fn update<T>(
        &self,
        project: &Path,
        work: impl FnOnce(&mut Journey) -> T,
    ) -> Result<T, StoreError> {
        self.change(|all| {
            all.get_mut(&key(project))
                .map(work)
                .ok_or(StoreError::Missing)
        })
    }

    /// Speichert den Stand des laufenden Wegs und übernimmt dabei Wünsche, die
    /// inzwischen im Eingang liegen. So geht nichts verloren, obwohl Oberfläche
    /// und Weg gleichzeitig schreiben.
    pub fn sync(&self, journey: &mut Journey) -> Result<(), StoreError> {
        self.change(|all| {
            if let Some(stored) = all.get_mut(&key(&journey.project)) {
                journey.wishes.append(&mut stored.inbox);
                for alarm in stored.alarms.drain(..) {
                    journey.alarmed(&alarm.faults, true, alarm.at);
                }
                // Auch Vertretung, Arbeitszeiten, Sparen und Grenze ändert der Mensch,
                // während gebaut wird.
                journey.helper = stored.helper;
                journey.hours = stored.hours;
                journey.thrift = stored.thrift;
                journey.mends = stored.mends;
                journey.keep_marks(&stored.savepoints);
                if let (Some(own), Some(stored)) = (&mut journey.tally, &stored.tally) {
                    own.limit = stored.limit;
                    own.mixed |= stored.mixed;
                }
            }
            journey.inbox.clear();
            journey.alarms.clear();
            all.insert(key(&journey.project), journey.clone());
            Ok(())
        })
    }

    pub fn remove(&self, project: &Path) -> Result<(), StoreError> {
        self.change(|all| {
            all.remove(&key(project));
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::HarnessKind;
    use crate::journey::{NewJourney, Status};

    fn journey(path: &str) -> Journey {
        Journey::new(
            NewJourney {
                project: path.into(),
                name: "Rezepte".into(),
                idea: "Rezeptbuch".into(),
                harness: HarnessKind::Claude,
                language: "de".into(),
                trust: false,
                hooks: false,
                helper: None,
            },
            "main",
            5,
        )
    }

    #[test]
    fn wuensche_gehen_beim_gleichzeitigen_speichern_nicht_verloren() {
        let dir = tempfile::tempdir().unwrap();
        let store = JourneyStore::new(&dir.path().join("a/journeys.json"));
        assert!(store.get(Path::new("/p")).unwrap().is_none());
        let mut running = journey("/p");
        store.put(&running).unwrap();
        store
            .update(Path::new("/p"), |j| j.inbox.push("Suche".into()))
            .unwrap();
        running.status = Status::Idle;
        store.sync(&mut running).unwrap();
        assert_eq!(running.wishes, ["Suche"]);
        let stored = store.get(Path::new("/p")).unwrap().unwrap();
        assert_eq!(stored, running);
        assert!(stored.inbox.is_empty());
    }

    #[test]
    fn die_grenze_laesst_sich_waehrend_des_bauens_aendern() {
        let dir = tempfile::tempdir().unwrap();
        let store = JourneyStore::new(&dir.path().join("journeys.json"));
        let mut running = journey("/p");
        store.put(&running).unwrap();
        let limit = Some(crate::journey::Limit::Minutes(90));
        store
            .update(Path::new("/p"), |j| j.tally.as_mut().unwrap().limit = limit)
            .unwrap();
        running.tally.as_mut().unwrap().seconds = 7;
        store.sync(&mut running).unwrap();
        let stored = store.get(Path::new("/p")).unwrap().unwrap();
        let tally = stored.tally.unwrap();
        assert_eq!((tally.limit, tally.seconds), (limit, 7));
    }

    #[test]
    fn die_vertretung_laesst_sich_waehrend_des_bauens_aendern() {
        let dir = tempfile::tempdir().unwrap();
        let store = JourneyStore::new(&dir.path().join("journeys.json"));
        let mut running = journey("/p");
        store.put(&running).unwrap();
        let helper = Some(HarnessKind::Codex);
        store
            .update(Path::new("/p"), |j| j.helper = helper)
            .unwrap();
        store.sync(&mut running).unwrap();
        assert_eq!(running.helper, helper);
        assert_eq!(store.get(Path::new("/p")).unwrap(), Some(running));
    }

    #[test]
    fn gemerktes_ueberlebt_einen_bau_der_gerade_laeuft() {
        let dir = tempfile::tempdir().unwrap();
        let store = JourneyStore::new(&dir.path().join("journeys.json"));
        let mut running = journey("/p");
        for nr in 0..50 {
            running.savepoint(nr, &format!("c{nr}"), "Schritt");
        }
        store.put(&running).unwrap();
        store
            .update(Path::new("/p"), |j| {
                j.savepoints[49].starred = true;
                j.savepoints[10].name = Some("Sommerfest".into());
            })
            .unwrap();
        // Der laufende Weg weiß davon noch nichts und lässt den ältesten fallen.
        running.savepoint(60, "neu", "Schritt");
        assert!(running.savepoints.iter().all(|s| s.commit != "c0"));
        store.sync(&mut running).unwrap();
        let states = &running.savepoints;
        assert_eq!(states[0].commit, "neu");
        assert_eq!(states[11].shown(), "Sommerfest");
        let last = states.last().unwrap();
        assert_eq!((last.commit.as_str(), last.starred), ("c0", true));
        assert_eq!(store.get(Path::new("/p")).unwrap(), Some(running));
    }

    #[test]
    fn gemerktes_bleibt_eins_wenn_klickwege_dazukommen() {
        let dir = tempfile::tempdir().unwrap();
        let store = JourneyStore::new(&dir.path().join("journeys.json"));
        let mut running = journey("/p");
        running.savepoint(1, "vorher", "Schritt");
        store.put(&running).unwrap();
        store
            .update(Path::new("/p"), |j| {
                j.savepoints[0].starred = true;
                j.savepoints[0].name = Some("Sommerfest".into());
            })
            .unwrap();
        // Währenddessen hängt die Endkontrolle dem Stand einen Commit an.
        running.savepoints[0].moved("nachher".into());
        store.sync(&mut running).unwrap();
        store.sync(&mut running).unwrap();
        assert_eq!(running.savepoints.len(), 1);
        let state = &running.savepoints[0];
        assert_eq!((state.commit.as_str(), state.starred), ("nachher", true));
        assert_eq!(state.shown(), "Sommerfest");
        assert_eq!(state.earlier, ["vorher"]);
    }

    #[test]
    fn mehrere_projekte_und_entfernen() {
        let dir = tempfile::tempdir().unwrap();
        let store = JourneyStore::new(&dir.path().join("journeys.json"));
        store.put(&journey("/a")).unwrap();
        store.put(&journey("/b")).unwrap();
        assert_eq!(store.list().unwrap().len(), 2);
        store.remove(Path::new("/a")).unwrap();
        assert!(store.get(Path::new("/a")).unwrap().is_none());
        assert!(matches!(
            store.update(Path::new("/a"), |_| ()),
            Err(StoreError::Missing)
        ));
    }

    #[test]
    fn beschaedigte_datei_liegt_beiseite_bevor_neues_dazukommt() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("journeys.json");
        std::fs::write(&file, "{kaputt").unwrap();
        let store = JourneyStore::new(&file);
        store.put(&journey("/a")).unwrap();
        assert!(store.get(Path::new("/a")).unwrap().is_some());
        let kept = crate::damaged::list(&[dir.path().into()]);
        assert_eq!(std::fs::read_to_string(&kept[0].copy).unwrap(), "{kaputt");
    }
}
