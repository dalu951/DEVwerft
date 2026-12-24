//! Der Filter: ein kleiner HTTP-Proxy im Prozess der App. Er sieht nur, wohin
//! verbunden werden soll; verschlüsselte Inhalte bleiben verschlüsselt. Er merkt
//! sich abgelehnte Ziele, damit der Mensch sie mit einem Klick erlauben kann.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(any(not(target_os = "linux"), test))]
use std::net::TcpListener;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;

use super::super::settings::SandboxStore;
use super::rules::Target;
use crate::harness::HarnessKind;

const CONNECT: Duration = Duration::from_secs(20);
/// So lange darf eine Anfrage brauchen, bis ihr Kopf da ist.
const HEAD: Duration = Duration::from_secs(30);
const MAX_HEAD: u64 = 64 * 1024;
/// Verbindungen eines Filters zugleich.
const MAX_OPEN: usize = 512;
const MAX_BLOCKED: usize = 20;

static BLOCKED: Mutex<BTreeMap<PathBuf, VecDeque<String>>> = Mutex::new(BTreeMap::new());

/// Zuletzt abgelehnte Ziele eines Projekts, das neueste zuerst.
pub(in crate::sandbox) fn blocked(project: &Path) -> Vec<String> {
    let blocked = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
    blocked
        .get(project)
        .map(|list| list.iter().cloned().collect())
        .unwrap_or_default()
}

fn note_blocked(project: &Path, target: String) {
    let mut blocked = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
    let list = blocked.entry(project.to_path_buf()).or_default();
    list.retain(|known| *known != target);
    list.push_front(target);
    list.truncate(MAX_BLOCKED);
}

/// Was ein Lauf erreichen darf. Fragt die Einstellungen bei jeder Verbindung,
/// damit eine neue Erlaubnis auch für laufende Agenten gilt.
pub(in crate::sandbox) struct Filter {
    pub store: SandboxStore,
    pub project: PathBuf,
    pub harness: Option<HarnessKind>,
    /// Adressen des gewählten Modells.
    pub endpoints: Vec<Target>,
}

impl Filter {
    fn allows(&self, host: &str, port: u16) -> bool {
        let rules = self.store.get(&self.project).net;
        // Schaltet der Mensch die Regeln ab, gilt das ab dem nächsten Start. Bis
        // dahin wäre ein Agent sonst ohne sein Modell.
        !rules.limited || rules.allows(self.harness, &self.endpoints, host, port)
    }
}

/// Was hinter einem Anschluss liegt.
#[derive(Clone)]
pub(in crate::sandbox) enum Way {
    Filter(Arc<Filter>),
    /// Ein Modell auf diesem Rechner, unverändert durchgereicht.
    #[cfg_attr(not(target_os = "linux"), expect(dead_code))]
    Direct(u16),
}

impl Way {
    /// Bedient eine Verbindung in einem eigenen Faden.
    pub fn take(&self, client: TcpStream, open: &Arc<AtomicUsize>) {
        if open.fetch_add(1, Ordering::Relaxed) >= MAX_OPEN {
            open.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        let (way, open) = (self.clone(), Arc::clone(open));
        std::thread::spawn(move || {
            // Ein Abbruch mitten in der Verbindung ist kein Fehler der App.
            let _ = match way {
                Way::Filter(filter) => filter.serve(client),
                Way::Direct(port) => {
                    TcpStream::connect(("127.0.0.1", port)).and_then(|server| join(client, server))
                }
            };
            open.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

impl Filter {
    /// Lauscht auf diesem Rechner, solange die App läuft. Für Systeme, deren
    /// Sperre Verbindungen im eigenen Rechner zulässt.
    #[cfg(not(target_os = "linux"))]
    pub fn listen(self) -> io::Result<u16> {
        listen(Arc::new(self))
    }

    /// Anschlüsse im eigenen Netz eines Laufs. Ein Modell auf diesem Rechner
    /// bleibt unter seiner gewohnten Adresse erreichbar.
    #[cfg(target_os = "linux")]
    pub fn ways(self) -> Vec<(u16, Way)> {
        let mut ways: Vec<(u16, Way)> = self
            .endpoints
            .iter()
            .filter(|target| target.is_loopback())
            .filter_map(|target| target.port())
            .filter(|port| *port != super::namespace::FILTER_PORT)
            .map(|port| (port, Way::Direct(port)))
            .collect();
        ways.sort_by_key(|(port, _)| *port);
        ways.dedup_by_key(|(port, _)| *port);
        ways.push((super::namespace::FILTER_PORT, Way::Filter(Arc::new(self))));
        ways
    }

    fn serve(&self, client: TcpStream) -> io::Result<()> {
        client.set_read_timeout(Some(HEAD))?;
        let mut reader = BufReader::new(client.try_clone()?.take(MAX_HEAD));
        let head = read_head(&mut reader)?;
        let Some(request) = Request::parse(&head) else {
            return refuse(&client, 400, "Diese Anfrage versteht der Filter nicht.");
        };
        if !self.allows(request.target.host(), request.port) {
            let mut shown = request.target.host().to_string();
            if !matches!(request.port, 80 | 443) {
                shown = format!("{shown}:{}", request.port);
            }
            let text = format!("DEVwerft: {shown} ist für dieses Projekt nicht erlaubt.");
            note_blocked(&self.project, shown);
            return refuse(&client, 403, &text);
        }
        let named = self
            .endpoints
            .iter()
            .any(|e| e.covers(request.target.host(), request.port));
        let (mut server, head) = match connect(&request, named) {
            Ok(connected) => connected,
            Err(err) => return refuse(&client, 502, &format!("Nicht erreichbar: {err}")),
        };
        client.set_read_timeout(None)?;
        if request.tunnel {
            (&client).write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        } else {
            server.write_all(&head)?;
        }
        // Was mit dem Kopf schon ankam.
        server.write_all(reader.buffer())?;
        join(client, server)
    }
}

#[cfg(any(not(target_os = "linux"), test))]
fn listen(filter: Arc<Filter>) -> io::Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let open = Arc::default();
    let way = Way::Filter(filter);
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            way.take(client, &open);
        }
    });
    Ok(port)
}

pub(in crate::sandbox) fn read_head(reader: &mut impl BufRead) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    loop {
        let before = head.len();
        reader.read_until(b'\n', &mut head)?;
        match &head[before..] {
            b"\r\n" | b"\n" => return Ok(head),
            line if line.ends_with(b"\n") => {}
            _ => return Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

fn refuse(mut client: &TcpStream, code: u16, text: &str) -> io::Result<()> {
    let reason = if code == 403 {
        "Forbidden"
    } else {
        "Bad Gateway"
    };
    write!(
        client,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )?;
    client.shutdown(Shutdown::Write)?;
    // Erst auflegen, wenn die Gegenseite fertig ist: Sonst verwirft Windows die
    // Antwort.
    client.set_read_timeout(Some(Duration::from_secs(1)))?;
    let _ = io::copy(&mut client.take(MAX_HEAD), &mut io::sink());
    Ok(())
}

struct Request {
    target: Target,
    port: u16,
    /// `CONNECT`: Danach fließen nur noch Bytes.
    tunnel: bool,
    method: String,
    path: String,
    version: String,
    /// Alles nach der ersten Zeile, ohne Angaben für Proxys.
    rest: Vec<u8>,
}

impl Request {
    fn parse(head: &[u8]) -> Option<Self> {
        let end = head.iter().position(|b| *b == b'\n')?;
        let line = std::str::from_utf8(&head[..end]).ok()?.trim_end();
        let mut words = line.split(' ');
        let (method, url, version) = (words.next()?, words.next()?, words.next()?);
        if words.next().is_some() || !version.starts_with("HTTP/1.") {
            return None;
        }
        let tunnel = method == "CONNECT";
        let (authority, path) = if tunnel {
            (url, "")
        } else {
            let rest = url.strip_prefix("http://")?;
            let at = rest.find(['/', '?']).unwrap_or(rest.len());
            rest.split_at(at)
        };
        // Ein Sternchen hat in einer Anfrage nichts zu suchen.
        let target = Target::of_authority(authority).filter(|t| !t.host().contains('*'))?;
        let port = target.port().unwrap_or(if tunnel { 443 } else { 80 });
        let slash = if path.starts_with('/') { "" } else { "/" };
        Some(Self {
            rest: cleaned(&head[end + 1..], authority),
            target,
            port,
            tunnel,
            method: method.to_string(),
            path: format!("{slash}{path}"),
            version: version.to_string(),
        })
    }

    /// Der Kopf mit `place` als Adresse, dahinter zusätzliche Zeilen.
    fn head(&self, place: &str, extra: &str) -> Vec<u8> {
        let mut head = format!("{} {place} {}\r\n{extra}", self.method, self.version);
        head.push_str("Connection: close\r\n");
        let mut head = head.into_bytes();
        head.extend(&self.rest);
        head
    }
}

/// Ohne Angaben, die nur für den Filter gelten. `Host` nennt danach sicher das
/// geprüfte Ziel: Bei großen Anbietern führte ein anderer Name auf demselben
/// Server zu einer fremden Seite.
fn cleaned(lines: &[u8], authority: &str) -> Vec<u8> {
    let mut out = format!("Host: {authority}\r\n").into_bytes();
    for line in lines.split_inclusive(|b| *b == b'\n') {
        // Eine eingerückte Zeile setzte die vorige fort, hier also `Host`.
        if line.starts_with(b" ") || line.starts_with(b"\t") {
            continue;
        }
        let name = line.split(|b| *b == b':').next().unwrap_or_default();
        let name = String::from_utf8_lossy(name).trim().to_ascii_lowercase();
        let ours = ["host", "connection", "keep-alive"].contains(&name.as_str());
        if !ours && !name.starts_with("proxy-") {
            out.extend(line);
        }
    }
    out
}

/// Verbindet mit dem Ziel, wenn nötig über den Proxy, den der Nutzer in seiner
/// Umgebung eingestellt hat. `named`: Der Nutzer hat genau diese Adresse als
/// Modell eingetragen, sie darf auch auf diesem Rechner liegen.
fn connect(request: &Request, named: bool) -> io::Result<(TcpStream, Vec<u8>)> {
    let host = request.target.host();
    if let Some(upstream) = upstream(request.tunnel, host, |n| std::env::var(n).ok()) {
        return upstream.connect(request);
    }
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for address in (host, request.port).to_socket_addrs()? {
        if !named && !request.target.is_loopback() && is_here(address.ip()) {
            last = io::Error::other("Der Name führt auf diesen Rechner.");
            continue;
        }
        match TcpStream::connect_timeout(&address, CONNECT) {
            Ok(server) => return Ok((server, request.head(&request.path, ""))),
            Err(err) => last = err,
        }
    }
    Err(last)
}

/// Dienste auf diesem Rechner und Verwaltungsadressen in der Cloud.
fn is_here(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_unspecified() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(|v4| is_here(v4.into()))
        }
    }
}

struct Upstream {
    address: String,
    auth: Option<String>,
}

fn upstream(tunnel: bool, host: &str, get: impl Fn(&str) -> Option<String>) -> Option<Upstream> {
    let any = |names: &[&str]| names.iter().find_map(|n| get(n).filter(|v| !v.is_empty()));
    let skip = any(&["NO_PROXY", "no_proxy"]).unwrap_or_default();
    let skipped = skip.split(',').map(str::trim).any(|entry| {
        let entry = entry.trim_start_matches("*.").trim_start_matches('.');
        entry == "*"
            || (!entry.is_empty()
                && (host == entry
                    || host
                        .strip_suffix(entry)
                        .is_some_and(|front| front.ends_with('.'))))
    });
    if skipped || crate::url::is_loopback_host(host) {
        return None;
    }
    let url = if tunnel {
        any(&["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"])
    } else {
        any(&["http_proxy", "HTTP_PROXY", "ALL_PROXY", "all_proxy"])
    }?;
    // Andere Arten von Proxys (SOCKS, TLS) versteht der Filter nicht.
    let rest = match url.split_once("://") {
        Some(("http", rest)) => rest,
        Some(_) => return None,
        None => &url,
    };
    let authority = rest.split('/').next()?;
    let (user, address) = match authority.rsplit_once('@') {
        Some((user, address)) => (Some(user), address),
        None => (None, authority),
    };
    Some(Upstream {
        address: if address.contains(':') {
            address.into()
        } else {
            format!("{address}:80")
        },
        auth: user.map(|user| {
            let plain = percent_decoded(user);
            base64::engine::general_purpose::STANDARD.encode(plain)
        }),
    })
}

/// `%40` in Namen und Kennwörtern steht für ein `@`.
fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    out
}

impl Upstream {
    fn connect(&self, request: &Request) -> io::Result<(TcpStream, Vec<u8>)> {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        let addresses: Vec<SocketAddr> = self.address.to_socket_addrs()?.collect();
        for address in addresses {
            match TcpStream::connect_timeout(&address, CONNECT) {
                Ok(server) => return self.ask(request, server),
                Err(err) => last = err,
            }
        }
        Err(last)
    }

    fn ask(&self, request: &Request, server: TcpStream) -> io::Result<(TcpStream, Vec<u8>)> {
        let auth = self
            .auth
            .as_ref()
            .map(|auth| format!("Proxy-Authorization: Basic {auth}\r\n"))
            .unwrap_or_default();
        if !request.tunnel {
            let url = format!("http://{}{}", request.target, request.path);
            return Ok((server, request.head(&url, &auth)));
        }
        let place = match request.target.port() {
            Some(_) => request.target.to_string(),
            None => format!("{}:{}", request.target, request.port),
        };
        write!(
            &server,
            "CONNECT {place} HTTP/1.1\r\nHost: {place}\r\n{auth}\r\n"
        )?;
        server.set_read_timeout(Some(CONNECT))?;
        // Byte für Byte: Was nach dem Kopf kommt, gehört schon dem Agenten.
        let mut answer = Vec::new();
        let mut byte = [0u8];
        while !answer.ends_with(b"\r\n\r\n") && (answer.len() as u64) < MAX_HEAD {
            (&server).read_exact(&mut byte)?;
            answer.push(byte[0]);
        }
        let text = String::from_utf8_lossy(&answer);
        let first = text.lines().next().unwrap_or_default();
        if first.split(' ').nth(1) != Some("200") {
            return Err(io::Error::other(format!("Dein Proxy antwortet: {first}")));
        }
        server.set_read_timeout(None)?;
        Ok((server, Vec::new()))
    }
}

/// Reicht in beide Richtungen durch, bis beide Seiten fertig sind.
fn join(client: TcpStream, server: TcpStream) -> io::Result<()> {
    let (mut from_client, mut to_server) = (client.try_clone()?, server.try_clone()?);
    let up = std::thread::spawn(move || {
        let _ = io::copy(&mut from_client, &mut to_server);
        let _ = to_server.shutdown(Shutdown::Write);
    });
    let (mut from_server, mut to_client) = (server, client);
    let done = io::copy(&mut from_server, &mut to_client);
    let _ = to_client.shutdown(Shutdown::Write);
    if done.is_err() {
        let _ = from_server.shutdown(Shutdown::Both);
    }
    let _ = up.join();
    done.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{NetRules, ProjectSandbox};

    struct World {
        dir: tempfile::TempDir,
        project: PathBuf,
        port: u16,
        filter: u16,
    }

    impl World {
        /// Ein Server auf diesem Rechner, der als Modell eingetragen ist.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let project = dunce::canonicalize(dir.path()).unwrap();
            let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = server.local_addr().unwrap().port();
            std::thread::spawn(move || {
                for client in server.incoming().flatten() {
                    let mut reader = BufReader::new(client.try_clone().unwrap());
                    let head = read_head(&mut reader).unwrap_or_default();
                    let text = String::from_utf8_lossy(&head).into_owned();
                    let length = text
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: ")?.parse().ok())
                        .unwrap_or(0);
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let answer = text + &String::from_utf8_lossy(&body);
                    let _ = write!(&client, "HTTP/1.1 200 OK\r\n\r\n{answer}");
                }
            });
            let world = Self {
                port,
                filter: 0,
                project,
                dir,
            };
            world.allow(true, &[]);
            let filter = Filter {
                store: world.store(),
                project: world.project.clone(),
                harness: Some(HarnessKind::Claude),
                endpoints: vec![Target::of_authority(&format!("127.0.0.1:{port}")).unwrap()],
            };
            Self {
                filter: listen(Arc::new(filter)).unwrap(),
                ..world
            }
        }

        fn store(&self) -> SandboxStore {
            SandboxStore::new(self.dir.path().join("sandbox.json"), "/niemand")
        }

        fn allow(&self, limited: bool, hosts: &[&str]) {
            let settings = ProjectSandbox {
                net: NetRules {
                    limited,
                    hosts: hosts.iter().map(|h| h.to_string()).collect(),
                },
                ..Default::default()
            };
            self.store().save(&self.project, &settings).unwrap();
        }

        fn ask(&self, text: &str) -> String {
            let mut stream = TcpStream::connect(("127.0.0.1", self.filter)).unwrap();
            stream.write_all(text.as_bytes()).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(20)))
                .unwrap();
            let mut out = Vec::new();
            let _ = stream.read_to_end(&mut out);
            String::from_utf8_lossy(&out).into_owned()
        }
    }

    #[test]
    fn laesst_erlaubtes_durch_und_merkt_sich_den_rest() {
        let world = World::new();
        let port = world.port;
        let out = world.ask(&format!(
            "POST http://127.0.0.1:{port}/a?b HTTP/1.1\r\n fremd.example\r\nHost: fremd.example\r\n\
             Proxy-Authorization: x\r\nContent-Length: 5\r\n\r\nhallo"
        ));
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(
            out.contains("POST /a?b HTTP/1.1") && out.ends_with("hallo"),
            "{out}"
        );
        assert!(out.contains(&format!("Host: 127.0.0.1:{port}")), "{out}");
        assert!(!out.contains("fremd") && !out.contains("Proxy-"), "{out}");

        let out = world.ask(&format!(
            "CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\nGET /tief HTTP/1.1\r\n\r\n"
        ));
        assert!(out.starts_with("HTTP/1.1 200 Connection"), "{out}");
        assert!(out.contains("GET /tief"), "{out}");

        for text in [
            "CONNECT boese.example:443 HTTP/1.1\r\n\r\n",
            "GET http://boese.example/x HTTP/1.1\r\n\r\n",
            "CONNECT boese.example:22 HTTP/1.1\r\n\r\n",
            "CONNECT 127.0.0.1:1 HTTP/1.1\r\n\r\n",
        ] {
            let out = world.ask(text);
            assert!(out.starts_with("HTTP/1.1 403"), "{text}: {out}");
            assert!(out.contains("nicht erlaubt"), "{out}");
        }
        assert_eq!(
            blocked(&world.project),
            ["127.0.0.1:1", "boese.example:22", "boese.example"]
        );
        for bad in [
            "GET / HTTP/1.1\r\n\r\n",
            "Unsinn\r\n\r\n",
            "CONNECT *.example.com HTTP/1.1\r\n\r\n",
        ] {
            assert!(world.ask(bad).starts_with("HTTP/1.1 400"), "{bad}");
        }
    }

    #[test]
    fn neue_erlaubnis_gilt_sofort_aber_nicht_fuer_dienste_auf_diesem_rechner() {
        let world = World::new();
        let ask = || {
            let port = world.port;
            world.ask(&format!("GET http://localhost.:{port}/ HTTP/1.1\r\n\r\n"))
        };
        assert!(ask().starts_with("HTTP/1.1 403"));
        world.allow(true, &[&format!("localhost:{}", world.port)]);
        assert!(ask().starts_with("HTTP/1.1 200"));
        for ip in [
            "127.0.0.1",
            "169.254.169.254",
            "::1",
            "::ffff:127.0.0.1",
            "0.0.0.0",
        ] {
            assert!(is_here(ip.parse().unwrap()), "{ip}");
        }
        assert!(!is_here("192.168.1.20".parse().unwrap()));
    }

    #[test]
    fn nimmt_den_proxy_des_nutzers() {
        let env = |name: &str| match name {
            "HTTPS_PROXY" => Some("http://ich:ge%40heim@proxy.firma:3128/".to_string()),
            "NO_PROXY" => Some("intern.firma, .lokal".to_string()),
            _ => None,
        };
        let found = upstream(true, "example.com", env).unwrap();
        assert_eq!(found.address, "proxy.firma:3128");
        // „ich:ge@heim“
        assert_eq!(found.auth.as_deref(), Some("aWNoOmdlQGhlaW0="));
        assert!(upstream(false, "example.com", env).is_none());
        for direct in ["intern.firma", "x.intern.firma", "a.lokal", "127.0.0.1"] {
            assert!(upstream(true, direct, env).is_none(), "{direct}");
        }
        let socks = |_: &str| Some("socks5://x:1".to_string());
        assert!(upstream(true, "socks5", socks).is_none());
    }

    #[test]
    fn geht_ueber_einen_weiteren_proxy() {
        let world = World::new();
        // Der erste Filter dient als Proxy des Nutzers.
        let upstream = Upstream {
            address: format!("127.0.0.1:{}", world.filter),
            auth: None,
        };
        for (text, tunnel) in [
            ("CONNECT 127.0.0.1:{} HTTP/1.1", true),
            ("GET http://127.0.0.1:{}/x HTTP/1.1", false),
        ] {
            let head = format!("{}\r\n\r\n", text.replace("{}", &world.port.to_string()));
            let request = Request::parse(head.as_bytes()).unwrap();
            let (mut server, own) = upstream.connect(&request).unwrap();
            server.write_all(&own).unwrap();
            if tunnel {
                server.write_all(b"GET /x HTTP/1.1\r\n\r\n").unwrap();
            }
            let mut out = String::new();
            let _ = server.read_to_string(&mut out);
            assert!(out.contains("GET /x HTTP/1.1"), "{out}");
        }
        let request = Request::parse(b"CONNECT nein.example:443 HTTP/1.1\r\n\r\n").unwrap();
        let err = upstream.connect(&request).unwrap_err();
        assert!(err.to_string().contains("403"), "{err}");
    }
}
