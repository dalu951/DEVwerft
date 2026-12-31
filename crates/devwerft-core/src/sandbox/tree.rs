//! Ein gestartetes Programm samt allem, was es selbst gestartet hat. Anhalten
//! muss alle treffen, auch wer sich abgesetzt hat: Agenten starten Befehle in
//! eigenen Prozessgruppen, und Server laufen weiter, wenn ihr Starter endet
//! (ADR-0050).
//!
//! - Linux: eine Markierung in der Umgebung, die jeder Nachkomme erbt
//! - macOS: die Prozessliste, gelesen solange die Verwandtschaft besteht
//! - Windows: ein Job-Objekt; endet DEVwerft, endet auch der Job

use std::io;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::process::{InUse, in_use};

#[cfg(unix)]
pub(crate) use unix::Tree;
#[cfg(windows)]
pub(crate) use windows::Tree;

/// Startet `command` und behält alles im Blick, was daraus entsteht. Es endet
/// spätestens mit der App.
pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {
    Tree::spawn(command, true)
}

/// Für eigene Aufrufe wie `git`: Sie dürfen Helfer hinterlassen und beim
/// Beenden der App noch fertig werden.
pub(crate) fn spawn_own(command: &mut Command) -> io::Result<(Child, Tree)> {
    Tree::spawn(command, false)
}

/// Beendet alle Agenten, Prüfungen und Hooks. Für das Ende der App: Danach
/// könnte sie niemand mehr sehen oder anhalten.
pub fn stop_all() {
    ENDING.store(true, Ordering::SeqCst);
    Tree::kill_all();
}

static ENDING: AtomicBool = AtomicBool::new(false);

/// Endet die App gerade? Dann scheitert Arbeit nur, weil [`stop_all`] sie
/// beendet. Sie gilt weiter als laufend, und der nächste Start meldet sie als
/// unterbrochen (ADR-0099).
pub fn ending() -> bool {
    ENDING.load(Ordering::SeqCst)
}

/// So lange braucht Windows höchstens, um eine ganze Reihe von Programmen zu
/// beenden. Gemessen: 0,4 s vom ersten Agenten bis zur App.
const ALL_GONE: Duration = Duration::from_secs(2);

/// Wartet ab, ob die App selbst weiterläuft. Beendet jemand sie samt allem, was
/// sie gestartet hat (Task-Manager, Abmelden), trifft es ihre Programme oft
/// zuerst. Wer danach noch steht, darf deren Ende als Fehler festhalten. Sonst
/// gilt die Arbeit nach dem Neustart als gescheitert statt als unterbrochen.
pub fn outlast() {
    if !ending() {
        std::thread::sleep(ALL_GONE);
    }
}

#[cfg(unix)]
mod unix {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::{Child, Command, InUse, in_use, io};

    /// Name der Markierung. Der Wert ist je Start einmalig.
    #[cfg(target_os = "linux")]
    const MARK: &str = "DEVWERFT_RUN";
    /// Wer beim Beenden noch neue Prozesse startet, wird in der nächsten Runde
    /// erwischt.
    const ROUNDS: usize = 20;

    struct Process {
        pid: i32,
        parent: i32,
        group: i32,
        marked: bool,
    }

    /// Läufe, die mit der App enden: Prozess und Markierung.
    static RUNNING: Mutex<Running> = Mutex::new(Running {
        runs: Vec::new(),
        closed: false,
    });

    struct Running {
        runs: Vec<(i32, String)>,
        /// Die App endet, es fängt nichts Neues mehr an.
        closed: bool,
    }

    pub(crate) struct Tree {
        /// Hält den Austausch der Werkzeuge auf (ADR-0118).
        busy: Mutex<Option<InUse>>,
        pid: i32,
        mark: String,
        /// Schon gesehene Nachkommen, für Systeme ohne Markierung.
        seen: Mutex<HashSet<i32>>,
    }

    impl Tree {
        pub(super) fn spawn(command: &mut Command, tied: bool) -> io::Result<(Child, Self)> {
            let busy = in_use();
            let mark = unique();
            #[cfg(target_os = "linux")]
            command.env(MARK, &mark);
            // Unter der Sperre, damit `kill_all` keinen Start übersieht.
            let mut running = running();
            if tied && running.closed {
                return Err(io::Error::other("DEVwerft wird gerade beendet."));
            }
            let child = command.spawn()?;
            let mut tree = Self::known(child.id() as i32, mark);
            tree.busy = Mutex::new(Some(busy));
            if tied {
                running.runs.push((tree.pid, tree.mark.clone()));
            }
            Ok((child, tree))
        }

        fn known(pid: i32, mark: String) -> Self {
            Self {
                busy: Mutex::default(),
                pid,
                mark,
                seen: Mutex::default(),
            }
        }

        pub(super) fn kill_all() {
            let runs = {
                let mut running = running();
                running.closed = true;
                std::mem::take(&mut running.runs)
            };
            for (pid, mark) in runs {
                Self::known(pid, mark).kill();
            }
        }

        /// Hält den Austausch der Werkzeuge nicht länger auf: Das Programm ist
        /// fertig, oder es nutzt keines davon und läuft vielleicht tagelang.
        pub(crate) fn release(&self) {
            self.busy.lock().unwrap_or_else(|e| e.into_inner()).take();
        }

        /// Merkt sich, wer gerade dazugehört. Ohne Markierung ist das nach dem
        /// Ende des ersten Prozesses nicht mehr zu sehen.
        pub(crate) fn remember(&self) {
            self.members();
        }

        /// Bittet um ein geordnetes Ende.
        pub(crate) fn ask(&self) {
            self.remember();
            signal(-self.pid, libc::SIGTERM);
        }

        /// Beendet alles, was noch läuft, ohne zu fragen.
        pub(crate) fn kill(&self) {
            // Zuerst merken: Danach ist nicht mehr zu sehen, wer dazugehört.
            let mut members = self.members();
            signal(-self.pid, libc::SIGKILL);
            for _ in 0..ROUNDS {
                if members.is_empty() {
                    return;
                }
                for pid in members {
                    signal(pid, libc::SIGKILL);
                }
                std::thread::sleep(Duration::from_millis(5));
                members = self.members();
            }
        }

        /// Ob nichts mehr davon läuft.
        pub(crate) fn is_empty(&self) -> bool {
            self.members().is_empty()
        }

        fn members(&self) -> Vec<i32> {
            let all = processes(&self.mark);
            let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            if cfg!(target_os = "linux") {
                // Die Markierung genügt; Nummern können neu vergeben sein.
                seen.clear();
            }
            seen.retain(|pid| all.iter().any(|p| p.pid == *pid));
            let mut found: HashSet<i32> = all
                .iter()
                .filter(|p| p.marked || p.group == self.pid || p.pid == self.pid)
                .map(|p| p.pid)
                .chain(seen.iter().copied())
                .collect();
            loop {
                let before = found.len();
                found.extend(
                    all.iter()
                        .filter(|p| found.contains(&p.parent))
                        .map(|p| p.pid)
                        .collect::<Vec<_>>(),
                );
                if found.len() == before {
                    break;
                }
            }
            seen.clone_from(&found);
            found.into_iter().collect()
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            running().runs.retain(|(_, mark)| *mark != self.mark);
        }
    }

    fn running() -> std::sync::MutexGuard<'static, Running> {
        RUNNING.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn unique() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        format!(
            "{}-{}-{}",
            std::process::id(),
            now.as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// `target` negativ: die ganze Prozessgruppe.
    fn signal(target: i32, signal: i32) {
        // 0 und -1 träfen die eigene Gruppe oder alle Prozesse des Nutzers.
        if target.unsigned_abs() > 1 {
            // SAFETY: `kill` sendet nur ein Signal.
            unsafe { libc::kill(target, signal) };
        }
    }

    /// Laufende Prozesse. Beendete, die nur noch abgeholt werden müssen, zählen
    /// nicht.
    #[cfg(target_os = "linux")]
    fn processes(mark: &str) -> Vec<Process> {
        let wanted = format!("{MARK}={mark}");
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let pid: i32 = entry.file_name().to_str()?.parse().ok()?;
                let dir = entry.path();
                let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
                let (state, parent, group) = parse_stat(&stat)?;
                if matches!(state, 'Z' | 'X') {
                    return None;
                }
                let marked = std::fs::read(dir.join("environ"))
                    .is_ok_and(|env| env.split(|b| *b == 0).any(|v| v == wanted.as_bytes()));
                Some(Process {
                    pid,
                    parent,
                    group,
                    marked,
                })
            })
            .collect()
    }

    /// Zustand, Elternprozess und Gruppe. Der Name davor darf Leerzeichen und
    /// Klammern enthalten.
    #[cfg(any(target_os = "linux", test))]
    pub(super) fn parse_stat(stat: &str) -> Option<(char, i32, i32)> {
        let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
        Some((
            fields.next()?.chars().next()?,
            fields.next()?.parse().ok()?,
            fields.next()?.parse().ok()?,
        ))
    }

    #[cfg(not(target_os = "linux"))]
    fn processes(_mark: &str) -> Vec<Process> {
        let Ok(out) = Command::new("ps")
            .args(["-axo", "pid=,ppid=,pgid=,stat="])
            .output()
        else {
            return Vec::new();
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let mut number = || fields.next()?.parse::<i32>().ok();
                let (pid, parent, group) = (number()?, number()?, number()?);
                (!fields.next()?.starts_with('Z')).then_some(Process {
                    pid,
                    parent,
                    group,
                    marked: false,
                })
            })
            .collect()
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::Stdio;
    use std::sync::Mutex;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    use super::{Child, Command, InUse, in_use, io};

    pub(crate) struct Tree {
        /// Hält den Austausch der Werkzeuge auf (ADR-0118).
        busy: Mutex<Option<InUse>>,
        pid: u32,
        /// Fehlt nur, wenn Windows den Job ablehnt. Dann bleibt `taskkill`.
        job: Option<OwnedHandle>,
    }

    impl Tree {
        pub(super) fn spawn(command: &mut Command, tied: bool) -> io::Result<(Child, Self)> {
            let busy = in_use();
            let child = command.spawn()?;
            let tree = Self {
                busy: Mutex::new(Some(busy)),
                pid: child.id(),
                job: job_for(&child, tied),
            };
            Ok((child, tree))
        }

        /// Hält den Austausch der Werkzeuge nicht länger auf: Das Programm ist
        /// fertig, oder es nutzt keines davon und läuft vielleicht tagelang.
        pub(crate) fn release(&self) {
            self.busy.lock().unwrap_or_else(|e| e.into_inner()).take();
        }

        /// Der Job behält alle im Blick.
        pub(crate) fn remember(&self) {}

        /// Ein geordnetes Ende kennt Windows für Programme ohne Fenster nicht.
        pub(crate) fn ask(&self) {
            self.kill();
        }

        pub(crate) fn kill(&self) {
            // Trifft auch Kinder, die schneller waren als die Zuordnung zum Job.
            super::kill_tree(self.pid);
            if let Some(job) = &self.job {
                // SAFETY: Der Job gehört diesem Objekt und ist noch offen.
                unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
            }
        }

        /// Schließt Windows beim Ende der App die Jobs, enden ihre Prozesse.
        pub(super) fn kill_all() {}

        /// Hier räumt niemand geordnet auf, es gibt nichts abzuwarten.
        pub(crate) fn is_empty(&self) -> bool {
            true
        }
    }

    fn job_for(child: &Child, tied: bool) -> Option<OwnedHandle> {
        // SAFETY: Ohne Namen und Rechte entsteht ein neuer, eigener Job. Der
        // zurückgegebene Griff gehört nur uns.
        let job = unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return None;
            }
            OwnedHandle::from_raw_handle(raw)
        };
        // SAFETY: Beide Griffe sind offen.
        let assigned = (!tied || end_with_handle(&job))
            && unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) != 0 };
        assigned.then_some(job)
    }

    fn end_with_handle(job: &OwnedHandle) -> bool {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `info` passt in Art und Größe zur angegebenen Klasse.
        unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of_val(&info) as u32,
            ) != 0
        }
    }

    pub(super) fn taskkill(pid: u32) {
        let _ = crate::process::command("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Beendet einen Prozess, den die App nicht über [`spawn`] gestartet hat, samt
/// seinen Kindern.
#[cfg(windows)]
pub(crate) fn kill_tree(pid: u32) {
    windows::taskkill(pid);
}

#[cfg(all(test, unix))]
mod tests {
    use super::unix::parse_stat;

    #[test]
    fn liest_prozesse_mit_klammern_im_namen() {
        let stat = "4242 (tmux: (server) x) S 17 4240 4240 0 -1";
        assert_eq!(parse_stat(stat), Some(('S', 17, 4240)));
        assert_eq!(parse_stat("kaputt"), None);
    }
}
