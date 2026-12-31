//! Wann der Rechner wach bleibt (ADR-0116).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use devwerft_core::awake::{
    AwakeStore, Computer, Keeper, LINGER, Lock, Power, Settings, State, TICK,
};

#[derive(Default)]
struct Fake {
    held: AtomicUsize,
    taken: AtomicUsize,
    battery: AtomicBool,
    broken: AtomicBool,
}

struct Held(Arc<Fake>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.fetch_sub(1, Ordering::Relaxed);
    }
}

struct Desk(Arc<Fake>);

impl Power for Desk {
    fn lock(&mut self) -> Result<Lock, String> {
        if self.0.broken.load(Ordering::Relaxed) {
            return Err("kein Dienst".into());
        }
        self.0.held.fetch_add(1, Ordering::Relaxed);
        self.0.taken.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(Held(Arc::clone(&self.0))))
    }

    fn on_battery(&self) -> bool {
        self.0.battery.load(Ordering::Relaxed)
    }
}

fn desk() -> (Arc<Fake>, Keeper<Desk>, SystemTime) {
    let fake = Arc::new(Fake::default());
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    (Arc::clone(&fake), Keeper::new(Desk(fake)), start)
}

fn held(fake: &Fake) -> usize {
    fake.held.load(Ordering::Relaxed)
}

#[test]
fn wach_nur_solange_gearbeitet_wird() {
    let (fake, mut keeper, start) = desk();
    assert_eq!(keeper.settle(true, false, start), State::Idle);
    assert_eq!(keeper.next_look(&State::Idle, false), None);
    assert_eq!(held(&fake), 0);

    assert_eq!(keeper.settle(true, true, start), State::Awake);
    assert_eq!(keeper.next_look(&State::Awake, true), Some(TICK));
    assert_eq!(keeper.settle(true, true, start + TICK), State::Awake);
    assert_eq!((held(&fake), fake.taken.load(Ordering::Relaxed)), (1, 1));

    // Zwischen zwei Schritten bleibt die Sperre kurz bestehen.
    let over = start + TICK + Duration::from_secs(1);
    assert_eq!(keeper.settle(true, false, over), State::Awake);
    assert_eq!(keeper.next_look(&State::Awake, false), Some(LINGER));
    assert_eq!(keeper.settle(true, false, over + LINGER), State::Idle);
    assert_eq!(held(&fake), 0);
}

#[test]
fn ausgeschaltet_und_auf_akku_gilt_sofort() {
    let (fake, mut keeper, start) = desk();
    assert_eq!(keeper.settle(true, true, start), State::Awake);
    assert_eq!(keeper.settle(false, true, start), State::Off);
    assert_eq!(held(&fake), 0);

    assert_eq!(keeper.settle(true, true, start), State::Awake);
    fake.battery.store(true, Ordering::Relaxed);
    assert_eq!(keeper.settle(true, true, start), State::Battery);
    assert_eq!(held(&fake), 0);
    fake.battery.store(false, Ordering::Relaxed);
    assert_eq!(keeper.settle(true, true, start), State::Awake);
    assert_eq!(held(&fake), 1);
}

#[test]
fn nach_dem_schlaf_gilt_eine_neue_sperre() {
    let (fake, mut keeper, start) = desk();
    keeper.settle(true, true, start);
    let morning = start + Duration::from_secs(8 * 3600);
    assert_eq!(keeper.settle(true, true, morning), State::Awake);
    assert_eq!((held(&fake), fake.taken.load(Ordering::Relaxed)), (1, 2));
    // Eine zurückgestellte Uhr hält den Rechner nicht wach.
    assert_eq!(keeper.settle(true, false, start), State::Idle);
    assert_eq!(held(&fake), 0);
}

#[test]
fn ohne_sperre_steht_der_grund_da_und_es_geht_spaeter_weiter() {
    let (fake, mut keeper, start) = desk();
    fake.broken.store(true, Ordering::Relaxed);
    let failed = keeper.settle(true, true, start);
    assert_eq!(
        failed,
        State::Failed {
            reason: "kein Dienst".into()
        }
    );
    assert_eq!(keeper.next_look(&failed, true), Some(TICK));
    fake.broken.store(false, Ordering::Relaxed);
    assert_eq!(keeper.settle(true, true, start + TICK), State::Awake);
}

#[test]
fn ist_eingeschaltet_bis_der_mensch_es_aendert() {
    let dir = tempfile::tempdir().unwrap();
    let store = AwakeStore::new(dir.path().join("wachhalten.json"));
    assert!(store.load().enabled);
    store.save(Settings { enabled: false }).unwrap();
    assert!(!store.load().enabled);
}

/// Fragt das echte Betriebssystem. Unter Linux fehlt in der CI eine Oberfläche.
#[test]
#[cfg(any(windows, target_os = "macos"))]
fn das_betriebssystem_nimmt_die_sperre_an() {
    Computer.on_battery();
    let lock = Computer.lock().unwrap();
    #[cfg(windows)]
    let listed = || {
        // Nur für Administratoren, in der CI sind wir das.
        let out = devwerft_core::process::command("powercfg")
            .arg("/requests")
            .output()
            .unwrap();
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).contains("DEVwerft"))
    };
    #[cfg(windows)]
    assert_ne!(listed(), Some(false));
    drop(lock);
    #[cfg(windows)]
    assert_ne!(listed(), Some(true));
}

#[test]
#[cfg(target_os = "linux")]
fn ohne_dienste_kommt_ein_fehler_statt_eines_absturzes() {
    // Ob es klappt, hängt vom Rechner ab. Wichtig ist, dass die Antwort kommt.
    Computer.on_battery();
    let _ = Computer.lock();
}
