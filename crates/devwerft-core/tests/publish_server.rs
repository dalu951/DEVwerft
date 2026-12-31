//! Der eigene Server (ADR-0163) gegen einen nachgestellten SSH-Server im selben
//! Prozess: was wann mit welchen Rechten geschickt wird und was die Antworten
//! bedeuten. Den Ablauf auf einem echten Linux prüft `publish_server_docker`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use devwerft_core::care::SystemDirRunner;
use devwerft_core::project::{Block, add_block};
use devwerft_core::publish::{
    Before, Host, Publication, PublishError, Server, ServerTarget, Site, Step, Target, check,
    connect_server, greet, guard_off, guard_read, guard_set, guard_test_mail, invite, prepare,
    set_up,
};
use devwerft_core::uptime::{EventKind, GuardOrder, MailTest};
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId};

const PASSWORD: &str = "nur-zum-testen";
const READY: &str =
    "system=Debian 13\nfamily=debian\ndocker=ready\nport80=\nport443=\nspace=9000\n";

/// Wie der Server antwortet. `None` reißt die Verbindung ab.
type Answer = Option<(u32, String)>;

#[derive(Default)]
struct State {
    /// „root“, „free“, „password“ oder „none“.
    rights: &'static str,
    /// Antworten der Reihe nach je Befehl des Skripts, sonst klappt alles.
    answers: HashMap<&'static str, Vec<Answer>>,
    logins: Vec<String>,
    /// Name, Angaben und Eingabe jedes Aufrufs.
    calls: Vec<(String, Vec<String>, Vec<u8>)>,
    commands: Vec<String>,
}

#[derive(Clone, Default)]
struct Machine(Arc<Mutex<State>>);

struct Client {
    state: Arc<Mutex<State>>,
    running: HashMap<ChannelId, (String, Vec<u8>)>,
}

impl russh::server::Server for Machine {
    type Handler = Client;
    fn new_client(&mut self, _: Option<SocketAddr>) -> Client {
        Client {
            state: Arc::clone(&self.0),
            running: HashMap::new(),
        }
    }
}

impl State {
    fn reply(&mut self, command: &str, input: &[u8]) -> Answer {
        self.commands.push(command.to_string());
        if command.starts_with("id -u") {
            return Some(match self.rights {
                "root" => (0, "0\n".into()),
                "free" => (0, "1000\nfree\n".into()),
                "expired" => (1, "WARNING: Your password has expired.\n".into()),
                _ => (1, "1000\n".into()),
            });
        }
        let input = match self.rights {
            "password" => {
                assert!(command.starts_with("sudo -k -S -p '' "));
                let line = format!("{PASSWORD}\n");
                input.strip_prefix(line.as_bytes()).expect("Passwort fehlt")
            }
            "free" => {
                assert!(command.starts_with("sudo -n "));
                input
            }
            "none" => return Some((1, String::new())),
            _ => input,
        };
        if command.ends_with(" true") {
            return Some((0, String::new()));
        }
        let (_, words) = command.rsplit_once(" devwerft ").unwrap();
        let mut words = words.split(' ').map(|w| w.trim_matches('\'').to_string());
        let name = words.next().unwrap();
        self.calls
            .push((name.clone(), words.collect(), input.to_vec()));
        let planned = self.answers.get_mut(name.as_str());
        match planned.filter(|all| !all.is_empty()) {
            Some(all) => all.remove(0),
            None if name == "inspect" => Some((0, READY.into())),
            None => Some((0, String::new())),
        }
    }
}

impl russh::server::Handler for Client {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.state.lock().unwrap().logins.push(user.to_string());
        Ok(if password == PASSWORD {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let command = String::from_utf8(command.to_vec()).unwrap();
        self.running.insert(id, (command, Vec::new()));
        session.channel_success(id)
    }

    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some((_, input)) = self.running.get_mut(&id) {
            input.extend_from_slice(data);
        }
        Ok(())
    }

    async fn channel_eof(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Some((command, input)) = self.running.remove(&id) else {
            return Ok(());
        };
        let answer = self.state.lock().unwrap().reply(&command, &input);
        let Some((code, text)) = answer else {
            return Err(russh::Error::Disconnect);
        };
        session.data(id, text.into_bytes())?;
        session.exit_status_request(id, code)?;
        session.eof(id)?;
        session.close(id)
    }
}

impl Machine {
    fn start(rights: &'static str) -> (Self, ServerTarget) {
        let machine = Self::default();
        machine.0.lock().unwrap().rights = rights;
        let (tell, port) = channel();
        let mut server = machine.clone();
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let mut config = russh::server::Config::default();
                    config.auth_rejection_time = std::time::Duration::ZERO;
                    config
                        .keys
                        .push(PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap());
                    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    tell.send(socket.local_addr().unwrap().port()).unwrap();
                    server
                        .run_on_socket(Arc::new(config), &socket)
                        .await
                        .unwrap();
                });
        });
        let port = port.recv().unwrap();
        let target = ServerTarget {
            host: "127.0.0.1".into(),
            port,
            user: "betreiber".into(),
            url: "localhost".into(),
            fingerprint: greet("127.0.0.1", port).unwrap(),
            place: String::new(),
        };
        (machine, target)
    }

    fn plan(&self, name: &'static str, answers: Vec<Answer>) {
        self.0.lock().unwrap().answers.insert(name, answers);
    }

    /// Die Namen der Aufrufe seit dem letzten Mal.
    fn calls(&self) -> Vec<String> {
        let calls = std::mem::take(&mut self.0.lock().unwrap().calls);
        calls.into_iter().map(|c| c.0).collect()
    }
}

fn failed(code: u32) -> Vec<Answer> {
    vec![Some((code, "Grund".into()))]
}

fn product(root: &Path) -> Site {
    let git = |args: &[&str]| {
        let done = Command::new("git").current_dir(root).args(args).status();
        assert!(done.unwrap().success());
    };
    git(&["init", "-q"]);
    add_block(root, "Notizen", Block::Login).unwrap();
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-qm",
        "x",
    ]);
    prepare(root, "HEAD", &SystemDirRunner).unwrap().unwrap()
}

#[test]
fn das_passwort_geht_nur_an_den_bestaetigten_server() {
    let (machine, target) = Machine::start("root");
    assert!(target.fingerprint.starts_with("SHA256:"));
    assert!(machine.0.lock().unwrap().logins.is_empty());

    let stranger = ServerTarget {
        fingerprint: "SHA256:anders".into(),
        ..target.clone()
    };
    let refused = connect_server(stranger, PASSWORD, None);
    assert!(matches!(refused, Err(PublishError::HostKey)));
    assert!(machine.0.lock().unwrap().logins.is_empty());

    let refused = connect_server(target.clone(), "falsch", None);
    assert!(matches!(refused, Err(PublishError::Login)));
    let (known, found) = connect_server(target.clone(), PASSWORD, None).unwrap();
    assert_eq!(known.url, "https://localhost");
    assert_eq!(known.place, "dw-localhost");
    assert!(found.ready, "{found:?}");

    // Lief es dort schon, bleibt der Platz auch mit einer neuen Adresse.
    let old = ServerTarget {
        place: "dw-alt_de".into(),
        ..known.clone()
    };
    let (moved, _) = connect_server(target, PASSWORD, Some(&old)).unwrap();
    assert!(moved.same_server(&old));
    assert_eq!(moved.place, "dw-alt_de");
}

#[test]
fn rechte_kommen_ohne_passwort_in_der_befehlszeile() {
    for rights in ["root", "free", "password"] {
        let (machine, target) = Machine::start(rights);
        let (known, _) = connect_server(target, PASSWORD, None).unwrap();
        assert!(set_up(&known, PASSWORD).unwrap().ready);
        assert_eq!(machine.calls(), ["inspect", "install", "inspect"]);
        let state = machine.0.lock().unwrap();
        assert!(!state.commands.iter().any(|c| c.contains(PASSWORD)));
    }
    let (_, target) = Machine::start("none");
    let refused = connect_server(target, PASSWORD, None);
    assert!(matches!(refused, Err(PublishError::NoRoot(user)) if user == "betreiber"));
    let (_, target) = Machine::start("expired");
    let refused = connect_server(target, PASSWORD, None);
    assert!(matches!(refused, Err(PublishError::PasswordExpired)));
}

#[test]
fn uebertragen_zurueck_und_offline() {
    let dir = tempfile::tempdir().unwrap();
    let site = product(dir.path());
    let (machine, target) = Machine::start("password");
    let (target, _) = connect_server(target, PASSWORD, None).unwrap();
    machine.calls();

    let steps = Mutex::new(Vec::new());
    let report = |step| steps.lock().unwrap().push(step);
    let host = Server {
        password: PASSWORD,
        env: vec![("DIENST_SCHLUESSEL".into(), "geheim-1".into())],
        report: &report,
    };
    let mut entry = Publication::new(dir.path(), Target::Server(target.clone()));
    assert_eq!(entry.url.as_deref(), Some("https://localhost"));
    assert!(!entry.can_draft());
    assert!(host.conflicts(&site, &entry).unwrap().is_empty());
    assert!(host.before(&site, &entry).unwrap().is_none());
    machine.calls();

    let saves = Mutex::new(0);
    let go = |entry: &mut Publication| {
        host.upload(&site, entry, false, &mut |_, _| {}, &mut |_| {
            *saves.lock().unwrap() += 1;
            Ok(())
        })
    };

    // Reißt beim Wechsel die Verbindung ab, fragt DEVwerft nach, wie es ausging.
    machine.plan("switch", vec![None]);
    go(&mut entry).unwrap();
    assert_eq!(
        *steps.lock().unwrap(),
        [
            Step::Checking,
            Step::Sending,
            Step::Building,
            Step::Trying,
            Step::Securing,
            Step::Starting
        ]
    );
    {
        let state = machine.0.lock().unwrap();
        let (_, args, package) = &state.calls[1];
        assert_eq!(args[0], "dw-localhost");
        assert!(args[1].starts_with(&site.commit[..12]));
        assert_eq!(package[..2], [0x1f, 0x8b], "kein gzip");
        assert!(!state.commands.iter().any(|c| c.contains("geheim-1")));
    }
    assert_eq!(
        machine.calls(),
        [
            "inspect", "receive", "build", "try", "open", "switch", "switch"
        ]
    );

    // Scheitert ein Schritt, kommen die folgenden nicht mehr.
    type Check = fn(&PublishError) -> bool;
    let cases: [(&'static str, u32, Check, usize); 9] = [
        ("receive", 1, |e| matches!(e, PublishError::OnServer(_)), 2),
        ("build", 20, |e| matches!(e, PublishError::Build(_)), 3),
        ("build", 22, |e| matches!(e, PublishError::Space), 3),
        ("try", 21, |e| matches!(e, PublishError::Start(_)), 4),
        (
            "open",
            30,
            |e| matches!(e, PublishError::Certificate { domain, detail } if domain == "localhost" && detail == "Grund"),
            5,
        ),
        ("build", 50, |e| matches!(e, PublishError::ServerBusy), 3),
        ("switch", 24, |e| matches!(e, PublishError::Stuck(_)), 6),
        ("switch", 21, |e| matches!(e, PublishError::Start(_)), 6),
        ("open", 41, |e| matches!(e, PublishError::DockerOld), 5),
    ];
    for (name, code, fits, calls) in cases {
        machine.plan(name, failed(code));
        let err = go(&mut entry).unwrap_err();
        assert!(fits(&err), "{name} {code}: {err}");
        assert_eq!(machine.calls().len(), calls, "{name}");
    }
    assert_eq!(*saves.lock().unwrap(), 1);

    // Was im Weg steht, kommt heraus, bevor etwas übertragen wird.
    let other = format!("{READY}release=a-1\nproduct=fremd\ntitle=Rezepte\n");
    let busy = READY.replace("port80=", "port80=nginx");
    for (found, word) in [(other, "Rezepte"), (busy, "nginx")] {
        machine.plan("inspect", vec![Some((0, found.clone())), Some((0, found))]);
        let err = host.conflicts(&site, &entry).unwrap_err();
        assert!(err.to_string().contains(word), "{err}");
        assert!(go(&mut entry).unwrap_err().to_string().contains(word));
        assert_eq!(machine.calls(), ["inspect", "inspect"]);
    }

    let running = format!("{READY}release=a-1\nrunning=yes\n");
    machine.plan("inspect", vec![Some((0, running))]);
    let before = host.before(&site, &entry).unwrap().unwrap();
    assert!(matches!(&before, Before::Release(name) if name == "a-1"));
    host.restore(&before, &mut entry, &mut |_| Ok(())).unwrap();
    entry.online = true;
    host.take_offline(&mut entry).unwrap();
    assert!(!entry.online);
    assert_eq!(machine.calls(), ["inspect", "back", "stop"]);

    let shown = host.show(&site, &mut entry, &mut |_, _| {}, &mut |_| Ok(()));
    assert!(shown.is_err());

    // Der Link muss zur eigenen Adresse gehören.
    let link = "https://localhost/#invite=abc";
    let wrong = "https://anders.de/#invite=abc";
    machine.plan(
        "invite",
        vec![
            Some((0, format!("Link: {link}\n"))),
            Some((0, wrong.into())),
        ],
    );
    assert_eq!(invite(&target, PASSWORD).unwrap(), link);
    assert!(invite(&target, PASSWORD).is_err());
    for (code, word) in [(40, "Debian"), (42, "Grund")] {
        machine.plan("install", failed(code));
        let err = set_up(&target, PASSWORD).unwrap_err().to_string();
        assert!(err.contains(word), "{err}");
    }
    assert!(check(&target, PASSWORD).unwrap().ready);
}

#[test]
fn der_waechter_bekommt_nur_programm_und_auftrag() {
    let (machine, target) = Machine::start("password");
    let (target, _) = connect_server(target, PASSWORD, None).unwrap();
    machine.calls();
    let order = GuardOrder {
        title: "Notizen".into(),
        to: Some("ich@example.de".into()),
        language: "de".into(),
        zone: "Europe/Berlin".into(),
        ..GuardOrder::default()
    };
    let wrong = GuardOrder {
        to: Some("ich".into()),
        ..order.clone()
    };
    assert!(guard_set(&target, PASSWORD, &wrong).is_err());
    assert!(machine.calls().is_empty());

    let answer = "now=1100\nrunning=yes\norder={\"to\":\"ich@example.de\"}\nstate={\"seen\":1090,\"events\":[{\"kind\":\"silent\",\"at\":5}]}\n";
    machine.plan("guard-set", vec![Some((0, answer.into()))]);
    let guard = guard_set(&target, PASSWORD, &order).unwrap();
    assert!(guard.awake && !guard.mailbox);
    assert_eq!(guard.events[0].kind, EventKind::Silent);
    {
        let state = machine.0.lock().unwrap();
        let (name, args, package) = &state.calls[0];
        assert_eq!(
            (name.as_str(), args[0].as_str()),
            ("guard-set", "dw-localhost")
        );
        let mut files = HashMap::new();
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&package[..]));
        for file in archive.entries().unwrap() {
            let mut file = file.unwrap();
            let mut text = String::new();
            std::io::Read::read_to_string(&mut file, &mut text).unwrap();
            files.insert(file.path().unwrap().display().to_string(), text);
        }
        assert_eq!(files.len(), 4);
        let sent: GuardOrder = serde_json::from_str(&files["produkt.json"]).unwrap();
        assert_eq!(sent.url, "https://localhost");
        assert!(!files["compose.yaml"].contains("ports"));
        assert!(!state.commands.iter().any(|c| c.contains(PASSWORD)));
    }

    assert_eq!(guard_read(&target, PASSWORD).unwrap(), None);
    machine.plan(
        "guard-probe",
        vec![
            Some((0, "Hinweis\n{\"result\":\"access\",\"code\":535}\n".into())),
            Some((0, "{\"result\":\"no-mailbox\"}".into())),
        ],
    );
    let test = || guard_test_mail(&target, PASSWORD);
    assert_eq!(test().unwrap(), MailTest::Access { code: Some(535) });
    assert_eq!(test().unwrap(), MailTest::NoMailbox);
    assert!(test().is_err());
    guard_off(&target, PASSWORD).unwrap();
    machine.plan("guard-set", failed(50));
    let busy = guard_set(&target, PASSWORD, &order);
    assert!(matches!(busy, Err(PublishError::ServerBusy)));
}
