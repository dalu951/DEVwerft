//! Über welche Adressen ein Handy im selben Netz diesen Rechner erreicht.

use std::net::Ipv4Addr;

use netdev::interface::types::InterfaceType;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Network {
    pub address: Ipv4Addr,
    /// Name, wie das Betriebssystem ihn zeigt.
    pub name: String,
}

/// Was über einen Anschluss bekannt ist.
struct Port {
    names: Vec<String>,
    addresses: Vec<Ipv4Addr>,
    tunnel: bool,
    wireless: bool,
    /// Darüber geht es ins Internet.
    main: bool,
}

/// Netze, die nur auf dem Rechner bestehen oder woanders hinführen.
const INNER: [&str; 17] = [
    "docker",
    "br-",
    "veth",
    "virbr",
    "vmnet",
    "vboxnet",
    "virtualbox",
    "vmware",
    "vethernet",
    "hyper-v",
    "wsl",
    "tailscale",
    "zerotier",
    "utun",
    "tun",
    "wg",
    "lxc",
];

/// Die eigenen Netze, das wahrscheinlichste zuerst.
pub fn networks() -> Vec<Network> {
    let main = netdev::get_default_interface().ok().map(|i| i.index);
    let ports = netdev::get_interfaces()
        .into_iter()
        .filter(|i| i.is_up() && !i.is_loopback())
        .map(|i| Port {
            tunnel: i.is_tun() || i.is_point_to_point(),
            wireless: i.if_type == InterfaceType::Wireless80211,
            main: main == Some(i.index),
            addresses: i.ipv4.iter().map(|net| net.addr()).collect(),
            names: [i.friendly_name, i.description, Some(i.name)]
                .into_iter()
                .flatten()
                .collect(),
        })
        .collect();
    rank(ports)
}

fn rank(ports: Vec<Port>) -> Vec<Network> {
    let mut found: Vec<Port> = ports
        .into_iter()
        .filter(|port| {
            let inner = port.names.iter().any(|name| {
                let name = name.to_lowercase();
                INNER.iter().any(|start| name.starts_with(start))
            });
            !port.tunnel && !inner
        })
        .collect();
    found.sort_by_key(|port| (!port.main, !port.wireless));
    found
        .into_iter()
        .flat_map(|port| {
            let name = port.names.first().cloned().unwrap_or_default();
            // Nur Adressen, die es im Internet nicht gibt.
            port.addresses
                .into_iter()
                .filter(Ipv4Addr::is_private)
                .map(move |address| Network {
                    address,
                    name: name.clone(),
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, address: [u8; 4]) -> Port {
        Port {
            names: vec![name.into()],
            addresses: vec![address.into()],
            tunnel: false,
            wireless: false,
            main: false,
        }
    }

    #[test]
    fn nur_eigene_netze_und_das_wahrscheinlichste_zuerst() {
        let found = rank(vec![
            port("docker0", [172, 17, 0, 1]),
            port("vEthernet (WSL)", [172, 20, 0, 1]),
            port("eth1", [203, 0, 113, 7]),
            port("eth2", [169, 254, 3, 4]),
            port("eth3", [10, 0, 0, 5]),
            Port {
                wireless: true,
                ..port("WLAN", [192, 168, 178, 20])
            },
            Port {
                main: true,
                tunnel: true,
                ..port("firma", [10, 8, 0, 2])
            },
            Port {
                main: true,
                ..port("Ethernet", [192, 168, 1, 5])
            },
        ]);
        let names: Vec<&str> = found.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Ethernet", "WLAN", "eth3"]);
        assert_eq!(found[0].address, Ipv4Addr::new(192, 168, 1, 5));
    }

    #[test]
    fn liest_die_anschluesse_dieses_rechners() {
        for network in networks() {
            assert!(network.address.is_private());
        }
    }
}
