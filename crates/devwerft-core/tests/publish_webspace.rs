//! Eigener Webspace (ADR-0044) gegen einen echten SFTP-Server im selben
//! Prozess, der einen Ordner auf der Platte ausliefert.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::time::Duration;

use devwerft_core::care::SystemDirRunner;
use devwerft_core::forge::UreqClient;
use devwerft_core::publish::{
    Consent, DraftShelf, Entries, Flaw, Host, Kept, Outcome, Publication, PublishError, Site,
    Stage, Target, Visitor, Webspace, WebspaceTarget, connect, go_live, prepare, show_draft,
    withdraw_draft,
};
use devwerft_core::stranger::Report;
use devwerft_core::trial::find_browser;
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, Status, StatusCode,
    Version,
};

#[path = "common/web.rs"]
mod web;

#[derive(Clone)]
struct Server {
    root: PathBuf,
}

struct Client {
    root: PathBuf,
    channels: HashMap<ChannelId, Channel<Msg>>,
}

impl russh::server::Server for Server {
    type Handler = Client;
    fn new_client(&mut self, _: Option<SocketAddr>) -> Client {
        Client {
            root: self.root.clone(),
            channels: HashMap::new(),
        }
    }
}

impl russh::server::Handler for Client {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if (user, password) == ("ich", "richtig") {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: russh::server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        _: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let channel = self.channels.remove(&id).unwrap();
        session.channel_success(id)?;
        let files = Files {
            root: self.root.clone(),
            listed: Vec::new(),
        };
        russh_sftp::server::run(channel.into_stream(), files).await;
        Ok(())
    }
}

/// SFTP ohne die Erweiterung zum direkten Austauschen, wie bei einfachen Anbietern.
struct Files {
    root: PathBuf,
    listed: Vec<String>,
}

impl Files {
    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }
}

fn code(err: std::io::Error) -> StatusCode {
    match err.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        _ => StatusCode::Failure,
    }
}

fn text(bytes: &impl AsRef<[u8]>) -> String {
    String::from_utf8(bytes.as_ref().to_vec()).unwrap()
}

fn done(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".into(),
        language_tag: "en".into(),
    }
}

impl russh_sftp::server::Handler for Files {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn init(&mut self, _: u32, _: HashMap<String, String>) -> Result<Version, StatusCode> {
        Ok(Version::new())
    }

    async fn open(
        &mut self,
        id: u32,
        path: String,
        flags: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        if flags.contains(OpenFlags::CREATE) {
            fs::write(self.at(&text(&path)), "").map_err(code)?;
        }
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        Ok(done(id))
    }

    async fn read(
        &mut self,
        id: u32,
        h: SftpHandle,
        at: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        let mut file = fs::File::open(self.at(&text(&h))).map_err(code)?;
        file.seek(SeekFrom::Start(at)).map_err(code)?;
        let mut data = Vec::new();
        file.take(len.into()).read_to_end(&mut data).map_err(code)?;
        if data.is_empty() {
            return Err(StatusCode::Eof);
        }
        Ok(Data { id, data })
    }

    async fn write(
        &mut self,
        id: u32,
        h: SftpHandle,
        at: u64,
        data: Vec<u8>,
    ) -> Result<Status, StatusCode> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .open(self.at(&text(&h)))
            .map_err(code)?;
        file.seek(SeekFrom::Start(at)).map_err(code)?;
        file.write_all(&data).map_err(code)?;
        Ok(done(id))
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, StatusCode> {
        let meta = fs::metadata(self.at(&text(&path))).map_err(code)?;
        Ok(Attrs {
            id,
            attrs: FileAttributes::from(&meta),
        })
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
        self.listed.clear();
        fs::read_dir(self.at(&text(&path))).map_err(code)?;
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn readdir(&mut self, id: u32, h: SftpHandle) -> Result<Name, StatusCode> {
        if self.listed.contains(&text(&h)) {
            return Err(StatusCode::Eof);
        }
        self.listed.push(text(&h));
        let files = fs::read_dir(self.at(&text(&h)))
            .map_err(code)?
            .map(|e| {
                let e = e.unwrap();
                File::new(
                    e.file_name().to_string_lossy(),
                    FileAttributes::from(&e.metadata().unwrap()),
                )
            })
            .collect();
        Ok(Name { id, files })
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _: FileAttributes,
    ) -> Result<Status, StatusCode> {
        fs::create_dir(self.at(&text(&path)))
            .map(|()| done(id))
            .map_err(code)
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        fs::remove_dir(self.at(&text(&path)))
            .map(|()| done(id))
            .map_err(code)
    }

    async fn remove(&mut self, id: u32, path: String) -> Result<Status, StatusCode> {
        fs::remove_file(self.at(&text(&path)))
            .map(|()| done(id))
            .map_err(code)
    }

    async fn rename(&mut self, id: u32, from: String, to: String) -> Result<Status, StatusCode> {
        if self.at(&text(&to)).exists() {
            return Err(StatusCode::Failure);
        }
        fs::rename(self.at(&text(&from)), self.at(&text(&to)))
            .map(|()| done(id))
            .map_err(code)
    }
}

/// Startet den Server und nennt seinen Port. Er endet mit dem Test.
fn serve(root: &Path) -> u16 {
    let (tell, port) = channel();
    let mut server = Server {
        root: root.to_path_buf(),
    };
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
    port.recv().unwrap()
}

fn target(port: u16, folder: &str) -> WebspaceTarget {
    WebspaceTarget {
        host: "127.0.0.1".into(),
        port,
        user: "ich".into(),
        folder: folder.into(),
        url: "https://example.org".into(),
        fingerprint: None,
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

fn commit(dir: &Path, files: &[(&str, &str)]) -> Site {
    for (path, text) in files {
        fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
        fs::write(dir.join(path), text).unwrap();
    }
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-qm", "stand"]);
    prepare(dir, "HEAD", &SystemDirRunner).unwrap().unwrap()
}

fn send(site: &Site, to: &mut Publication, replace: bool) -> Result<Vec<usize>, PublishError> {
    let mut steps = Vec::new();
    Webspace::new("richtig").upload(
        site,
        to,
        replace,
        &mut |done, _| steps.push(done),
        &mut |_| Ok(()),
    )?;
    Ok(steps)
}

#[test]
fn hochladen_erneuern_und_offline_nehmen() {
    let remote = tempfile::tempdir().unwrap();
    let web = remote.path().join("htdocs");
    fs::create_dir_all(web.join("mail")).unwrap();
    fs::write(web.join("mail/fremd.txt"), "bleibt").unwrap();
    fs::write(web.join("index.html"), "Parkseite").unwrap();
    let port = serve(remote.path());

    let known = connect(target(port, "/htdocs/"), "richtig").unwrap();
    assert!(known.fingerprint.as_deref().unwrap().starts_with("SHA256:"));

    let project = tempfile::tempdir().unwrap();
    git(project.path(), &["init", "-q", "-b", "main"]);
    let big = "x".repeat(300_000);
    let site = commit(
        project.path(),
        &[
            ("index.html", "eins"),
            ("alt/weg.js", "1"),
            ("bilder/groß.js", &big),
        ],
    );
    let mut to = Publication::new(project.path(), Target::Webspace(known));
    let host = Webspace::new("richtig");
    assert_eq!(host.conflicts(&site, &to).unwrap(), ["index.html"]);
    assert!(matches!(
        send(&site, &mut to, false),
        Err(PublishError::Occupied(files)) if files == ["index.html"]
    ));
    assert_eq!(
        fs::read_to_string(web.join("index.html")).unwrap(),
        "Parkseite"
    );

    // Drei Dateien des Produkts, drei für den Startbildschirm (ADR-0109) und eine
    // für unterwegs (ADR-0119).
    assert_eq!(
        send(&site, &mut to, true).unwrap(),
        [0, 1, 2, 3, 4, 5, 6, 7]
    );
    let page = |text: &str| {
        let shown = fs::read_to_string(web.join("index.html")).unwrap();
        shown.ends_with(text) && shown.contains("app-manifest.json")
    };
    assert!(page("eins"));
    assert_eq!(fs::read_to_string(web.join("bilder/groß.js")).unwrap(), big);

    git(project.path(), &["rm", "-q", "alt/weg.js"]);
    let site = commit(project.path(), &[("index.html", "zwei")]);
    assert!(host.conflicts(&site, &to).unwrap().is_empty());
    send(&site, &mut to, false).unwrap();
    assert!(page("zwei"));
    assert!(!web.join("alt").exists());

    host.take_offline(&mut to).unwrap();
    assert!(!to.online && to.uploaded.is_empty());
    let left: Vec<_> = fs::read_dir(&web)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["mail"]);
    assert!(web.join("mail/fremd.txt").exists());
}

#[test]
fn zugang_ordner_und_serverschluessel() {
    let remote = tempfile::tempdir().unwrap();
    fs::create_dir(remote.path().join("html")).unwrap();
    let port = serve(remote.path());
    assert!(matches!(
        connect(target(port, "html"), "falsch"),
        Err(PublishError::Login)
    ));
    let Err(PublishError::Folder { available, .. }) = connect(target(port, "htdocs"), "richtig")
    else {
        panic!("der Ordner fehlt");
    };
    assert_eq!(available, "html");
    let known = connect(target(port, "html"), "richtig").unwrap();

    // Ein anderer Server unter derselben Adresse bekommt das Passwort nicht.
    let mut moved = known;
    moved.port = serve(remote.path());
    assert!(matches!(
        connect(moved, "richtig"),
        Err(PublishError::HostKey)
    ));
}

/// Veröffentlicht den letzten Stand und sieht unter `url` nach.
fn publish(site: &Site, to: &mut Publication, consent: Consent) -> (Outcome, Vec<Stage>) {
    let mut stages = Vec::new();
    let eyes = Visitor {
        http: &UreqClient::default(),
        browser: None,
        language: "de",
        pause: Duration::from_millis(1),
        cancel: &AtomicBool::new(false),
    };
    let outcome = go_live(
        &Webspace::new("richtig"),
        &eyes,
        site,
        to,
        consent,
        &mut |stage| stages.push(stage),
        &mut |_| Ok(()),
    );
    (outcome.unwrap(), stages)
}

fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .flat_map(|p| {
            if p.is_dir() {
                tree(&p)
            } else {
                vec![(p.clone(), fs::read(&p).unwrap())]
            }
        })
        .collect();
    all.sort();
    all
}

const COUNTER: &str = r#"<!doctype html><title>Zähler</title><h1>Zähler</h1><p id=n></p>
<button onclick="n.textContent = 'Stand 1'">Plus</button><script src="teile/v1.js"></script>"#;
const ROUTES: &str = r#"{"routes":[{"feature":"Zählen","steps":[{"do":"click","on":"Plus"},
{"do":"expect","text":"Stand 1"}]}]}"#;

#[test]
fn eine_kaputte_fassung_weicht_wieder_der_vorigen() {
    let remote = tempfile::tempdir().unwrap();
    let web = remote.path().join("htdocs");
    fs::create_dir(&web).unwrap();
    fs::write(web.join("notiz.txt"), "fremd").unwrap();
    let online = web::serve(&web);
    let mut place = target(serve(remote.path()), "htdocs");
    place.url = online.url();
    let known = connect(place, "richtig").unwrap();

    let project = tempfile::tempdir().unwrap();
    git(project.path(), &["init", "-q", "-b", "main"]);
    let good = commit(
        project.path(),
        &[
            ("index.html", COUNTER),
            ("teile/v1.js", "1"),
            (".devwerft/klickwege.json", ROUTES),
        ],
    );
    let mut to = Publication::new(project.path(), Target::Webspace(known));
    let browser = !find_browser(None).is_empty();
    let fine = Outcome::Fine {
        feature: browser.then(|| "Zählen".into()),
    };
    let (outcome, stages) = publish(&good, &mut to, Consent::default());
    assert_eq!(outcome, fine);
    assert!(!stages.contains(&Stage::Returning));
    let before = tree(&web);
    let entry = to.clone();

    // Der Anbieter liefert eine neue Datei nicht aus. Eine fremde wird mit Erlaubnis ersetzt.
    git(project.path(), &["rm", "-q", "teile/v1.js"]);
    let blocked = COUNTER.replace("teile/v1.js", "neu/gesperrt.js");
    let bad = commit(
        project.path(),
        &[
            ("index.html", &blocked),
            ("neu/gesperrt.js", "2"),
            ("notiz.txt", "eigene"),
        ],
    );
    let replace = Consent {
        replace: true,
        at: 7,
        ..Consent::default()
    };
    let (outcome, stages) = publish(&bad, &mut to, replace);
    assert_eq!(outcome, Outcome::Setback);
    assert_eq!(stages[0], Stage::CheckingOld);
    assert_eq!(stages.last(), Some(&Stage::Returning));
    assert_eq!(tree(&web), before, "auch die fremde Datei ist wieder da");
    let setback = to.setback.take().unwrap();
    assert_eq!((setback.at, &setback.commit), (7, &bad.commit));
    let file = "neu/gesperrt.js".to_string();
    assert_eq!(setback.flaw, Flaw::Missing { file });
    assert_eq!(setback.kept, None);
    assert_eq!(to, entry, "alles steht wie vorher");

    if browser {
        // Alle Dateien kommen an, aber der Knopf tut nichts mehr.
        let dead = COUNTER.replace("Stand 1", "Stand 0");
        let bad = commit(project.path(), &[("index.html", &dead)]);
        assert_eq!(publish(&bad, &mut to, replace).0, Outcome::Setback);
        assert_eq!(tree(&web), before);
        let flaw = to.setback.as_ref().unwrap().flaw.clone();
        assert!(matches!(flaw, Flaw::Route { feature, step: 2, .. } if feature == "Zählen"));
    }

    // Auf Wunsch bleibt sie trotzdem.
    let stay = Consent {
        stay: true,
        ..replace
    };
    publish(&bad, &mut to, stay);
    assert_eq!(to.setback.as_ref().unwrap().kept, Some(Kept::Chosen));
    assert_eq!(to.releases[0].commit, bad.commit);
    assert!(web.join("neu/gesperrt.js").exists());

    // War schon die vorige gestört, geht nichts zurück.
    publish(&bad, &mut to, replace);
    assert_eq!(to.setback.as_ref().unwrap().kept, Some(Kept::Shaky));
    assert!(web.join("neu/gesperrt.js").exists());

    // Die nächste gute Fassung räumt den Hinweis weg.
    let better = COUNTER.replace("teile/v1.js", "neu/v3.js");
    let good = commit(
        project.path(),
        &[("index.html", &better), ("neu/v3.js", "3")],
    );
    assert_eq!(publish(&good, &mut to, replace).0, fine);
    assert_eq!(to.setback, None);
}

#[test]
fn ein_entwurf_liegt_im_eigenen_ordner() {
    let remote = tempfile::tempdir().unwrap();
    let web = remote.path().join("htdocs");
    fs::create_dir(&web).unwrap();
    fs::write(web.join("fremd.txt"), "fremd").unwrap();
    let online = web::serve(&web);
    let mut place = target(serve(remote.path()), "htdocs");
    place.url = online.url();
    let known = connect(place, "richtig").unwrap();
    let project = tempfile::tempdir().unwrap();
    git(project.path(), &["init", "-q", "-b", "main"]);
    let page =
        |text: &str| format!("<title>Zähler</title>{text}<script src=\"teile/v1.js\"></script>");
    let files = [("index.html", &*page("eins")), ("teile/v1.js", "1")];
    let first = commit(project.path(), &files);
    let mut to = Publication::new(project.path(), Target::Webspace(known.clone()));
    publish(&first, &mut to, Consent::default());
    let before = tree(&web);
    let entry = to.clone();

    let shelf = DraftShelf::new(&remote.path().join("ablage"));
    let cancel = AtomicBool::new(false);
    let http = UreqClient::default();
    let eyes = Visitor {
        http: &http,
        browser: None,
        language: "de",
        pause: Duration::from_millis(1),
        cancel: &cancel,
    };
    let host = Webspace::new("richtig");
    let show = |site: &Site, to: &mut Publication| {
        let with = (site, &Report::default());
        show_draft(&host, &eyes, &shelf, with, to, 5, &mut |_| {}, &mut |_| {
            Ok(())
        })
    };
    let second = commit(
        project.path(),
        &[("index.html", &page("zwei")), ("seiten/a.html", "<html>a")],
    );
    show(&second, &mut to).unwrap();
    let draft = to.draft.clone().unwrap();
    assert!(draft.ready && draft.checked && draft.flaw.is_none());
    assert_eq!(draft.entries, Entries::Browser);
    assert_eq!(draft.url, Some(format!("{}/{}", online.url(), draft.place)));
    let folder = web.join(&draft.place);
    for name in ["index.html", "seiten/a.html"] {
        let text = fs::read_to_string(folder.join(name)).unwrap();
        assert!(text.contains("noindex"), "{name}");
    }
    // Kein Vorrat für unterwegs, sonst überlebte er das Verwerfen.
    let worker = fs::read_to_string(folder.join("app-offline.js")).unwrap();
    assert!(!worker.contains("serviceWorker"));
    let public = || {
        let mut all = tree(&web);
        all.retain(|(path, _)| !path.starts_with(&folder));
        all
    };
    assert_eq!(public(), before, "was alle sehen, bleibt");
    to.draft = None;
    assert_eq!(to, entry);
    to.draft = Some(draft.clone());

    // Ein erneuerter Zugang mit anderer Adresse gilt auch für den Entwurf.
    let mut moved = to.clone();
    moved.reconnect(WebspaceTarget {
        url: "https://neu.de".into(),
        ..known
    });
    let url = moved.draft.unwrap().url.unwrap();
    assert_eq!(url, format!("https://neu.de/{}", draft.place));

    // Das Projekt ist inzwischen weiter. Online geht trotzdem genau das Gezeigte.
    commit(project.path(), &[("index.html", &page("drei"))]);
    let (site, _) = shelf.take(project.path(), &draft).unwrap();
    assert_eq!(site.files, second.files);
    publish(&site, &mut to, Consent::default());
    // Dazu kommt nur die Adresse für das Bild beim Teilen (ADR-0158).
    let finished = second.finished(to.url.as_deref(), false).unwrap();
    for file in &finished.files {
        let there = fs::read(web.join(&file.path)).unwrap();
        assert_eq!(there, finished.read(&file.path).unwrap(), "{}", file.path);
    }
    assert!(to.draft_is_live());

    // Auch was sonst noch im Ordner liegt, verschwindet beim Verwerfen.
    fs::create_dir(folder.join("rest")).unwrap();
    fs::write(folder.join("rest/x.devwerft-neu"), "halb").unwrap();
    withdraw_draft(&host, &eyes, &shelf, &mut to, &mut |_| Ok(())).unwrap();
    assert!(!folder.exists() && web.join("fremd.txt").exists());
    assert!(matches!(
        shelf.take(project.path(), &draft),
        Err(PublishError::DraftLost)
    ));

    // Verändertes wird nie übernommen.
    show(&second, &mut to).unwrap();
    let draft = to.draft.clone().unwrap();
    let kept = tree(&remote.path().join("ablage"));
    let (file, _) = kept.iter().find(|(p, _)| p.ends_with("v1.js")).unwrap();
    fs::write(file, "2").unwrap();
    assert!(matches!(
        shelf.take(project.path(), &draft),
        Err(PublishError::DraftLost)
    ));
    withdraw_draft(&host, &eyes, &shelf, &mut to, &mut |_| Ok(())).unwrap();

    // Verweise auf die Hauptadresse träfen dort die Fassung für alle.
    let rooted = page("vier").replace("teile/", "/teile/");
    let rooted = commit(project.path(), &[("index.html", &rooted)]);
    let before = tree(&web);
    assert!(rooted.rooted() && !second.rooted());
    assert!(show(&rooted, &mut to).is_err() && to.draft.is_none());
    assert_eq!(tree(&web), before);
}
