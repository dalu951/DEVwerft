//! Linux: Wer automatisch schlafen legt, ist je Oberfläche ein anderer. Gefragt
//! wird der erste, der läuft. Alle drei lösen die Sperre von selbst, sobald die
//! Verbindung der App endet.

use std::path::Path;
use std::time::Duration;

use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, Proxy};
use zbus::proxy::MethodFlags;
use zbus::zvariant::{DynamicType, OwnedFd};

const APP: &str = "DEVwerft";
const REASON: &str = "Agenten arbeiten";
/// Ein hängender Dienst darf die App nicht aufhalten.
const PATIENCE: Duration = Duration::from_secs(5);
/// Einschlafen verhindern, aber nicht den Bildschirmschoner (das wäre 8).
const SUSPEND: u32 = 4;

/// Ein Dienst der Oberfläche, der eine Nummer für die Sperre vergibt.
pub struct Service {
    name: &'static str,
    path: &'static str,
    release: &'static str,
}

/// GNOME, Cinnamon, MATE und verwandte.
const SESSION: Service = Service {
    name: "org.gnome.SessionManager",
    path: "/org/gnome/SessionManager",
    release: "Uninhibit",
};

/// KDE Plasma, Xfce, LXQt.
const POWER: Service = Service {
    name: "org.freedesktop.PowerManagement.Inhibit",
    path: "/org/freedesktop/PowerManagement/Inhibit",
    release: "UnInhibit",
};

pub enum Inhibitor {
    Desktop {
        bus: Connection,
        service: &'static Service,
        cookie: u32,
    },
    /// Gilt, solange die Datei offen ist.
    Login { _file: OwnedFd },
}

impl Drop for Inhibitor {
    fn drop(&mut self) {
        if let Self::Desktop {
            bus,
            service,
            cookie,
        } = self
        {
            // Misslingt das, endet die Sperre mit der Verbindung.
            let _ = proxy(bus, service)
                .and_then(|proxy| proxy.call::<_, _, ()>(service.release, &(*cookie,)));
        }
    }
}

fn proxy(bus: &Connection, service: &Service) -> zbus::Result<Proxy<'static>> {
    Proxy::new(bus, service.name, service.path, service.name)
}

fn ask(
    bus: &Connection,
    service: &'static Service,
    body: &(impl serde::Serialize + DynamicType),
) -> zbus::Result<Inhibitor> {
    // Nur wer schon läuft, legt den Rechner auch schlafen.
    let cookie: Option<u32> =
        proxy(bus, service)?.call_with_flags("Inhibit", MethodFlags::NoAutoStart.into(), body)?;
    Ok(Inhibitor::Desktop {
        bus: bus.clone(),
        service,
        cookie: cookie.ok_or(zbus::Error::InvalidReply)?,
    })
}

fn desktop(bus: &Connection) -> zbus::Result<Inhibitor> {
    ask(bus, &SESSION, &(APP, 0u32, REASON, SUSPEND)).or_else(|_| ask(bus, &POWER, &(APP, REASON)))
}

/// Ohne eine der Oberflächen legt höchstens systemd den Rechner schlafen. Unter
/// KDE kann damit auch der Bildschirm anbleiben, deshalb kommt es zuletzt.
fn login(bus: &Connection) -> zbus::Result<Inhibitor> {
    let name = "org.freedesktop.login1";
    let proxy = Proxy::new(
        bus,
        name,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )?;
    let file = proxy.call("Inhibit", &("idle", APP, REASON, "block"))?;
    Ok(Inhibitor::Login { _file: file })
}

pub fn lock() -> Result<Inhibitor, String> {
    let connect = |builder: zbus::Result<Builder<'_>>| builder?.method_timeout(PATIENCE).build();
    connect(Builder::session())
        .and_then(|bus| desktop(&bus))
        .or_else(|_| connect(Builder::system()).and_then(|bus| login(&bus)))
        .map_err(|err| err.to_string())
}

pub fn on_battery() -> bool {
    discharging(Path::new("/sys/class/power_supply"))
}

fn discharging(supplies: &Path) -> bool {
    let read = |dir: &Path, name: &str| {
        std::fs::read_to_string(dir.join(name))
            .map(|text| text.trim().to_string())
            .unwrap_or_default()
    };
    let mut battery = false;
    for entry in std::fs::read_dir(supplies).into_iter().flatten().flatten() {
        let dir = entry.path();
        // Maus und Kopfhörer melden hier auch ihren Akku.
        if read(&dir, "scope") == "Device" {
            continue;
        }
        if read(&dir, "type") == "Battery" {
            battery |= read(&dir, "status") == "Discharging";
        } else if read(&dir, "online") == "1" {
            return false;
        }
    }
    battery
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};

    use super::*;

    type Log = Arc<Mutex<Vec<String>>>;

    struct Gnome(Log);

    #[zbus::interface(name = "org.gnome.SessionManager")]
    impl Gnome {
        fn inhibit(&self, app: &str, _window: u32, reason: &str, flags: u32) -> u32 {
            let line = format!("gnome {app}, {reason}, {flags}");
            self.0.lock().unwrap().push(line);
            7
        }

        fn uninhibit(&self, cookie: u32) {
            self.0.lock().unwrap().push(format!("gnome frei {cookie}"));
        }
    }

    struct Kde(Log);

    #[zbus::interface(name = "org.freedesktop.PowerManagement.Inhibit")]
    impl Kde {
        fn inhibit(&self, app: &str, reason: &str) -> u32 {
            self.0.lock().unwrap().push(format!("kde {app}, {reason}"));
            9
        }

        #[zbus(name = "UnInhibit")]
        fn un_inhibit(&self, cookie: u32) {
            self.0.lock().unwrap().push(format!("kde frei {cookie}"));
        }
    }

    struct Logind(Log, Mutex<Option<UnixStream>>);

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl Logind {
        fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> OwnedFd {
            let line = format!("logind {what}, {who}, {why}, {mode}");
            self.0.lock().unwrap().push(line);
            let file = self.1.lock().unwrap().take().unwrap();
            std::os::fd::OwnedFd::from(file).into()
        }
    }

    /// Eine Verbindung ohne Bus: hier die App, dort die Dienste.
    fn pair(serve: impl FnOnce(Builder<'static>) -> Builder<'static>) -> (Connection, Connection) {
        let (here, there) = UnixStream::pair().unwrap();
        let services = serve(
            Builder::async_io_unix_stream(there)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p(),
        );
        let services = std::thread::spawn(move || services.build().unwrap());
        let app = Builder::async_io_unix_stream(here).p2p().build().unwrap();
        (app, services.join().unwrap())
    }

    #[test]
    fn gnome_haelt_wach_und_laesst_den_bildschirm_ausgehen() {
        let log = Log::default();
        let (gnome, kde) = (Gnome(log.clone()), Kde(log.clone()));
        let (app, _services) = pair(|b| {
            b.serve_at(SESSION.path, gnome)
                .unwrap()
                .serve_at(POWER.path, kde)
                .unwrap()
        });
        let lock = desktop(&app).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            ["gnome DEVwerft, Agenten arbeiten, 4"]
        );
        drop(lock);
        assert_eq!(log.lock().unwrap().last().unwrap(), "gnome frei 7");
    }

    #[test]
    fn ohne_gnome_hilft_die_energieverwaltung() {
        let log = Log::default();
        let kde = Kde(log.clone());
        let (app, _services) = pair(|b| b.serve_at(POWER.path, kde).unwrap());
        drop(desktop(&app).unwrap());
        assert_eq!(
            *log.lock().unwrap(),
            ["kde DEVwerft, Agenten arbeiten", "kde frei 9"]
        );
    }

    #[test]
    fn systemd_sperrt_solange_die_datei_offen_ist() {
        use std::io::Read;

        let log = Log::default();
        let (mut watched, given) = UnixStream::pair().unwrap();
        watched
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let logind = Logind(log.clone(), Mutex::new(Some(given)));
        let (app, _services) = pair(|b| b.serve_at("/org/freedesktop/login1", logind).unwrap());
        assert!(desktop(&app).is_err());
        let lock = login(&app).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            ["logind idle, DEVwerft, Agenten arbeiten, block"]
        );
        assert!(watched.read(&mut [0]).is_err(), "noch offen");
        drop(lock);
        watched
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        assert_eq!(watched.read(&mut [0]).unwrap(), 0, "geschlossen");
    }

    #[test]
    fn akku_zaehlt_nur_ohne_netzteil() {
        let dir = tempfile::tempdir().unwrap();
        let supply = |name: &str, values: &[(&str, &str)]| {
            let place = dir.path().join(name);
            std::fs::create_dir_all(&place).unwrap();
            for (file, value) in values {
                std::fs::write(place.join(file), format!("{value}\n")).unwrap();
            }
        };
        assert!(!discharging(&dir.path().join("fehlt")));
        supply(
            "maus",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ],
        );
        assert!(!discharging(dir.path()), "ein Akku in der Maus");
        supply("AC", &[("type", "Mains"), ("online", "0")]);
        supply("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
        assert!(discharging(dir.path()));
        supply("AC", &[("online", "1")]);
        assert!(!discharging(dir.path()));
        supply("AC", &[("online", "0")]);
        supply("BAT0", &[("status", "Full")]);
        assert!(!discharging(dir.path()));
    }
}
