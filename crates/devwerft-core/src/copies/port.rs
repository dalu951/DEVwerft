//! Jede Arbeitskopie bekommt eigene Ports, damit dieselbe Web-App mehrfach
//! gleichzeitig laufen kann.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener};
use std::sync::{Mutex, PoisonError};

/// So viele aufeinanderfolgende Ports gehören zu einer Arbeitskopie, etwa für
/// Oberfläche, Schnittstelle und Datenbank.
pub const PORTS_EACH: u16 = 10;

/// Über den üblichen Ports von Entwicklungsservern und unter denen, die
/// Betriebssysteme von selbst vergeben.
const FIRST: u16 = 23_100;
const COPIES: u16 = 200;

/// Immer nur eine Suche zugleich: `is_free` öffnet die Ports kurz selbst, eine
/// zweite Suche hielte sie sonst für belegt.
static SEARCH: Mutex<()> = Mutex::new(());

/// Der erste Port eines Blocks, den keine andere Arbeitskopie und gerade auch
/// kein anderes Programm nutzt.
pub(super) fn pick(used: &BTreeSet<u16>) -> Option<u16> {
    let _search = SEARCH.lock().unwrap_or_else(PoisonError::into_inner);
    (0..COPIES)
        .map(|n| FIRST + n * PORTS_EACH)
        .find(|port| !used.contains(port) && (*port..*port + PORTS_EACH).all(is_free))
}

fn is_free(port: u16) -> bool {
    let hosts: [IpAddr; 2] = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
    hosts
        .iter()
        .all(|host| match TcpListener::bind((*host, port)) {
            Ok(_) => true,
            // Ohne IPv6 lässt sich dort nichts öffnen, belegt ist der Port nicht.
            Err(err) => !matches!(
                err.kind(),
                ErrorKind::AddrInUse | ErrorKind::PermissionDenied
            ),
        })
}

#[cfg(test)]
mod tests {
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

    /// Jede Prüfung öffnet die Ports kurz selbst. Läuft daneben eine zweite,
    /// darf sie das nicht für ein fremdes Programm halten.
    #[test]
    fn gleichzeitige_suchen_stoeren_sich_nicht() {
        // Weit weg vom anderen Test, der einen Port wirklich belegt.
        let used: BTreeSet<u16> = (0..100).map(|n| FIRST + n * PORTS_EACH).collect();
        let expected = pick(&used);
        std::thread::scope(|scope| {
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
