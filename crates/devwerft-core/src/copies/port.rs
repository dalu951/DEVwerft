//! Jede Arbeitskopie bekommt eigene Ports, damit dieselbe Web-App mehrfach
//! gleichzeitig laufen kann.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// So viele aufeinanderfolgende Ports gehören zu einer Arbeitskopie, etwa für
/// Oberfläche, Schnittstelle und Datenbank.
pub const PORTS_EACH: u16 = 10;

/// Über den üblichen Ports von Entwicklungsservern und unter denen, die
/// Betriebssysteme von selbst vergeben.
const FIRST: u16 = 23_100;
const COPIES: u16 = 200;

/// Der erste Port eines Blocks, den keine andere Arbeitskopie und gerade auch
/// kein anderes Programm nutzt.
pub(super) fn pick(used: &BTreeSet<u16>) -> Option<u16> {
    (0..COPIES)
        .map(|n| FIRST + n * PORTS_EACH)
        .find(|port| !used.contains(port) && !is_used(*port))
}

/// Läuft auf einem Port dieses Blocks gerade etwas?
pub(super) fn is_used(first: u16) -> bool {
    !(first..first + PORTS_EACH).all(is_free)
}

fn is_free(port: u16) -> bool {
    let hosts: [IpAddr; 2] = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
    hosts.iter().all(|host| !probe::is_taken(*host, port))
}

/// Klopft an, statt den Port selbst zu öffnen. Unter macOS erbt ein Programm, das
/// die App im selben Moment startet, einen gerade geöffneten Port und hält ihn,
/// bis es endet. Die Suche hätte ihn dann für belegt gehalten.
#[cfg(unix)]
mod probe {
    use std::io::ErrorKind;
    use std::net::{IpAddr, SocketAddr, TcpStream};
    use std::time::Duration;

    /// Auf dem eigenen Rechner kommt die Antwort sofort. Schweigen heißt, dass
    /// dort ein überlastetes Programm sitzt.
    const PATIENCE: Duration = Duration::from_millis(300);

    pub(super) fn is_taken(host: IpAddr, port: u16) -> bool {
        match TcpStream::connect_timeout(&SocketAddr::new(host, port), PATIENCE) {
            Ok(_) => true,
            // Ohne IPv6 kommt ein anderer Fehler, belegt ist der Port auch dann nicht.
            Err(err) => err.kind() == ErrorKind::TimedOut,
        }
    }
}

/// Unter Windows dauert Anklopfen an einem freien Port rund zwei Sekunden. Dafür
/// erben gestartete Programme dort keine Ports, also öffnet die Suche ihn kurz.
#[cfg(windows)]
mod probe {
    use std::io::ErrorKind;
    use std::net::{IpAddr, TcpListener};
    use std::sync::{Mutex, PoisonError};

    /// Sonst hielte eine zweite Suche den geöffneten Port für belegt.
    static OPENING: Mutex<()> = Mutex::new(());

    pub(super) fn is_taken(host: IpAddr, port: u16) -> bool {
        let _opening = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
        TcpListener::bind((host, port)).is_err_and(|err| {
            matches!(
                err.kind(),
                ErrorKind::AddrInUse | ErrorKind::PermissionDenied
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn vergebene_und_belegte_ports_werden_uebersprungen() {
        let first = pick(&BTreeSet::new()).unwrap();
        let second = pick(&BTreeSet::from([first])).unwrap();
        assert!(second >= first + PORTS_EACH);
        // Auch ein belegter Port mitten im Block zählt.
        let _server = TcpListener::bind((Ipv4Addr::LOCALHOST, second + 3)).unwrap();
        assert_ne!(pick(&BTreeSet::from([first])), Some(second));
        let all = (0..COPIES).map(|n| FIRST + n * PORTS_EACH).collect();
        assert_eq!(pick(&all), None);
    }

    /// Läuft daneben eine zweite Suche oder startet gerade ein Programm, zählt
    /// das nicht als belegt.
    #[test]
    fn gleichzeitige_suchen_und_programmstarts_stoeren_nicht() {
        let program = std::env::current_exe().unwrap();
        // Weit weg vom anderen Test, der einen Port wirklich belegt.
        let used: BTreeSet<u16> = (0..100).map(|n| FIRST + n * PORTS_EACH).collect();
        let expected = pick(&used);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        let list = std::process::Command::new(&program)
                            .args(["--list", "copies::port"])
                            .output();
                        assert!(list.unwrap().status.success());
                    }
                });
            }
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        assert_eq!(pick(&used), expected);
                    }
                });
            }
        });
    }
}
