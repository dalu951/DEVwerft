//! Zugangsschlüssel eines Produkts (ADR-0129): eintragen, aufbewahren und nur
//! dem laufenden Produkt geben.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use devwerft_core::forge::{ForgeError, SecretStore};
use devwerft_core::journey::{Cost, KEYS_FILE, KeyError, KeyStore, Keys};
use tempfile::TempDir;

const VALUE: &str = "sk-geheim-12345";

#[derive(Default)]
struct Chain {
    held: RefCell<BTreeMap<String, String>>,
    locked: Cell<bool>,
    asked: Cell<usize>,
}

impl Chain {
    fn open(&self) -> Result<(), ForgeError> {
        self.asked.set(self.asked.get() + 1);
        if self.locked.get() {
            Err(ForgeError::Keychain("gesperrt".into()))
        } else {
            Ok(())
        }
    }
}

impl SecretStore for Chain {
    fn get(&self, key: &str) -> Result<Option<String>, ForgeError> {
        self.open()?;
        Ok(self.held.borrow().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), ForgeError> {
        self.open()?;
        self.held.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), ForgeError> {
        self.open()?;
        self.held.borrow_mut().remove(key);
        Ok(())
    }
}

fn declare(project: &Path, keys: &str) {
    let file = project.join(KEYS_FILE);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, format!(r#"{{"keys":[{keys}]}}"#)).unwrap();
}

const MAPS: &str = r#"{"name":"MAPS_API_KEY","service":"Karten\u0007 AG","purpose":"Zeigt  die Karte",
  "url":"https://karten.example/keys","steps":"Konto anlegen","cost":"limited","price":"1000 frei"}"#;
const WEATHER: &str = r#"{"name":"WETTER_TOKEN","service":"Wetter","purpose":"Vorhersage","url":"http://wetter.example"}"#;

struct Place {
    dir: TempDir,
    chain: Chain,
}

impl Place {
    fn new() -> Self {
        let place = Self {
            dir: TempDir::new().unwrap(),
            chain: Chain::default(),
        };
        fs::create_dir(place.project()).unwrap();
        declare(&place.project(), &format!("{MAPS},{WEATHER}"));
        place
    }
    fn project(&self) -> std::path::PathBuf {
        self.dir.path().join("produkt")
    }
    fn index(&self) -> std::path::PathBuf {
        self.dir.path().join("produktschluessel.json")
    }
    fn store(&self) -> KeyStore<'_, Chain> {
        KeyStore::new(&self.index(), &self.chain)
    }
}

#[test]
fn die_karte_erfaehrt_alles_ausser_dem_wert() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    let keys = store.list(&project);
    assert_eq!(keys[0].service, "Karten AG");
    assert_eq!(keys[0].purpose, "Zeigt die Karte");
    assert_eq!(keys[0].host.as_deref(), Some("karten.example"));
    assert_eq!((keys[0].cost, keys[1].cost), (Cost::Limited, Cost::Unknown));
    assert_eq!(keys[1].url, None, "nur verschlüsselte Seiten");
    assert!(keys.iter().all(|k| k.open()));

    store
        .put(&project, "MAPS_API_KEY", &format!(" {VALUE}\n"))
        .unwrap();
    let keys = store.list(&project);
    assert!(keys[0].set && !keys[0].open() && keys[1].open());
    let shown = serde_json::to_string(&keys).unwrap();
    let listed = fs::read_to_string(place.index()).unwrap();
    assert!(!shown.contains(VALUE) && !listed.contains(VALUE));
    assert_eq!(
        store.env(&project).unwrap(),
        [("MAPS_API_KEY".to_string(), VALUE.to_string())]
    );
    // Eine Arbeitskopie ist ein anderer Ordner und bekommt nichts.
    let copy = place.dir.path().join("kopie");
    fs::create_dir(&copy).unwrap();
    declare(&copy, MAPS);
    assert_eq!(store.env(&copy).unwrap(), []);
}

#[test]
fn ansehen_fragt_den_schluesselbund_nicht() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    store.put(&project, "MAPS_API_KEY", VALUE).unwrap();
    place.chain.asked.set(0);
    store.list(&project);
    store.postpone(&project).unwrap();
    assert_eq!(place.chain.asked.get(), 0);
    place.chain.locked.set(true);
    assert!(store.env(&project).is_err());
    assert!(store.put(&project, "WETTER_TOKEN", VALUE).is_err());
    assert!(
        !store.list(&project)[1].set,
        "nicht abgelegt, nicht vermerkt"
    );
}

#[test]
fn nimmt_nur_brauchbare_werte_fuer_genannte_schluessel() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    for bad in ["", "  ", "zwei worte", "a\nb", &"x".repeat(1201)] {
        let refused = store.put(&project, "MAPS_API_KEY", bad);
        assert!(matches!(refused, Err(KeyError::Value)), "{bad:?}");
    }
    let refused = store.put(&project, "NODE_OPTIONS", VALUE);
    assert!(matches!(refused, Err(KeyError::Unknown)));
    assert!(place.chain.held.borrow().is_empty());
}

#[test]
fn aufschieben_entfernen_und_aufraeumen() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    store.put(&project, "MAPS_API_KEY", VALUE).unwrap();
    store.postpone(&project).unwrap();
    let keys = store.list(&project);
    assert!(keys[0].set && !keys[0].later && keys[1].later);
    store.put(&project, "WETTER_TOKEN", "wetter-9876").unwrap();
    store.forget(&project, "WETTER_TOKEN").unwrap();
    assert!(!store.list(&project)[1].open(), "hält die Pflege nicht an");

    // Nennt das Produkt ihn nicht mehr, bekommt es ihn nicht. Verraten darf er
    // trotzdem nicht werden, und am Ende verschwindet er.
    declare(&project, WEATHER);
    assert_eq!(store.env(&project).unwrap(), []);
    assert!(matches!(
        store.refuse(&project, &format!("Nimm {VALUE} dafür")),
        Err(KeyError::Told)
    ));
    assert!(store.refuse(&project, "Nimm den Schlüssel").is_ok());
    store.forget_all(&project).unwrap();
    assert!(place.chain.held.borrow().is_empty());
    assert_eq!(fs::read_to_string(place.index()).unwrap(), "{}");
}

#[test]
fn findet_verratene_schluessel_in_dateien() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    fs::write(project.join("a.js"), format!("const k = '{VALUE}'")).unwrap();
    fs::write(project.join("b.js"), "process.env.MAPS_API_KEY").unwrap();
    let files = ["a.js", "b.js", "fehlt.js"].map(String::from);
    assert_eq!(store.told_in(&project, &files).unwrap(), [""; 0]);
    store.put(&project, "MAPS_API_KEY", VALUE).unwrap();
    assert_eq!(store.told_in(&project, &files).unwrap(), ["a.js"]);
}

#[test]
fn eine_reine_seite_verraet_den_schluessel() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    assert!(!store.list(&project)[0].exposed, "noch keine Seite");
    fs::write(project.join("index.html"), "<h1>Karte</h1>").unwrap();
    assert!(store.list(&project)[0].exposed);
    // Ein kleiner eigener Server behält ihn für sich.
    let start = r#"{"scripts":{"start":"node serve.mjs"}}"#;
    fs::write(project.join("package.json"), start).unwrap();
    fs::write(project.join("serve.mjs"), "process.env.MAPS_API_KEY").unwrap();
    let keys = store.list(&project);
    assert!(!keys[0].exposed && keys[1].exposed);
}

#[test]
fn unbrauchbare_listen_zeigen_nichts() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    let many: Vec<String> = (0..13)
        .map(|n| MAPS.replace("MAPS_API", &format!("M{n}")))
        .collect();
    for bad in [
        "{",
        r#"{"name":"PATH","service":"a","purpose":"b"}"#,
        r#"{"name":"A_KEY","service":"","purpose":"b"}"#,
        &format!("{MAPS},{MAPS}"),
        &many.join(","),
    ] {
        declare(&project, bad);
        assert_eq!(store.list(&project), [], "{bad}");
    }
}

/// Sonst bekäme ihn auch die Vorschau und verschickte echte E-Mails (ADR-0140).
#[test]
fn der_zugang_zum_postfach_gehoert_nicht_in_die_liste() {
    let place = Place::new();
    let (project, store) = (place.project(), place.store());
    let mail = r#"{"name":"SMTP_PASSWORD","service":"Postfach","purpose":"Erinnerungen"}"#;
    declare(&project, mail);
    assert_eq!(store.list(&project), []);
    let refused = store.put(&project, "SMTP_PASSWORD", VALUE);
    assert!(matches!(refused, Err(KeyError::Unknown)), "{refused:?}");
    assert_eq!(store.env(&project).unwrap(), []);
}
