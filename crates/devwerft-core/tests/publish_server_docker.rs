//! Der eigene Server (ADR-0163) gegen einen leeren Linux-Server in Docker: Docker
//! einrichten, veröffentlichen, scheitern, zurück, offline. Braucht Docker, Netz
//! und einige Minuten, deshalb nur auf Wunsch:
//!
//!     cargo test -p devwerft-core --test publish_server_docker -- --ignored --nocapture
//!
//! `DEVWERFT_SERVER_IMAGE` nennt ein anderes Abbild, etwa hinter einem Proxy.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use devwerft_core::care::SystemDirRunner;
use devwerft_core::project::{Block, add_block};
use devwerft_core::publish::{
    Consent, CopyKind, Engine, Eyes, Flaw, Naming, Outcome, Publication, PublishError, Server,
    ServerCopy, ServerTarget, Sight, Site, Target, Wanted, bring_back, check, connect_server,
    copies, download, go_live, greet, guard_off, guard_read, guard_set, guard_test_mail, hand_back,
    invite, prepare, set_up,
};
use devwerft_core::uptime::{EventKind, Guard, GuardOrder, MailState, MailTest};

const PASSWORD: &str = "nur-zum-testen";
const URL: &str = "https://localhost";

fn run(program: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(program).args(args).output().unwrap();
    let text = [out.stdout, out.stderr].concat();
    (
        out.status.success(),
        String::from_utf8_lossy(&text).trim().to_string(),
    )
}

fn must(program: &str, args: &[&str]) -> String {
    let (ok, text) = run(program, args);
    assert!(ok, "{program} {args:?}: {text}");
    text
}

/// Der Server. Er verschwindet am Ende, auch nach einem Fehler.
struct Machine {
    id: String,
    port: u16,
}

impl Machine {
    fn start() -> Self {
        let image = std::env::var("DEVWERFT_SERVER_IMAGE").unwrap_or_else(|_| {
            let name = "devwerft-test-server";
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/server");
            must("docker", &["build", "-q", "-t", name, folder]);
            name.into()
        });
        let id = must(
            "docker",
            &[
                "run",
                "-d",
                "--privileged",
                "--cgroupns=private",
                "-p",
                "127.0.0.1::22",
                &image,
            ],
        );
        let port = must("docker", &["port", &id, "22/tcp"]);
        let port = port.rsplit(':').next().unwrap().parse().unwrap();
        let machine = Self { id, port };
        let started = Instant::now();
        while greet("127.0.0.1", machine.port).is_err() {
            assert!(started.elapsed() < Duration::from_secs(60), "SSH fehlt");
            sleep(Duration::from_millis(500));
        }
        machine
    }

    fn try_shell(&self, command: &str) -> (bool, String) {
        run("docker", &["exec", &self.id, "sh", "-c", command])
    }

    fn shell(&self, command: &str) -> String {
        let (ok, text) = self.try_shell(command);
        assert!(ok, "{command}: {text}");
        text
    }

    /// Ruft das Produkt so auf wie ein Besucher.
    fn fetch(&self, path: &str, more: &str) -> String {
        self.shell(&format!(
            "curl -sk --noproxy '*' -b /tmp/kekse -c /tmp/kekse -w '\\n%{{http_code}}' {more} {URL}{path}"
        ))
    }

    fn entries(&self) -> String {
        self.fetch("/api/entries", "")
    }

    fn login(&self) {
        let body = r#"-H 'content-type: application/json' -d '{"email":"a@b.de","password":"langes passwort"}'"#;
        let done = self.fetch("/api/login", body);
        assert!(done.contains("a@b.de"), "{done}");
    }

    /// Lässt die tägliche Kopie neu entstehen und wartet darauf.
    fn copy_now(&self, target: &ServerTarget) -> ServerCopy {
        self.shell(
            "docker run --rm -v dw-localhost_kopien:/k caddy:2-alpine sh -c 'rm -rf /k/*' && docker restart -t 1 dw-localhost-kopien-1",
        );
        let started = Instant::now();
        loop {
            let found = copies(target, PASSWORD).unwrap();
            assert_eq!(found.trouble, None);
            if let Some(copy) = found.copies.into_iter().next() {
                return copy;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "keine Kopie");
            sleep(Duration::from_millis(500));
        }
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        if std::thread::panicking() {
            println!(
                "{}",
                self.try_shell("docker ps -a; ls -la /opt/devwerft/apps/*")
                    .1
            );
        }
        run("docker", &["rm", "-f", "-v", &self.id]);
    }
}

/// Sieht auf dem Server selbst nach, dort gilt „localhost“. Als kaputt gilt eine
/// Seite mit diesem Titel.
struct Look<'a>(&'a Machine);

const BROKEN: &str = "<title>Kaputt</title>";

impl Eyes for Look<'_> {
    fn page(&self, _: &str) -> Option<String> {
        let page = self.0.fetch("/", "");
        page.strip_suffix("\n200").map(str::to_string)
    }

    fn look(&self, url: &str, _: &Wanted<'_>) -> Sight {
        assert_eq!(url, URL);
        match self.page(url) {
            Some(page) if !page.contains(BROKEN) => Sight::Works {
                feature: None,
                gaps: false,
            },
            Some(_) => Sight::Broken(Flaw::Blank),
            None => Sight::Broken(Flaw::Status { status: 502 }),
        }
    }

    fn rest(&self, _: u32) -> bool {
        sleep(Duration::from_millis(500));
        true
    }
}

fn save(root: &Path) -> Site {
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "x",
            "--allow-empty",
        ],
    ] {
        let done = Command::new("git").current_dir(root).args(args).status();
        assert!(done.unwrap().success());
    }
    prepare(root, "HEAD", &SystemDirRunner).unwrap().unwrap()
}

fn change(root: &Path, file: &str, from: &str, to: &str) {
    let text = fs::read_to_string(root.join(file)).unwrap();
    assert!(text.contains(from), "{file}: {from}");
    fs::write(root.join(file), text.replacen(from, to, 1)).unwrap();
}

struct Desk<'a> {
    machine: &'a Machine,
    bring: Option<&'a Path>,
    entry: Publication,
    steps: Mutex<Vec<String>>,
}

impl Desk<'_> {
    fn publish(&mut self, site: &Site) -> Result<Outcome, PublishError> {
        self.steps.lock().unwrap().clear();
        let started = Instant::now();
        let report = |step| {
            println!("  {:>5.1?} {step:?}", started.elapsed());
            self.steps.lock().unwrap().push(format!("{step:?}"));
        };
        let host = Server {
            password: PASSWORD,
            env: vec![("DEEPL_API_KEY".into(), "it's $ecret".into())],
            bring: self.bring,
            report: &report,
        };
        let out = go_live(
            &host,
            &Look(self.machine),
            site,
            &mut self.entry,
            Consent::default(),
            &mut |_| {},
            &mut |_| Ok(()),
        );
        println!("  {:>5.1?} {out:?}", started.elapsed());
        out
    }
}

/// Der Wächter (ADR-0164): ein Absturz, ein Hänger, je genau eine Nachricht.
fn watched(desk: &mut Desk<'_>, target: &ServerTarget, site: &Site) {
    let machine = desk.machine;
    let app = "docker ps -aqf label=com.docker.compose.service=app";
    let signal = |name: &str| {
        machine.shell(&format!(
            "kill -{name} $(docker inspect -f '{{{{.State.Pid}}}}' $({app}))"
        ))
    };
    let wait = |what: &str, done: &dyn Fn(&Guard) -> bool| {
        let started = Instant::now();
        loop {
            let guard = guard_read(target, PASSWORD).unwrap().unwrap();
            if done(&guard) {
                println!("  {:>5.1?} {what}", started.elapsed());
                return guard;
            }
            assert!(
                started.elapsed() < Duration::from_secs(90),
                "{what}: {guard:?}"
            );
            sleep(Duration::from_millis(500));
        }
    };
    let ports = "ss -Hltnu | awk '{ print $1, $5 }' | sort";

    // Ein Postfach auf dem Server, eingetragen wie in E-MAILS.md beschrieben.
    let mailbox = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/project/starters/login/test/mailbox.js"
    );
    must(
        "docker",
        &["cp", mailbox, &format!("{}:/mailbox.mjs", machine.id)],
    );
    let open = "import { openMailbox } from '/mailbox.mjs';
const box = await openMailbox({ on: (step, line) => { if (step === 'end') console.log('ANGEKOMMEN'); } });
console.log('PORT=' + box.access.port + '=' + box.access.password);";
    machine.shell(&format!(
        "docker run -d --name post --network host -v /mailbox.mjs:/mailbox.mjs:ro node:24-alpine node --input-type=module -e \"{open}\""
    ));
    sleep(Duration::from_secs(2));
    let line = machine.shell("docker logs post | sed -n 's/^PORT=//p'");
    let (port, secret) = line.split_once('=').unwrap();
    machine.shell(&format!(
        "mkdir -p /opt/devwerft/wache && touch /opt/devwerft/wache/erlaube-lokales-smtp && printf \"SMTP_HOST='127.0.0.1'\\nSMTP_PORT='{port}'\\nSMTP_USER='verein@example.com'\\nSMTP_PASSWORD='{secret}'\\n\" > /opt/devwerft/apps/{}/.env",
        target.place
    ));
    desk.publish(site).unwrap();
    let letters = || machine.shell("docker logs post | grep -c ANGEKOMMEN || true");

    // Einrichten öffnet keinen Port.
    let before = machine.shell(ports);
    let order = GuardOrder {
        title: "Notizen".into(),
        to: Some("ich@example.de".into()),
        language: "de".into(),
        zone: "Europe/Berlin".into(),
        ..GuardOrder::default()
    };
    let guard = guard_set(target, PASSWORD, &order).unwrap();
    assert!(
        guard.awake && guard.mailbox && guard.events.is_empty(),
        "{guard:?}"
    );
    assert_eq!(machine.shell(ports), before);
    assert_eq!(guard_test_mail(target, PASSWORD).unwrap(), MailTest::Sent);
    assert_eq!(letters(), "1");

    // Im Test vergeht die Zeit schneller.
    machine.shell("sed -i 's/^const TICK = 30;/const TICK = 1;/; s/^const PATIENCE = 20;/const PATIENCE = 600;/; s/timeout: 10_000/timeout: 1_000/' /opt/devwerft/wache/programm/wache.mjs && docker restart dw-wache");
    wait("der Wächter ist wach", &|g| g.awake);
    signal("KILL");
    let guard = wait("nach dem Absturz", &|g| {
        g.events.last().is_some_and(|e| e.mail.is_some())
    });
    assert_eq!(guard.events.len(), 1, "{guard:?}");
    assert_eq!(guard.events[0].kind, EventKind::Crash);
    assert_eq!(guard.events[0].mail, Some(MailState::Sent));
    assert!(machine.entries().ends_with("200"));
    assert_eq!(letters(), "2");

    // Hängt es, startet Docker nichts neu, der Wächter schon. Die Nachricht von eben genügt.
    signal("STOP");
    let guard = wait("nach dem Hänger", &|g| {
        g.events.len() > 1 && g.events[1].until.is_some()
    });
    assert_eq!(guard.events[1].kind, EventKind::Silent);
    assert!(guard.events[1].restarted.is_some());
    assert_eq!(guard.events[1].mail, Some(MailState::Muted));
    assert!(machine.entries().ends_with("200"));

    // Eine neue Fassung und ein Neustart von Docker sind keine Störung.
    desk.publish(site).unwrap();
    machine.shell("systemctl restart docker; docker start nachbar");
    sleep(Duration::from_secs(10));
    let guard = wait("nach dem Neustart von Docker", &|g| g.awake);
    assert_eq!(guard.events.len(), 2, "{guard:?}");
    assert_eq!(letters(), "2");

    // Ausgeschaltet bleibt nichts zurück.
    guard_off(target, PASSWORD).unwrap();
    assert_eq!(guard_read(target, PASSWORD).unwrap(), None);
    let left = machine.shell("ls -A /opt/devwerft; docker ps -a --format '{{.Names}}'");
    assert!(!left.contains("wache"), "{left}");
    // Offline nehmen entfernt ihn ebenfalls, das prüft das Ende des Durchlaufs.
    guard_set(target, PASSWORD, &order).unwrap();
    machine.shell("docker rm -f post");
}

#[test]
#[ignore = "braucht Docker, Netz und einige Minuten"]
fn vom_leeren_server_zur_laufenden_seite_und_zurueck() {
    let machine = Machine::start();
    let print = greet("127.0.0.1", machine.port).unwrap();
    let target = |user: &str, fingerprint: &str| ServerTarget {
        host: "127.0.0.1".into(),
        port: machine.port,
        user: user.into(),
        url: "localhost".into(),
        fingerprint: fingerprint.into(),
        place: String::new(),
    };

    // Ein anderer Server, ein falsches Passwort und ein Benutzer ohne Rechte.
    let wrong = connect_server(target("root", "SHA256:anders"), PASSWORD, None);
    assert!(matches!(wrong, Err(PublishError::HostKey)));
    let wrong = connect_server(target("root", &print), "falsch", None);
    assert!(matches!(wrong, Err(PublishError::Login)));
    let guest = connect_server(target("gast", &print), PASSWORD, None);
    assert!(matches!(guest, Err(PublishError::NoRoot(_))), "{guest:?}");

    // Der leere Server, mit einem Benutzer, der `sudo` benutzen darf.
    let (target, found) = connect_server(target("betreiber", &print), PASSWORD, None).unwrap();
    println!("{found:?}");
    assert!(found.system.starts_with("Debian"));
    assert_eq!(
        (found.docker, found.naming),
        (Engine::Missing, Naming::Here)
    );
    assert!(found.can_install && !found.ready && found.busy.is_empty());
    let found = set_up(&target, PASSWORD).unwrap();
    assert!(found.ready, "{found:?}");

    // Ein anderer Dienst belegt die Ports: melden, nicht anfassen.
    machine.shell("docker run -d --name nachbar -p 80:80 caddy:2-alpine");
    let found = check(&target, PASSWORD).unwrap();
    assert_eq!(found.busy.len(), 1);
    assert_eq!(found.busy[0].by.as_deref(), Some("nachbar"));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notizen");
    fs::create_dir(&root).unwrap();
    must("git", &["init", "-q", root.to_str().unwrap()]);
    add_block(&root, "Notizen", Block::Login).unwrap();
    let mut desk = Desk {
        machine: &machine,
        bring: None,
        entry: Publication::new(&root, Target::Server(target.clone())),
        steps: Mutex::default(),
    };
    let first = save(&root);
    assert!(matches!(
        desk.publish(&first),
        Err(PublishError::Port { port: 80, .. })
    ));
    machine.shell("docker rm -f nachbar; docker run -d --name nachbar -p 8080:80 caddy:2-alpine");
    let started = "docker inspect -f '{{.State.StartedAt}}' nachbar";
    let neighbour = machine.shell(started);

    // Die erste Fassung.
    assert_eq!(
        desk.publish(&first).unwrap(),
        Outcome::Fine { feature: None }
    );
    assert_eq!(
        *desk.steps.lock().unwrap(),
        [
            "Checking", "Sending", "Building", "Trying", "Securing", "Starting"
        ]
    );
    assert!(desk.entry.online);
    let key = machine.shell(
        "docker exec $(docker ps -qf label=com.docker.compose.service=app) printenv DEEPL_API_KEY PUBLIC_URL",
    );
    assert_eq!(key, format!("it's $ecret\n{URL}"));

    // Das erste Konto und ein Eintrag.
    let link = invite(&target, PASSWORD).unwrap();
    let code = link.split_once("#invite=").unwrap().1;
    let made = machine.fetch(
        "/api/register",
        &format!(
            "-H 'content-type: application/json' -d '{{\"email\":\"a@b.de\",\"password\":\"langes passwort\",\"invitation\":\"{code}\"}}'"
        ),
    );
    assert!(made.contains("a@b.de"), "{made}");
    let add = |title: &str| {
        machine.fetch(
            "/api/entries",
            &format!("-H 'content-type: application/json' -d '{{\"title\":\"{title}\"}}'"),
        )
    };
    assert!(add("Milch").ends_with("201"));

    // Startet nicht: Die laufende Fassung wird nicht einmal angehalten.
    let app = "docker inspect -f '{{.Id}} {{.State.StartedAt}}' $(docker ps -qf label=com.docker.compose.service=app)";
    let running = machine.shell(app);
    change(
        &root,
        "server/app.js",
        "const at =",
        "throw new Error('Absicht');\nconst at =",
    );
    let err = desk.publish(&save(&root)).unwrap_err();
    assert!(
        matches!(&err, PublishError::Start(text) if text.contains("Absicht")),
        "{err}"
    );
    assert_eq!(machine.shell(app), running);
    change(&root, "server/app.js", "throw new Error('Absicht');\n", "");

    // Lässt sich nicht bauen.
    let recipe = fs::read_to_string(root.join("Dockerfile")).unwrap();
    fs::write(root.join("Dockerfile"), format!("{recipe}RUN false\n")).unwrap();
    assert!(matches!(
        desk.publish(&save(&root)),
        Err(PublishError::Build(_))
    ));
    fs::write(root.join("Dockerfile"), recipe).unwrap();
    assert_eq!(machine.shell(app), running);

    // Startet, ist online aber kaputt und hat die Einträge schon umgebaut.
    let page = fs::read_to_string(root.join("public/index.html")).unwrap();
    fs::write(root.join("public/index.html"), BROKEN).unwrap();
    fs::write(
        root.join("migrations/0100_absicht.sql"),
        "DELETE FROM entries;",
    )
    .unwrap();
    assert_eq!(desk.publish(&save(&root)).unwrap(), Outcome::Setback);
    assert_eq!(desk.entry.setback.as_ref().unwrap().kept, None);
    assert_eq!(desk.entry.releases[0].commit, first.commit);
    assert!(machine.entries().contains("Milch"), "{}", machine.entries());

    // Kaputt, aber ohne Umbau: Was inzwischen dazukam, bleibt.
    fs::remove_file(root.join("migrations/0100_absicht.sql")).unwrap();
    assert_eq!(desk.publish(&save(&root)).unwrap(), Outcome::Setback);
    assert!(add("Brot").ends_with("201"));

    // Eine gute neue Fassung mit einer Umstellung.
    fs::write(
        root.join("public/index.html"),
        page.replace("</title>", " neu</title>"),
    )
    .unwrap();
    fs::write(
        root.join("migrations/0100_farbe.sql"),
        "ALTER TABLE entries ADD COLUMN color TEXT;",
    )
    .unwrap();
    let good = save(&root);
    assert_eq!(
        desk.publish(&good).unwrap(),
        Outcome::Fine { feature: None }
    );
    assert!(machine.fetch("/", "").contains("neu</title>"));
    let entries = machine.entries();
    assert!(entries.contains("Milch") && entries.contains("Brot"));

    // Der Abschnitt startet Docker neu und damit auch den Nachbarn, deshalb vorher und nachher.
    assert_eq!(machine.shell(started), neighbour);
    watched(&mut desk, &target, &good);
    assert_eq!(machine.entries(), entries);
    let neighbour = machine.shell(started);
    // Die tägliche Kopie zurückholen: Vorher wird der jetzige Stand aufgehoben, und wer
    // angemeldet war, meldet sich neu an.
    let daily = machine.copy_now(&target);
    assert_eq!((daily.kind, daily.entries), (CopyKind::Daily, Some(2)));
    assert!(add("Honig").ends_with("201"));
    bring_back(&target, PASSWORD, &daily.id).unwrap();
    assert!(machine.entries().ends_with("401"));
    machine.login();
    let entries = machine.entries();
    assert!(entries.contains("Brot") && !entries.contains("Honig"));
    let found = copies(&target, PASSWORD).unwrap().copies;
    assert_eq!(
        (found[0].kind, found[0].entries),
        (CopyKind::Before, Some(3))
    );
    bring_back(&target, PASSWORD, &found[0].id).unwrap();
    machine.login();
    assert!(machine.entries().contains("Honig"));

    // Auf den Rechner geholt. Mit einer unpassenden Kopie ändert sich nichts.
    let latest = copies(&target, PASSWORD).unwrap().copies[1].clone();
    assert_eq!(latest.entries, Some(3));
    let at_home = tempfile::tempdir().unwrap();
    download(&target, PASSWORD, &latest.id, at_home.path()).unwrap();
    let odd = tempfile::tempdir().unwrap();
    fs::create_dir(odd.path().join("data")).unwrap();
    let database = "data/app.sqlite";
    fs::copy(at_home.path().join(database), odd.path().join(database)).unwrap();
    rusqlite::Connection::open(odd.path().join(database))
        .unwrap()
        .execute_batch("UPDATE _migrations SET checksum = 'anders'")
        .unwrap();
    let running = machine.shell(app);
    let refused = hand_back(&target, PASSWORD, odd.path());
    assert!(
        matches!(refused, Err(PublishError::CopyUnfit(_))),
        "{refused:?}"
    );
    assert_eq!(machine.shell(app), running);
    assert!(machine.entries().contains("Honig"));

    // Ein anderes Produkt unter derselben Adresse braucht ein eigenes Ja.
    let other = dir.path().join("anderes");
    fs::create_dir(&other).unwrap();
    must("git", &["init", "-q", other.to_str().unwrap()]);
    add_block(&other, "Anderes", Block::Login).unwrap();
    let foreign = save(&other);
    let mut second = Desk {
        machine: &machine,
        bring: None,
        entry: Publication::new(&other, Target::Server(target.clone())),
        steps: Mutex::default(),
    };
    assert!(matches!(
        second.publish(&foreign),
        Err(PublishError::Taken(_))
    ));

    // Offline: Die Ports sind frei, die Einträge bleiben.
    let host = Server {
        password: PASSWORD,
        env: Vec::new(),
        bring: None,
        report: &|_| {},
    };
    devwerft_core::publish::Host::take_offline(&host, &mut desk.entry).unwrap();
    assert!(!desk.entry.online);
    let found = check(&target, PASSWORD).unwrap();
    assert!(found.ready, "{found:?}");
    assert_eq!(machine.shell("docker ps --format '{{.Names}}'"), "nachbar");
    assert!(matches!(desk.publish(&good).unwrap(), Outcome::Fine { .. }));
    assert!(machine.entries().contains("Brot"));

    // Vorhandene Einträge ersetzt das Mitnehmen nie.
    desk.bring = Some(at_home.path());
    assert!(matches!(desk.publish(&good), Err(PublishError::HasEntries)));
    assert!(machine.entries().contains("Brot"));

    // Umzug: Ein Server ohne Einträge beginnt mit denen vom Rechner.
    devwerft_core::publish::Host::take_offline(&host, &mut desk.entry).unwrap();
    machine
        .shell("docker volume rm dw-localhost_data dw-localhost_kopien; rm -r /opt/devwerft/apps");
    assert!(!check(&target, PASSWORD).unwrap().entries);
    assert!(matches!(desk.publish(&good).unwrap(), Outcome::Fine { .. }));
    machine.login();
    assert!(machine.entries().contains("Honig"));

    // Nichts sonst wurde angefasst, und es bleibt nichts liegen.
    assert_eq!(machine.shell(started), neighbour);
    let left = machine.shell("ls /opt/devwerft/apps/dw-localhost/fassungen | wc -l");
    assert!(left.parse::<u32>().unwrap() <= 2, "{left}");
    let volumes = machine.shell("docker volume ls -q");
    assert!(!volumes.contains("_probe"), "{volumes}");
    let secret = machine.shell(
        "stat -c '%a %U' /opt/devwerft /opt/devwerft/apps/dw-localhost/jetzt/schluessel.env",
    );
    assert_eq!(secret, "700 root\n600 root");
}
