//! Steuert einen Browser über das Chrome DevTools Protocol. Nur das Nötige:
//! eine Seite öffnen, bedienen, fotografieren und mithören, was schiefgeht.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, BufReader};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Value, json};
use tempfile::TempDir;
use tungstenite::{Message, WebSocket};

use crate::sandbox::{self, Tree};

/// Der erste Start nach dem Hochfahren liest den Browser ganz von der Platte. Auf
/// langsamen Rechnern dauert das über eine halbe Minute. Endet er vorher, fällt es
/// sofort auf.
const START_LIMIT: Duration = Duration::from_secs(90);
const CALL_LIMIT: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_millis(25);
/// Mehr Meldungen helfen niemandem.
const MAX_NOISE: usize = 10;

#[derive(Debug)]
pub(crate) enum Broken {
    Cancelled,
    /// Der Browser antwortet nicht mehr.
    Lost(String),
    /// Der Browser lehnt einen Befehl ab.
    Refused(String),
}

/// Was auf der Seite schiefging, seit sie geöffnet wurde.
#[derive(Debug, Default)]
pub(crate) struct Noise {
    /// Abgebrochene Skripte und Fehlermeldungen.
    pub errors: Vec<String>,
    /// Eigene Dateien, die es nicht gibt.
    pub missing: Vec<String>,
    /// HTTP-Status der Seite selbst.
    pub status: Option<u64>,
    pub loaded: bool,
    /// Die Seite wollte etwas abschicken und durfte nicht ([`Manners`]).
    pub held: bool,
    /// Ein Server im Netz war nicht zu erreichen.
    pub cut: bool,
}

/// Wie sich ein Besuch auf einer veröffentlichten Seite benimmt. Abschicken darf er
/// dort nie etwas, sonst stünden Probeeinträge im echten Produkt (ADR-0136).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Manners {
    /// Klicken und eintippen, auch keine dauerhafte Verbindung.
    Act,
    /// Nur ansehen.
    Read,
}

/// Eine Datei, die die Seite geholt hat.
struct Fetched {
    url: String,
    bytes: u64,
    picture: bool,
}

/// Langsames Mobilfunknetz: 1,6 Mbit/s und 150 ms bis zur Antwort. Mit denselben
/// Werten misst Lighthouse.
pub(super) const SLOW_DOWN: u64 = 1_600_000 / 8;
const SLOW_UP: u64 = 750_000 / 8;
const SLOW_LATENCY: u64 = 150;
/// So lange wartet ein Besuch, bis die Seite geladen ist.
pub(super) const PATIENCE: Duration = Duration::from_secs(20);
/// So lange ist nichts zu holen, dann gilt die Seite als fertig.
const QUIET: Duration = Duration::from_millis(500);

/// Ohne dauerhafte Verbindung, aber mit einer Meldung, dass die Seite eine wollte.
const NO_SOCKETS: &str = "window.WebSocket = class { constructor() { devwerftHeld(''); \
     throw new DOMException('blocked', 'SecurityError'); } };";

pub(crate) struct Browser<'a> {
    socket: WebSocket<Steady>,
    child: Child,
    tree: Tree,
    #[cfg(unix)]
    guard: Option<Guard>,
    cancel: &'a AtomicBool,
    next: u64,
    session: Option<String>,
    context: Option<String>,
    origin: String,
    pub noise: Noise,
    /// Zugangsschlüssel, die nie beim Browser ankommen dürfen (ADR-0129).
    pub secrets: Vec<String>,
    /// Einer davon kam doch an.
    pub leaked: bool,
    /// Steht nur auf veröffentlichten Seiten.
    pub manners: Option<Manners>,
    /// Die nächste Seite lädt über ein langsames Netz (ADR-0155).
    pub slow: bool,
    /// Was die offene Seite geholt hat, nach Kennung der Anfrage.
    fetched: BTreeMap<String, Fetched>,
    /// Beginn des Ladens, sein Ende und die letzte Bewegung im Netz.
    began: Instant,
    ready: Option<Instant>,
    stirred: Instant,
    /// Adressen offener Anfragen, um Störungen zuzuordnen.
    asked: BTreeMap<String, String>,
    /// Antworten des Produkts, die noch darauf geprüft werden.
    answers: BTreeSet<String>,
    bodies: BTreeSet<u64>,
    _profile: TempDir,
}

impl Drop for Browser<'_> {
    fn drop(&mut self) {
        self.tree.kill();
        // Vor dem Abholen: Danach kann die Nummer des Browsers neu vergeben sein.
        #[cfg(unix)]
        drop(self.guard.take());
        let _ = self.child.wait();
    }
}

/// Beendet den Browser, wenn DEVwerft abstürzt und selbst nicht mehr aufräumt.
/// Mit der App schließt sich die Eingabe der Wache, darauf wartet sie. Unter
/// Windows erledigt das der Job (`sandbox::tree`).
#[cfg(unix)]
struct Guard(Child);

#[cfg(unix)]
impl Guard {
    fn over(browser: &Child) -> std::io::Result<Self> {
        use std::os::unix::process::CommandExt;
        crate::process::command("/bin/sh")
            .args(["-c", "read -r _; kill -s KILL -- \"-$1\"", "sh"])
            .arg(browser.id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Ein Signal an die Gruppe der App soll die Wache nicht treffen.
            .process_group(0)
            .spawn()
            .map(Self)
    }
}

#[cfg(unix)]
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn lost(err: impl std::fmt::Display) -> Broken {
    Broken::Lost(err.to_string())
}

impl<'a> Browser<'a> {
    /// Startet `program` ohne Fenster und mit einem leeren Wegwerfprofil. Die
    /// eigenen Anmeldungen und Daten des Nutzers sind darin nicht vorhanden.
    pub fn start(program: &Path, cancel: &'a AtomicBool) -> Result<Self, Broken> {
        Self::launch(program, &[], cancel)
    }

    /// Wie [`Self::start`], erreicht aber nur `localhost` an diesem Port. Alles andere
    /// geht an einen Vermittler, den es nicht gibt, auch aus Workern heraus.
    pub fn start_apart(program: &Path, port: u16, cancel: &'a AtomicBool) -> Result<Self, Broken> {
        let only = format!("--proxy-bypass-list=<-loopback>;localhost:{port}");
        Self::launch(
            program,
            &["--proxy-server=http://127.0.0.1:9", &only],
            cancel,
        )
    }

    fn launch(program: &Path, more: &[&str], cancel: &'a AtomicBool) -> Result<Self, Broken> {
        let profile = tempfile::Builder::new()
            .prefix("devwerft-browser-")
            .tempdir()
            .map_err(lost)?;
        let mut command = crate::process::command(program);
        command
            .arg("--headless")
            .arg("--remote-debugging-port=0")
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .args(more)
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-default-apps",
                "--disable-extensions",
                "--disable-sync",
                "--hide-scrollbars",
                "--mute-audio",
                "--password-store=basic",
                "--use-mock-keychain",
                // Spiele brauchen WebGL auch ohne Grafikkarte.
                "--enable-unsafe-swiftshader",
                "about:blank",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let (mut child, tree) = sandbox::spawn(&mut command).map_err(lost)?;
        // Ohne Wache fehlt nur die Vorsorge für einen Absturz.
        #[cfg(unix)]
        let guard = Guard::over(&child).ok();
        let stderr = child.stderr.take().expect("stderr ist umgeleitet");
        let started = await_address(stderr, cancel).and_then(connect);
        match started {
            Ok(socket) => Ok(Self {
                socket,
                child,
                tree,
                #[cfg(unix)]
                guard,
                cancel,
                next: 0,
                session: None,
                context: None,
                origin: String::new(),
                noise: Noise::default(),
                secrets: Vec::new(),
                leaked: false,
                manners: None,
                slow: false,
                fetched: BTreeMap::new(),
                began: Instant::now(),
                ready: None,
                stirred: Instant::now(),
                asked: BTreeMap::new(),
                answers: BTreeSet::new(),
                bodies: BTreeSet::new(),
                _profile: profile,
            }),
            Err(err) => {
                tree.kill();
                #[cfg(unix)]
                drop(guard);
                let _ = child.wait();
                Err(err)
            }
        }
    }

    /// Öffnet `url` als neuer Besucher: ohne Speicher früherer Seiten.
    pub fn open(&mut self, url: &str, size: Size, locale: &str) -> Result<(), Broken> {
        self.close_page();
        let context = self.call("Target.createBrowserContext", json!({}))?;
        let context = text(&context["browserContextId"]);
        self.context = Some(context.clone());
        let target = self.call(
            "Target.createTarget",
            json!({"url": "about:blank", "browserContextId": context}),
        )?;
        let attached = self.call(
            "Target.attachToTarget",
            json!({"targetId": target["targetId"], "flatten": true}),
        )?;
        self.session = Some(text(&attached["sessionId"]));
        self.noise = Noise::default();
        self.fetched.clear();
        self.origin = origin(url);
        for domain in [
            "Page.enable",
            "Runtime.enable",
            "Network.enable",
            "Log.enable",
        ] {
            self.call(domain, json!({}))?;
        }
        self.behave()?;
        if self.slow {
            self.call(
                "Network.emulateNetworkConditions",
                json!({
                    "offline": false, "latency": SLOW_LATENCY,
                    "downloadThroughput": SLOW_DOWN, "uploadThroughput": SLOW_UP,
                }),
            )?;
        }
        self.resize(size)?;
        self.call("Emulation.setLocaleOverride", json!({"locale": locale}))?;
        self.navigate("Page.navigate", json!({"url": url}))
    }

    fn behave(&mut self) -> Result<(), Broken> {
        self.asked.clear();
        let Some(manners) = self.manners else {
            return Ok(());
        };
        // Gefragt ist, was der Server jetzt ausliefert, nicht ein Vorrat (ADR-0119).
        self.call("Network.setBypassServiceWorker", json!({"bypass": true}))?;
        self.call("Fetch.enable", json!({"patterns": [{"urlPattern": "*"}]}))?;
        if manners == Manners::Act {
            self.call("Runtime.addBinding", json!({"name": "devwerftHeld"}))?;
            self.call(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": NO_SOCKETS}),
            )?;
        }
        Ok(())
    }

    pub fn resize(&mut self, size: Size) -> Result<(), Broken> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": size.width, "height": size.height,
                "deviceScaleFactor": size.scale, "mobile": size.mobile,
            }),
        )
        .map(drop)
    }

    pub fn reload(&mut self) -> Result<(), Broken> {
        self.navigate("Page.reload", json!({}))
    }

    /// Lädt auch, was der Browser sich gemerkt hat, neu.
    pub fn reload_fresh(&mut self) -> Result<(), Broken> {
        self.navigate("Page.reload", json!({"ignoreCache": true}))
    }

    fn navigate(&mut self, method: &str, params: Value) -> Result<(), Broken> {
        self.noise.loaded = false;
        self.ready = None;
        self.began = Instant::now();
        self.stirred = self.began;
        let answer = self.call(method, params)?;
        if let Some(err) = answer["errorText"].as_str() {
            return Err(Broken::Refused(err.to_string()));
        }
        let started = Instant::now();
        // Manche Seiten laden endlos nach. Beurteilt wird, was zu sehen ist.
        while !self.noise.loaded && started.elapsed() < PATIENCE {
            self.pause(TICK)?;
        }
        Ok(())
    }

    /// Wartet, bis die Seite nichts mehr holt. `false`, wenn sie nach `limit`
    /// immer noch nicht zur Ruhe kommt.
    pub fn settle(&mut self, limit: Duration) -> Result<bool, Broken> {
        let started = Instant::now();
        while self.stirred.elapsed() < QUIET {
            if started.elapsed() > limit {
                return Ok(false);
            }
            self.pause(TICK)?;
        }
        Ok(true)
    }

    /// So lange dauerte das Laden. Kommt die Seite nie zur Ruhe, zählt nur, bis
    /// der Browser sie für geladen hält.
    pub fn took(&self, quiet: bool) -> Option<Duration> {
        let ready = self.ready?;
        let end = if quiet {
            ready.max(self.stirred)
        } else {
            ready
        };
        Some(end.duration_since(self.began))
    }

    /// Alles, was die Seite geholt hat: Pfad, Größe auf der Leitung, ob Bild.
    pub fn loads(&self) -> impl Iterator<Item = (&str, u64, bool)> {
        self.fetched.values().map(|f| {
            let own = crate::url::strip_origin(&f.url, &self.origin);
            let path = own.filter(|path| path.starts_with('/')).unwrap_or(&f.url);
            (path, f.bytes, f.picture)
        })
    }

    /// Schreibt mit, was die Seite holt. Eingebettetes steckt schon in der Datei,
    /// in der es steht.
    fn tally(&mut self, message: &Value) {
        let params = &message["params"];
        let id = params["requestId"].as_str().unwrap_or_default();
        match message["method"].as_str().unwrap_or_default() {
            "Network.requestWillBeSent" => {
                let url = params["request"]["url"].as_str().unwrap_or_default();
                if !url.starts_with("http") {
                    return;
                }
                let file = Fetched {
                    url: url.into(),
                    bytes: 0,
                    picture: params["type"] == "Image",
                };
                self.fetched.insert(id.into(), file);
            }
            // Ein großer Download ist Bewegung, auch wenn er noch läuft.
            "Network.dataReceived" if self.fetched.contains_key(id) => {}
            "Network.loadingFinished" => {
                let Some(file) = self.fetched.get_mut(id) else {
                    return;
                };
                file.bytes = params["encodedDataLength"].as_f64().unwrap_or_default() as u64;
            }
            _ => return,
        }
        self.stirred = Instant::now();
    }

    /// Was laut Browser dagegen spricht, die Seite wie eine App abzulegen. Fragt
    /// ohne eigenes Besucherprofil, darin wäre das nie möglich.
    #[cfg(test)]
    pub fn install_problems(&mut self, url: &str) -> Result<Vec<String>, Broken> {
        self.close_page();
        let page = self.call("Target.createTarget", json!({"url": url}))?;
        let attached = self.call(
            "Target.attachToTarget",
            json!({"targetId": page["targetId"], "flatten": true}),
        )?;
        self.session = attached["sessionId"].as_str().map(str::to_string);
        // Bis die Seite da ist, urteilt der Browser über die leere davor.
        let ready = format!(
            "location.href === {} && document.readyState === 'complete'",
            json!(url)
        );
        let started = Instant::now();
        while !matches!(self.evaluate(&ready), Ok(Value::Bool(true)))
            && started.elapsed() < Duration::from_secs(20)
        {
            self.pause(TICK)?;
        }
        let found = self.call("Page.getInstallabilityErrors", json!({}))?;
        Ok(found["installabilityErrors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["errorId"].as_str().map(str::to_string))
            .collect())
    }

    fn close_page(&mut self) {
        self.session = None;
        if let Some(context) = self.context.take() {
            let _ = self.call(
                "Target.disposeBrowserContext",
                json!({"browserContextId": context}),
            );
        }
    }

    /// Wertet einen Ausdruck auf der Seite aus.
    pub fn evaluate(&mut self, expression: &str) -> Result<Value, Broken> {
        let answer = self.call(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
        )?;
        if let Some(details) = answer.get("exceptionDetails") {
            return Err(Broken::Refused(describe(details)));
        }
        Ok(answer["result"]["value"].clone())
    }

    /// Zeigt die Seite so, wie sie auf einem hellen oder dunklen Gerät aussieht.
    pub fn dark(&mut self, dark: bool) -> Result<(), Broken> {
        let value = if dark { "dark" } else { "light" };
        self.call(
            "Emulation.setEmulatedMedia",
            json!({"features": [{"name": "prefers-color-scheme", "value": value}]}),
        )
        .map(drop)
    }

    pub fn screenshot(&mut self) -> Result<Vec<u8>, Broken> {
        self.capture(json!({"format": "png"}))
    }

    pub fn jpeg(&mut self, quality: u8) -> Result<Vec<u8>, Broken> {
        self.capture(json!({"format": "jpeg", "quality": quality}))
    }

    fn capture(&mut self, how: Value) -> Result<Vec<u8>, Broken> {
        let answer = self.call("Page.captureScreenshot", how)?;
        base64::engine::general_purpose::STANDARD
            .decode(answer["data"].as_str().unwrap_or_default())
            .map_err(lost)
    }

    pub fn click(&mut self, x: f64, y: f64) -> Result<(), Broken> {
        for (kind, buttons) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)] {
            let button = if kind == "mouseMoved" { "none" } else { "left" };
            self.call(
                "Input.dispatchMouseEvent",
                json!({
                    "type": kind, "x": x, "y": y, "button": button,
                    "buttons": buttons, "clickCount": 1,
                }),
            )?;
        }
        Ok(())
    }

    /// Nimmt den Zeiger von der Seite, damit nichts hervorgehoben bleibt.
    pub fn leave(&mut self) -> Result<(), Broken> {
        self.call(
            "Input.dispatchMouseEvent",
            json!({"type": "mouseMoved", "x": -1, "y": -1, "button": "none"}),
        )
        .map(drop)
    }

    pub fn insert(&mut self, text: &str) -> Result<(), Broken> {
        self.call("Input.insertText", json!({"text": text}))
            .map(drop)
    }

    pub fn press(&mut self, key: &str) -> Result<(), Broken> {
        let (key, code, number, typed) = key_of(key);
        for kind in ["keyDown", "keyUp"] {
            let mut event = json!({
                "type": kind, "key": key, "code": code,
                "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number,
            });
            if kind == "keyDown" && !typed.is_empty() {
                event["text"] = json!(typed);
            }
            self.call("Input.dispatchKeyEvent", event)?;
        }
        Ok(())
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, Broken> {
        let id = self.send(method, params)?;
        let started = Instant::now();
        loop {
            let Some(message) = self.receive()? else {
                if started.elapsed() > CALL_LIMIT {
                    return Err(Broken::Lost(format!("{method}: keine Antwort")));
                }
                continue;
            };
            if message["id"] == id {
                return match message.get("error") {
                    Some(err) => Err(Broken::Refused(format!(
                        "{method}: {}",
                        text(&err["message"])
                    ))),
                    None => Ok(message["result"].clone()),
                };
            }
        }
    }

    fn send(&mut self, method: &str, params: Value) -> Result<u64, Broken> {
        self.next += 1;
        let mut message = json!({"id": self.next, "method": method, "params": params});
        if let Some(session) = &self.session {
            message["sessionId"] = json!(session);
        }
        self.socket
            .send(Message::text(message.to_string()))
            .map_err(lost)?;
        Ok(self.next)
    }

    /// Hört eine Weile nur zu.
    pub fn pause(&mut self, time: Duration) -> Result<(), Broken> {
        let started = Instant::now();
        while started.elapsed() < time {
            self.receive()?;
        }
        Ok(())
    }

    /// Eine Nachricht, falls gerade eine da ist. Ereignisse werden vermerkt.
    fn receive(&mut self) -> Result<Option<Value>, Broken> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Broken::Cancelled);
        }
        let message = match self.socket.read() {
            Ok(Message::Text(text)) => text,
            Ok(_) => return Ok(None),
            Err(tungstenite::Error::Io(err)) if nothing_yet(&err) => return Ok(None),
            Err(err) => return Err(lost(err)),
        };
        let message: Value = serde_json::from_str(message.as_str()).map_err(lost)?;
        // Nur die offene Seite zählt, nicht die gerade geschlossene.
        if message.get("method").is_some()
            && message["sessionId"].as_str() == self.session.as_deref()
        {
            self.tally(&message);
            self.notice(&message)?;
            if !self.secrets.is_empty() {
                self.watch_keys(&message)?;
            }
        }
        if let Some(id) = message["id"].as_u64()
            && self.bodies.remove(&id)
        {
            // Ohne Angabe der Art kommt auch Text als Base64 an.
            let result = &message["result"];
            let body = result["body"].as_str().unwrap_or_default();
            match result["base64Encoded"].as_bool() {
                Some(true) => {
                    let bytes = base64::engine::general_purpose::STANDARD.decode(body);
                    let text = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
                    self.compare(&Value::String(text));
                }
                _ => self.compare(&result["body"]),
            }
        }
        Ok(Some(message))
    }

    /// Steht ein Schlüssel in einer Anfrage der Seite oder in einer Antwort des
    /// eigenen Servers? Antworten fremder Dienste zählen nicht.
    fn watch_keys(&mut self, message: &Value) -> Result<(), Broken> {
        let params = &message["params"];
        let id = params["requestId"].as_str().unwrap_or_default();
        match message["method"].as_str().unwrap_or_default() {
            "Network.requestWillBeSent" => self.compare(&params["request"]),
            "Network.responseReceived" => {
                let own = params["response"]["url"]
                    .as_str()
                    .is_some_and(|url| crate::url::same_origin(url, &self.origin));
                if own {
                    self.answers.insert(id.to_string());
                }
                self.compare(&params["response"]["headers"]);
            }
            "Network.loadingFinished" if self.answers.remove(id) => {
                let id = self.send("Network.getResponseBody", json!({"requestId": id}))?;
                self.bodies.insert(id);
            }
            _ => {}
        }
        Ok(())
    }

    fn compare(&mut self, value: &Value) {
        self.leaked |= match value {
            Value::String(text) => self.secrets.iter().any(|secret| {
                text.contains(secret.as_str())
                    || text.contains(url_encoded(secret).as_str())
                    || text.contains(url_encoded_lower(secret).as_str())
            }),
            Value::Array(list) => return list.iter().for_each(|v| self.compare(v)),
            Value::Object(map) => return map.values().for_each(|v| self.compare(v)),
            _ => false,
        };
    }

    fn notice(&mut self, message: &Value) -> Result<(), Broken> {
        let params = &message["params"];
        match message["method"].as_str().unwrap_or_default() {
            "Page.loadEventFired" => {
                self.noise.loaded = true;
                self.ready = Some(Instant::now());
            }
            // Ein offenes Dialogfenster hielte die Seite an.
            "Page.javascriptDialogOpening" => {
                self.send("Page.handleJavaScriptDialog", json!({"accept": true}))?;
            }
            "Runtime.exceptionThrown" => {
                self.error(describe(&params["exceptionDetails"]));
            }
            "Runtime.consoleAPICalled" if params["type"] == "error" => {
                let parts: Vec<String> = params["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| match &a["value"] {
                        Value::Null => text(&a["description"]),
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect();
                self.error(parts.join(" "));
            }
            // Verweigerte Module und Verstöße gegen Regeln der Seite. Fehlende
            // Dateien meldet schon das Netz.
            "Log.entryAdded"
                if params["entry"]["level"] == "error"
                    && params["entry"]["source"] != "network" =>
            {
                self.error(text(&params["entry"]["text"]));
            }
            "Network.responseReceived" => {
                let url = text(&params["response"]["url"]);
                let status = params["response"]["status"].as_u64().unwrap_or_default();
                let kind = params["type"].as_str().unwrap_or_default();
                if kind == "Document" && self.noise.status.is_none() {
                    self.noise.status = Some(status);
                }
                if let Some(path) = crate::url::strip_origin(&url, &self.origin)
                    && status >= 400
                    && path != "/favicon.ico"
                {
                    // Eine abgelehnte Abfrage kann gewollt sein („nicht
                    // angemeldet“), eine fehlende Datei nie.
                    let file = matches!(
                        kind,
                        "Script" | "Stylesheet" | "Image" | "Font" | "Media" | "Manifest"
                    );
                    if file {
                        add(&mut self.noise.missing, format!("{status} {path}"));
                    } else if status >= 500 {
                        self.error(format!("{status} {path}"));
                    }
                }
            }
            "Fetch.requestPaused" => {
                let id = &params["requestId"];
                let method = params["request"]["method"].as_str().unwrap_or_default();
                if matches!(method, "GET" | "HEAD" | "OPTIONS") {
                    self.send("Fetch.continueRequest", json!({"requestId": id}))?;
                } else {
                    // Zählpixel und Ähnliches ändern nichts daran, ob etwas klappt.
                    self.noise.held |= params["resourceType"] != "Ping";
                    self.send(
                        "Fetch.failRequest",
                        json!({"requestId": id, "errorReason": "BlockedByClient"}),
                    )?;
                }
            }
            "Runtime.bindingCalled" => self.noise.held = true,
            "Network.requestWillBeSent" if self.manners.is_some() => {
                self.asked
                    .insert(text(&params["requestId"]), text(&params["request"]["url"]));
            }
            "Network.loadingFailed" => {
                let url = self
                    .asked
                    .remove(params["requestId"].as_str().unwrap_or_default());
                let why = params["errorText"].as_str().unwrap_or_default();
                self.noise.cut |= url.is_some_and(|url| disturbed(&url, why));
            }
            _ => {}
        }
        Ok(())
    }

    fn error(&mut self, text: String) {
        add(&mut self.noise.errors, text.chars().take(600).collect());
    }
}

fn add(list: &mut Vec<String>, text: String) {
    if list.len() < MAX_NOISE && !text.trim().is_empty() && !list.contains(&text) {
        list.push(text);
    }
}

/// Liegt es am Netz? Ein Verweis auf den eigenen Rechner ist dagegen ein Fehler
/// der Seite, den jeder Besucher hat.
fn disturbed(url: &str, why: &str) -> bool {
    let host = origin(url);
    let host = host.split("://").nth(1).unwrap_or_default();
    let here = ["localhost", "127.0.0.1", "[::1]", "0.0.0.0"]
        .iter()
        .any(|name| host == *name || host.starts_with(&format!("{name}:")));
    !here
        && [
            "ERR_CONNECTION_",
            "ERR_NAME_",
            "ERR_NETWORK_",
            "ERR_INTERNET_",
            "ERR_ADDRESS_",
            "ERR_TIMED_OUT",
            "ERR_DNS_",
            "ERR_PROXY_",
            "ERR_TUNNEL_",
            "ERR_SSL_",
            "ERR_CERT_",
            "ERR_SOCKET_",
            "ERR_EMPTY_RESPONSE",
            "ERR_HTTP2_",
            "ERR_QUIC_",
        ]
        .iter()
        .any(|kind| why.contains(kind))
}

fn percent_encode(text: &str, upper: bool) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ if upper => format!("%{b:02X}"),
            _ => format!("%{b:02x}"),
        })
        .collect()
}

/// So steht ein Text in einer Adresse (Großbuchstaben-Hex).
pub(super) fn url_encoded(text: &str) -> String {
    percent_encode(text, true)
}

/// So steht ein Text in einer Adresse (Kleinbuchstaben-Hex).
pub(super) fn url_encoded_lower(text: &str) -> String {
    percent_encode(text, false)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn describe(details: &Value) -> String {
    let what = details["exception"]["description"]
        .as_str()
        .or_else(|| details["exception"]["value"].as_str())
        .or_else(|| details["text"].as_str())
        .unwrap_or("Fehler");
    match details["url"].as_str().filter(|u| !u.is_empty()) {
        Some(url) if !what.contains(url) => format!(
            "{what} ({url}:{})",
            details["lineNumber"].as_u64().unwrap_or_default() + 1
        ),
        _ => what.to_string(),
    }
}

/// `http://localhost:1234` aus einer Adresse.
fn origin(url: &str) -> String {
    let start = url.find("://").map_or(0, |i| i + 3);
    let end = url[start..].find('/').map_or(url.len(), |i| start + i);
    url[..end].to_string()
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub mobile: bool,
}

/// Der Browser nennt seine Adresse in der Fehlerausgabe.
fn await_address(
    stderr: impl io::Read + Send + 'static,
    cancel: &AtomicBool,
) -> Result<String, Broken> {
    let (tell, hear) = channel();
    std::thread::spawn(move || {
        // Bis zum Ende lesen, sonst hält eine volle Leitung den Browser an.
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = tell.send(line);
        }
    });
    let started = Instant::now();
    let mut last = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Broken::Cancelled);
        }
        match hear.recv_timeout(TICK) {
            Ok(line) => {
                if let Some(url) = line.trim().strip_prefix("DevTools listening on ") {
                    return Ok(url.to_string());
                }
                if !line.trim().is_empty() {
                    last = line.chars().take(300).collect();
                }
            }
            Err(RecvTimeoutError::Timeout) if started.elapsed() < START_LIMIT => {}
            Err(_) => {
                return Err(Broken::Lost(format!("Der Browser startet nicht. {last}")));
            }
        }
    }
}

fn connect(url: String) -> Result<WebSocket<Steady>, Broken> {
    let address = url
        .strip_prefix("ws://")
        .and_then(|rest| rest.split('/').next())
        .ok_or_else(|| lost("unerwartete Adresse"))?;
    let stream = TcpStream::connect(address).map_err(lost)?;
    stream.set_nodelay(true).map_err(lost)?;
    stream.set_read_timeout(Some(CALL_LIMIT)).map_err(lost)?;
    let (socket, _) = tungstenite::client(&url, Steady(stream)).map_err(lost)?;
    // Ab jetzt nur kurz warten, damit Anhalten sofort wirkt.
    socket
        .get_ref()
        .0
        .set_read_timeout(Some(TICK))
        .map_err(lost)?;
    Ok(socket)
}

/// Leitung zum Browser, die ein Signal übersteht. Endet nebenan ein Programm, bricht
/// das System einen wartenden Aufruf ab. Das ist kein Fehler, nur ein neuer Versuch.
struct Steady<S = TcpStream>(S);

fn steady<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match work() {
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            done => return done,
        }
    }
}

impl<S: io::Read> io::Read for Steady<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        steady(|| self.0.read(buf))
    }
}

impl<S: io::Write> io::Write for Steady<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        steady(|| self.0.write(buf))
    }

    fn flush(&mut self) -> io::Result<()> {
        steady(|| self.0.flush())
    }
}

/// Ob beim Lesen nur die kurze Wartezeit um ist. Windows meldet das gelegentlich
/// als „Vorgang läuft noch“ (ERROR_IO_PENDING) statt als Zeitüberschreitung.
fn nothing_yet(err: &io::Error) -> bool {
    const IO_PENDING: i32 = 997;
    matches!(
        err.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ) || (cfg!(windows) && err.raw_os_error() == Some(IO_PENDING))
}

fn key_of(key: &str) -> (String, String, u32, String) {
    let named = |name: &str, number, typed: &str| {
        (
            name.to_string(),
            name.to_string(),
            number,
            typed.to_string(),
        )
    };
    match key {
        "Enter" => named("Enter", 13, "\r"),
        "Tab" => named("Tab", 9, ""),
        "Escape" | "Esc" => named("Escape", 27, ""),
        "Backspace" => named("Backspace", 8, ""),
        "Delete" => named("Delete", 46, ""),
        "ArrowLeft" => named("ArrowLeft", 37, ""),
        "ArrowUp" => named("ArrowUp", 38, ""),
        "ArrowRight" => named("ArrowRight", 39, ""),
        "ArrowDown" => named("ArrowDown", 40, ""),
        "Home" => named("Home", 36, ""),
        "End" => named("End", 35, ""),
        "PageUp" => named("PageUp", 33, ""),
        "PageDown" => named("PageDown", 34, ""),
        "Space" | " " => (" ".into(), "Space".into(), 32, " ".into()),
        other => {
            let first = other.chars().next().unwrap_or_default();
            let upper = first.to_ascii_uppercase();
            let code = if upper.is_ascii_alphabetic() {
                format!("Key{upper}")
            } else if upper.is_ascii_digit() {
                format!("Digit{upper}")
            } else {
                String::new()
            };
            (first.to_string(), code, upper as u32, first.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stoerung_im_netz_oder_fehler_der_seite() {
        let dns = "net::ERR_NAME_NOT_RESOLVED";
        let refused = "net::ERR_CONNECTION_REFUSED";
        assert!(disturbed("https://cdn.example.org/a.js", dns));
        assert!(disturbed("https://a.de/x", refused));
        // Jeder Besucher hat diesen Fehler, ein Zurück hilft.
        assert!(!disturbed("http://localhost:3000/api", refused));
        assert!(!disturbed("http://127.0.0.1/api", refused));
        assert!(!disturbed("https://a.de/x", "net::ERR_BLOCKED_BY_CLIENT"));
        assert!(!disturbed("https://a.de/x", "net::ERR_ABORTED"));
    }

    #[test]
    fn liest_adressen_und_tasten() {
        assert_eq!(origin("http://localhost:80/a/b"), "http://localhost:80");
        assert_eq!(origin("http://localhost:80"), "http://localhost:80");
        assert_eq!(key_of("Enter").3, "\r");
        assert_eq!(key_of("a").1, "KeyA");
        assert_eq!(key_of("7").1, "Digit7");
        assert_eq!(key_of("Space").0, " ");
    }

    #[test]
    fn findet_die_adresse_oder_nennt_die_letzte_meldung() {
        let go = AtomicBool::new(false);
        let text = "Warnung\nDevTools listening on ws://127.0.0.1:5/x\n";
        assert_eq!(
            await_address(text.as_bytes(), &go).unwrap(),
            "ws://127.0.0.1:5/x"
        );
        let Err(Broken::Lost(why)) = await_address("No usable sandbox!\n".as_bytes(), &go) else {
            panic!()
        };
        assert!(why.contains("No usable sandbox!"));
        assert!(connect("http://x".into()).is_err());
    }

    #[test]
    fn ein_signal_trennt_die_leitung_nicht() {
        struct Shaken(u8);
        impl io::Read for Shaken {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0 += 1;
                if self.0 < 3 {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                buf[0] = b'x';
                Ok(1)
            }
        }
        let mut buf = [0];
        assert_eq!(io::Read::read(&mut Steady(Shaken(0)), &mut buf).unwrap(), 1);
        assert_eq!(buf, *b"x");
    }

    #[test]
    fn abgelaufene_wartezeit_ist_kein_abbruch() {
        assert!(nothing_yet(&io::ErrorKind::TimedOut.into()));
        assert!(nothing_yet(&io::ErrorKind::WouldBlock.into()));
        assert!(!nothing_yet(&io::ErrorKind::ConnectionReset.into()));
        assert_eq!(
            nothing_yet(&io::Error::from_raw_os_error(997)),
            cfg!(windows)
        );
    }

    #[test]
    fn beschreibt_fehler_mit_ort() {
        let details = json!({"text":"Uncaught","url":"http://l/a.js","lineNumber":4,
            "exception":{"description":"TypeError: x"}});
        assert_eq!(describe(&details), "TypeError: x (http://l/a.js:5)");
        let mut list = vec![];
        for _ in 0..3 {
            add(&mut list, "gleich".into());
        }
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn kodiert_schluessel_mit_gross_und_kleinbuchstaben_hex() {
        assert_eq!(url_encoded("Ab+Cd/="), "Ab%2BCd%2F%3D");
        assert_eq!(url_encoded_lower("Ab+Cd/="), "Ab%2bCd%2f%3d");
    }
}
