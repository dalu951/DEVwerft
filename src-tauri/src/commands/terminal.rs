//! Eingebautes Terminal, Projektaufgaben und Dev-Server-Vorschau (ADR-0020).
//! Terminals laufen weiter, wenn man die Ansicht oder das Projekt wechselt;
//! die Oberfläche hängt sich mit `terminal_attach` wieder an.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::browse;
use devwerft_core::terminal::{
    PortWatcher, Script, Scrollback, Spawn, Terminal, Utf8Decoder, detect, find, is_local_url,
};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

/// So viel Ausgabe bleibt je Terminal für das Wiederanhängen erhalten.
const SCROLLBACK: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum TerminalEvent {
    Output { data: String },
    Url { url: String },
    Exited { code: i32 },
}

#[derive(Debug, Clone, Serialize)]
pub struct TerminalInfo {
    pub id: u64,
    pub title: String,
    /// ID der Aufgabe (z. B. `npm:dev`), leer bei einer freien Shell.
    pub script: Option<String>,
    pub command: Option<String>,
    pub dev_server: bool,
    pub running: bool,
    pub exit_code: Option<i32>,
    /// Vom Benutzer angehalten, nicht von selbst beendet.
    pub stopped: bool,
    pub url: Option<String>,
}

struct Shared {
    scrollback: Scrollback,
    channel: Option<Channel<TerminalEvent>>,
    url: Option<String>,
}

struct Entry {
    project: PathBuf,
    title: String,
    script: Option<Script>,
    terminal: Terminal,
    shared: Arc<Mutex<Shared>>,
    stopped: bool,
}

impl Entry {
    fn info(&self, id: u64) -> TerminalInfo {
        let url = self.shared.lock().ok().and_then(|s| s.url.clone());
        TerminalInfo {
            id,
            title: self.title.clone(),
            script: self.script.as_ref().map(|s| s.id.clone()),
            command: self.script.as_ref().map(|s| s.command.clone()),
            dev_server: self.script.as_ref().is_some_and(|s| s.dev_server),
            running: self.terminal.is_running(),
            exit_code: self.terminal.exit_code(),
            stopped: self.stopped,
            url,
        }
    }
}

#[derive(Default)]
struct Lifecycle {
    stopping: HashSet<u64>,
    closing: HashSet<u64>,
}

#[derive(Default)]
pub struct Terminals {
    next: AtomicU64,
    open: Mutex<BTreeMap<u64, Entry>>,
    lifecycle: Mutex<Lifecycle>,
    /// Terminals aus der letzten Sitzung, die noch nicht wieder geöffnet oder
    /// verworfen wurden. `None`, solange die Datei noch nicht gelesen ist.
    restorable: Mutex<Option<Vec<SavedTerminal>>>,
}

impl Terminals {
    /// Adresse des laufenden Produkts, falls es gestartet ist.
    pub fn product(&self, project: &Path) -> Option<String> {
        let open = self.open.lock().ok()?;
        open.iter()
            .filter(|(_, e)| e.project == project)
            .map(|(id, e)| e.info(*id))
            .find(|info| info.dev_server && info.running && info.url.is_some())?
            .url
    }

    fn with<T>(&self, id: u64, f: impl FnOnce(&Entry) -> Result<T, String>) -> Result<T, String> {
        let open = self.open.lock().map_err(|e| e.to_string())?;
        let entry = open.get(&id).ok_or("Dieses Terminal gibt es nicht mehr.")?;
        f(entry)
    }
}

fn send(shared: &Mutex<Shared>, event: TerminalEvent) {
    if let Ok(mut s) = shared.lock() {
        if let TerminalEvent::Output { data } = &event {
            s.scrollback.push(data);
        }
        if let TerminalEvent::Url { url } = &event {
            s.url = Some(url.clone());
        }
        if let Some(channel) = &s.channel
            && channel.send(event).is_err()
        {
            // Die Ansicht ist weg; die Ausgabe sammelt sich weiter im Puffer.
            s.channel = None;
        }
    }
}

/// Erkannte Aufgaben im Projekt.
#[tauri::command]
pub async fn terminal_scripts(repo: PathBuf) -> Result<Vec<Script>, String> {
    super::blocking(move || Ok::<_, String>(detect(&repo))).await
}

/// Offene Terminals eines Projekts.
#[tauri::command]
pub fn terminal_list(
    repo: PathBuf,
    terminals: State<'_, Terminals>,
) -> Result<Vec<TerminalInfo>, String> {
    let open = terminals.open.lock().map_err(|e| e.to_string())?;
    Ok(open
        .iter()
        .filter(|(_, e)| e.project == repo)
        .map(|(id, e)| e.info(*id))
        .collect())
}

/// Öffnet eine Shell oder startet eine erkannte Aufgabe.
///
/// Nicht im Hauptfaden, denn der Schlüsselbund kann auf das Entsperren warten.
#[tauri::command(async)]
pub fn terminal_open(
    app: AppHandle,
    repo: PathBuf,
    script: Option<String>,
    cols: u16,
    rows: u16,
    on_event: Channel<TerminalEvent>,
    terminals: State<'_, Terminals>,
) -> Result<TerminalInfo, String> {
    let script = match script {
        Some(id) => Some(find(&repo, &id).ok_or("Diese Aufgabe gibt es im Projekt nicht mehr.")?),
        None => None,
    };
    // Zugangsschlüssel bekommt nur das laufende Produkt, keine Shell und keine
    // andere Aufgabe (ADR-0129).
    let env = match &script {
        Some(s) if s.dev_server => super::keys::env(&app, &repo)?,
        _ => Vec::new(),
    };
    let id = terminals.next.fetch_add(1, Ordering::Relaxed) + 1;
    let title = match &script {
        Some(s) => s.name.clone(),
        None => {
            let open = terminals.open.lock().map_err(|e| e.to_string())?;
            let shells = open
                .values()
                .filter(|e| e.project == repo && e.script.is_none())
                .count();
            format!("Terminal {}", shells + 1)
        }
    };
    let spec = Spawn {
        env,
        program: script.as_ref().map(|s| s.program.clone()),
        args: script.as_ref().map(|s| s.args.clone()).unwrap_or_default(),
        cwd: repo.clone(),
        cols,
        rows,
    };
    let shared = Arc::new(Mutex::new(Shared {
        scrollback: Scrollback::new(SCROLLBACK),
        channel: Some(on_event),
        url: None,
    }));
    if let Some(s) = &script {
        // Wie in einer echten Shell steht der Befehl oben.
        send(
            &shared,
            TerminalEvent::Output {
                data: format!("\x1b[2m$ {}\x1b[0m\r\n", s.command),
            },
        );
    }
    let out = Arc::clone(&shared);
    let done = Arc::clone(&shared);
    let mut decoder = Utf8Decoder::new();
    let mut ports = PortWatcher::new();
    let terminal = Terminal::spawn(
        &spec,
        move |bytes| {
            let text = decoder.decode(bytes);
            let url = ports.feed(&text);
            send(&out, TerminalEvent::Output { data: text });
            if let Some(url) = url {
                send(&out, TerminalEvent::Url { url });
            }
        },
        move |code| {
            // Steht auch im Puffer, damit man es nach dem Wiederanhängen sieht.
            let note = if code == 0 {
                String::new()
            } else {
                format!(", Code {code}")
            };
            send(
                &done,
                TerminalEvent::Output {
                    data: format!("\r\n\x1b[2m[Prozess beendet{note}]\x1b[0m\r\n"),
                },
            );
            send(&done, TerminalEvent::Exited { code });
        },
    )
    .map_err(|err| match &script {
        Some(s) => format!(
            "„{}“ ließ sich nicht starten: {err}. Ist {} installiert?",
            s.command, s.program
        ),
        None => format!("Die Shell ließ sich nicht starten: {err}"),
    })?;
    let entry = Entry {
        project: repo,
        title,
        script,
        terminal,
        shared,
        stopped: false,
    };
    let info = entry.info(id);
    terminals
        .open
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id, entry);
    persist(&app, &terminals);
    Ok(info)
}

/// Hängt die Ansicht wieder an ein Terminal an und liefert die bisherige
/// Ausgabe.
#[tauri::command]
pub fn terminal_attach(
    id: u64,
    on_event: Channel<TerminalEvent>,
    terminals: State<'_, Terminals>,
) -> Result<String, String> {
    terminals.with(id, |entry| {
        let mut shared = entry.shared.lock().map_err(|e| e.to_string())?;
        shared.channel = Some(on_event);
        Ok(shared.scrollback.text().to_string())
    })
}

#[tauri::command]
pub fn terminal_write(
    id: u64,
    data: String,
    terminals: State<'_, Terminals>,
) -> Result<(), String> {
    terminals.with(id, |e| {
        e.terminal
            .write(data.as_bytes())
            .map_err(|err| err.to_string())
    })
}

#[tauri::command]
pub fn terminal_resize(
    id: u64,
    cols: u16,
    rows: u16,
    terminals: State<'_, Terminals>,
) -> Result<(), String> {
    terminals.with(id, |e| {
        e.terminal.resize(cols, rows).map_err(|err| err.to_string())
    })
}

/// Hält den Prozess an, das Terminal bleibt mit seiner Ausgabe offen.
#[tauri::command]
pub async fn terminal_stop(id: u64, terminals: State<'_, Terminals>) -> Result<(), String> {
    // Aus der Liste nehmen, damit das Warten auf das Ende nichts blockiert.
    let entry = {
        let mut open = terminals.open.lock().map_err(|e| e.to_string())?;
        let entry = open.remove(&id);
        if entry.is_some() {
            terminals
                .lifecycle
                .lock()
                .map_err(|e| e.to_string())?
                .stopping
                .insert(id);
        }
        entry
    };
    let Some(mut entry) = entry else {
        return Ok(());
    };
    let entry = super::blocking(move || {
        entry.stopped = entry.terminal.is_running();
        entry.terminal.stop();
        Ok::<_, String>(entry)
    })
    .await;
    let closed_meanwhile = {
        let mut open = terminals.open.lock().map_err(|e| e.to_string())?;
        let mut life = terminals.lifecycle.lock().map_err(|e| e.to_string())?;
        life.stopping.remove(&id);
        let closed = life.closing.remove(&id);
        if !closed && let Ok(e) = entry {
            open.insert(id, e);
            return Ok(());
        }
        closed
    };
    match entry {
        Ok(e) if closed_meanwhile => {
            super::blocking(move || {
                drop(e);
                Ok::<_, String>(())
            })
            .await?;
            Ok(())
        }
        Ok(_) => Ok(()),
        Err(err) => Err(err),
    }
}

/// Schließt ein Terminal und beendet seinen Prozess.
#[tauri::command]
pub async fn terminal_close(
    app: AppHandle,
    id: u64,
    terminals: State<'_, Terminals>,
) -> Result<(), String> {
    let entry = {
        let mut open = terminals.open.lock().map_err(|e| e.to_string())?;
        let entry = open.remove(&id);
        if entry.is_none() {
            let mut life = terminals.lifecycle.lock().map_err(|e| e.to_string())?;
            if life.stopping.contains(&id) {
                life.closing.insert(id);
            }
        }
        entry
    };
    if let Some(entry) = entry {
        persist(&app, &terminals);
        super::blocking(move || {
            drop(entry);
            Ok::<_, String>(())
        })
        .await?;
    }
    Ok(())
}

/// Öffnet die Vorschau im Standard-Browser, nur für Adressen auf diesem Rechner.
#[tauri::command]
pub async fn preview_open_browser(url: String) -> Result<(), String> {
    if !is_local_url(&url) {
        return Err("Nur lokale Adressen lassen sich öffnen.".into());
    }
    super::blocking(move || browse::link(&url)).await
}

/// Metadaten eines Terminals für den Neustart-Erhalt (ohne automatisches
/// Neuausführen des letzten Befehls).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct SavedTerminal {
    pub repo: String,
    pub title: String,
    pub script: Option<String>,
    pub command: Option<String>,
    pub dev_server: bool,
}

pub fn save_terminal_metadata(
    file: &std::path::Path,
    entries: &[SavedTerminal],
) -> Result<(), String> {
    let text = serde_json::to_string_pretty(entries).map_err(|e| e.to_string())?;
    devwerft_core::storage::write_atomic(file, text.as_bytes()).map_err(|e| e.to_string())
}

pub fn load_terminal_metadata(file: &std::path::Path) -> Result<Vec<SavedTerminal>, String> {
    devwerft_core::damaged::read(file).map_err(|e| e.to_string())
}

fn metadata_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("terminals.json"))
        .map_err(|e| e.to_string())
}

/// Noch offene Terminals der letzten Sitzung, beim ersten Zugriff gelesen.
fn with_restorable<T>(
    app: &AppHandle,
    terminals: &Terminals,
    f: impl FnOnce(&mut Vec<SavedTerminal>) -> T,
) -> Result<T, String> {
    let mut slot = terminals.restorable.lock().map_err(|e| e.to_string())?;
    if slot.is_none() {
        // Auch eine unlesbare Datei soll das Terminal nicht blockieren.
        *slot = Some(load_terminal_metadata(&metadata_file(app)?).unwrap_or_default());
    }
    Ok(f(slot.as_mut().expect("eben gesetzt")))
}

/// Was jetzt offen ist, plus was aus der letzten Sitzung noch ansteht.
fn snapshot(open: &BTreeMap<u64, Entry>, pending: &[SavedTerminal]) -> Vec<SavedTerminal> {
    let mut list = pending.to_vec();
    list.extend(open.values().map(|e| SavedTerminal {
        repo: e.project.to_string_lossy().into_owned(),
        title: e.title.clone(),
        script: e.script.as_ref().map(|s| s.id.clone()),
        command: e.script.as_ref().map(|s| s.command.clone()),
        dev_server: e.script.as_ref().is_some_and(|s| s.dev_server),
    }));
    list
}

/// Merkt sich die offenen Terminals für den nächsten Start. Nur Art und
/// Befehl, keine Ausgabe: die kann Geheimnisse enthalten.
fn persist(app: &AppHandle, terminals: &Terminals) {
    let Ok(pending) = with_restorable(app, terminals, |p| p.clone()) else {
        return;
    };
    let Ok(open) = terminals.open.lock() else {
        return;
    };
    let list = snapshot(&open, &pending);
    drop(open);
    if let Ok(file) = metadata_file(app) {
        let _ = save_terminal_metadata(&file, &list);
    }
}

/// Terminals dieses Projekts aus der letzten Sitzung, die man wieder öffnen kann.
#[tauri::command]
pub fn terminal_restorable(
    app: AppHandle,
    repo: PathBuf,
    terminals: State<'_, Terminals>,
) -> Result<Vec<SavedTerminal>, String> {
    let repo = repo.to_string_lossy().into_owned();
    with_restorable(&app, &terminals, |pending| {
        pending.iter().filter(|t| t.repo == repo).cloned().collect()
    })
}

/// Nimmt Einträge der letzten Sitzung aus der Liste: einen (`index` in der
/// Liste von `terminal_restorable`) oder alle des Projekts.
#[tauri::command]
pub fn terminal_forget_restorable(
    app: AppHandle,
    repo: PathBuf,
    index: Option<usize>,
    terminals: State<'_, Terminals>,
) -> Result<(), String> {
    let repo = repo.to_string_lossy().into_owned();
    with_restorable(&app, &terminals, |pending| forget(pending, &repo, index))?;
    persist(&app, &terminals);
    Ok(())
}

fn forget(pending: &mut Vec<SavedTerminal>, repo: &str, index: Option<usize>) {
    let mut seen = 0;
    pending.retain(|t| {
        if t.repo != repo {
            return true;
        }
        let keep = index.is_some_and(|i| i != seen);
        seen += 1;
        keep
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_metadaten_werden_atomar_gespeichert_und_geladen() {
        let dir = std::env::temp_dir().join(format!("devwerft-term-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("terminals.json");
        assert!(load_terminal_metadata(&file).unwrap().is_empty());
        let saved = vec![SavedTerminal {
            repo: "/proj".into(),
            title: "dev".into(),
            script: Some("npm:dev".into()),
            command: Some("npm run dev".into()),
            dev_server: true,
        }];
        save_terminal_metadata(&file, &saved).unwrap();
        assert_eq!(load_terminal_metadata(&file).unwrap(), saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn saved(repo: &str, title: &str) -> SavedTerminal {
        SavedTerminal {
            repo: repo.into(),
            title: title.into(),
            script: None,
            command: None,
            dev_server: false,
        }
    }

    #[test]
    fn vergessen_trifft_nur_das_projekt_und_den_eintrag() {
        let all = vec![
            saved("/a", "1"),
            saved("/b", "x"),
            saved("/a", "2"),
            saved("/a", "3"),
        ];
        let mut one = all.clone();
        forget(&mut one, "/a", Some(1));
        let titles: Vec<_> = one.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["1", "x", "3"]);
        let mut every = all.clone();
        forget(&mut every, "/a", None);
        assert_eq!(every, vec![saved("/b", "x")]);
        let mut none = all.clone();
        forget(&mut none, "/a", Some(9));
        assert_eq!(none, all);
    }

    #[test]
    fn schnappschuss_behaelt_ausstehende_vor_den_offenen() {
        let pending = vec![saved("/a", "alt")];
        let list = snapshot(&BTreeMap::new(), &pending);
        assert_eq!(list, pending);
    }
}
