//! Linux: Der Agent bekommt ein eigenes, leeres Netz. Verbindungen im eigenen
//! Netz (Testserver) gehen, nach draußen führt nichts. Der Filter lauscht
//! deshalb mitten in diesem Netz: Ein kurzlebiger Helfer tritt ein, öffnet die
//! Anschlüsse und gibt sie an die App zurück. Der Agent startet erst danach.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::TcpListener;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};

use super::proxy::Way;

/// Anschluss des Filters im Netz des Agenten. Dort ist sonst nichts belegt.
pub(in crate::sandbox) const FILTER_PORT: u16 = 53_128;
/// Mehr Anschlüsse braucht kein Lauf: Filter und Modell.
const MAX_PORTS: usize = 8;
/// Höchstgröße der Startmeldung von bubblewrap.
const MAX_INFO: usize = 4096;
/// `ioctl`, das zu einem Netz das zuständige Benutzer-Namensgebiet liefert.
const NS_GET_USERNS: libc::c_ulong = 0xb701;

/// Hält die rohen Deskriptornummern für `pre_exec` ohne Sperre bereit und gibt
/// die eigenen Enden frei, sobald `Command` wegfällt (falls noch offen).
struct Theirs {
    fds: [RawFd; 3],
    owned: Arc<Mutex<Option<[OwnedFd; 3]>>>,
}

impl Theirs {
    fn fds(&self) -> [RawFd; 3] {
        self.fds
    }
}

impl Drop for Theirs {
    fn drop(&mut self) {
        let _ = self.owned.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Verbindungen zwischen App und bubblewrap für einen Start.
pub(in crate::sandbox) struct Link {
    info: OwnedFd,
    go: OwnedFd,
    alive: OwnedFd,
    /// Enden, die bubblewrap erbt.
    theirs: [OwnedFd; 3],
}

impl Link {
    pub fn new() -> io::Result<Self> {
        let (info, info_out) = pipe()?;
        let (go_in, go) = pipe()?;
        let (alive, alive_out) = pipe()?;
        Ok(Self {
            info,
            go,
            alive,
            theirs: [info_out, go_in, alive_out],
        })
    }

    /// Argumente für bubblewrap, vor allen anderen.
    pub fn arguments(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["--unshare-net".into()];
        for (name, fd) in ["--info-fd", "--block-fd", "--sync-fd"]
            .iter()
            .zip(&self.theirs)
        {
            args.push(name.into());
            args.push(fd.as_raw_fd().to_string().into());
        }
        args
    }

    /// Wartet im Hintergrund auf den Start von `command` und bedient danach die
    /// Anschlüsse, bis er endet.
    pub fn serve(self, command: &mut Command, ports: Vec<(u16, Way)>) -> io::Result<()> {
        if ports.len() > MAX_PORTS {
            return Err(io::Error::other("Zu viele Anschlüsse für einen Lauf."));
        }
        let fds = [
            self.theirs[0].as_raw_fd(),
            self.theirs[1].as_raw_fd(),
            self.theirs[2].as_raw_fd(),
        ];
        let shared = Arc::new(Mutex::new(Some(self.theirs)));
        let theirs = Theirs {
            fds,
            owned: Arc::clone(&shared),
        };
        // SAFETY: Zwischen fork und exec nur ein Systemaufruf je Anschluss,
        // ohne Sperren. `theirs.fds()` zwingt Rust-Edition 2024 dazu, das ganze
        // `Theirs` in die Closure zu verschieben, sodass die Enden bis `command`
        // wegfällt oder der Hintergrund-Faden `child-pid` gelesen hat offen bleiben.
        unsafe {
            command.pre_exec(move || {
                for fd in theirs.fds() {
                    if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
        let (info, go, alive) = (self.info, self.go, self.alive);
        std::thread::spawn(move || {
            // Kein Start: Das andere Ende schließt sich, ohne dass etwas kommt.
            let Some(pid) = child_pid(info) else { return };
            // bubblewrap hat alle drei Enden geerbt; unsere Kopie sofort schließen,
            // damit `alive` wirklich erst beim Ende von bubblewrap schließt.
            let _ = shared.lock().unwrap_or_else(|e| e.into_inner()).take();
            let wanted: Vec<u16> = ports.iter().map(|(port, _)| *port).collect();
            match listeners(pid, &wanted) {
                Ok(listeners) => {
                    let _ = std::fs::File::from(go).write_all(b"1");
                    let ways = ports.into_iter().map(|(_, way)| way);
                    accept(listeners.into_iter().zip(ways).collect(), &alive);
                }
                Err(err) => {
                    crate::diagnostics::fault("Der Netzfilter für einen Agenten fehlt", err);
                    if can_kill(pid) {
                        // Ohne Filter hätte der Agent gar kein Netz und liefe ins
                        // Leere. SAFETY: bubblewrap wartet noch auf uns, die Nummer
                        // gehört also sicher ihm.
                        unsafe { libc::kill(pid, libc::SIGKILL) };
                    }
                }
            }
        });
        Ok(())
    }
}

fn can_kill(pid: i32) -> bool {
    pid > 1
}

fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: Bei Erfolg sind beide neu und gehören uns.
    unsafe {
        check(libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC))?;
        Ok((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])))
    }
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(result)
}

/// bubblewrap meldet `{ "child-pid": 123 … }`.
fn child_pid(info: OwnedFd) -> Option<i32> {
    let mut from = std::fs::File::from(info);
    let mut text = Vec::new();
    let mut byte = [0u8];
    while text.len() < MAX_INFO && from.read(&mut byte).ok()? == 1 {
        text.push(byte[0]);
        if byte[0] == b'}' {
            let info: serde_json::Value = serde_json::from_slice(&text).ok()?;
            return i32::try_from(info.get("child-pid")?.as_i64()?)
                .ok()
                .filter(|&pid| pid > 0);
        }
    }
    None
}

fn wait_error(status: libc::c_int) -> io::Error {
    if libc::WIFEXITED(status) {
        let code = libc::WEXITSTATUS(status);
        if code != 0 {
            return io::Error::from_raw_os_error(code);
        }
    }
    if libc::WIFSIGNALED(status) {
        return io::Error::other(format!(
            "Der Netz-Helfer wurde durch Signal {} beendet.",
            libc::WTERMSIG(status)
        ));
    }
    io::Error::other("Der Netz-Helfer hat keinen Anschluss übergeben.")
}

fn cmsg_payload_len(cmsg_len: usize, header_len: usize) -> Option<usize> {
    cmsg_len.checked_sub(header_len)
}

/// Öffnet `ports` im Netz von `pid`.
fn listeners(pid: i32, ports: &[u16]) -> io::Result<Vec<TcpListener>> {
    let net: OwnedFd = std::fs::File::open(format!("/proc/{pid}/ns/net"))?.into();
    let mut pair = [0; 2];
    // SAFETY: Alle Griffe sind geprüft und gehören danach uns.
    let (user, ours, theirs) = unsafe {
        let user = OwnedFd::from_raw_fd(check(libc::ioctl(net.as_raw_fd(), NS_GET_USERNS))?);
        check(libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
            0,
            pair.as_mut_ptr(),
        ))?;
        (
            user,
            OwnedFd::from_raw_fd(pair[0]),
            OwnedFd::from_raw_fd(pair[1]),
        )
    };
    // Ein Faden dieses Prozesses darf das Benutzer-Namensgebiet nicht wechseln,
    // ein neuer Prozess schon.
    // SAFETY: Der Helfer macht nur Systemaufrufe auf schon angelegte Daten und
    // endet mit `_exit`.
    let helper = unsafe {
        let helper = check(libc::fork())?;
        if helper == 0 {
            libc::_exit(open_there(&net, &user, theirs.as_raw_fd(), ports));
        }
        helper
    };
    drop(theirs);
    let got = receive(ours.as_raw_fd(), ports.len());
    let mut status = 0;
    // SAFETY: Eigenes Kind, das nur hier abgeholt wird.
    unsafe {
        while libc::waitpid(helper, &mut status, 0) == -1
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
    }
    let fds = got?;
    if fds.len() != ports.len() {
        return Err(wait_error(status));
    }
    Ok(fds.into_iter().map(TcpListener::from).collect())
}

/// Läuft im Helfer. Liefert 0 oder die Fehlernummer.
///
/// # Safety
/// Nur zwischen `fork` und `_exit`: keine Speicheranforderung, keine Sperren.
unsafe fn open_there(net: &OwnedFd, user: &OwnedFd, to: RawFd, ports: &[u16]) -> i32 {
    // SAFETY: Nur Systemaufrufe auf eigene, gültige Daten.
    unsafe {
        let errno = || *libc::__errno_location();
        // Läuft die App als root, gibt es kein eigenes Namensgebiet.
        if libc::setns(user.as_raw_fd(), libc::CLONE_NEWUSER) == -1 && errno() != libc::EINVAL {
            return errno();
        }
        if libc::setns(net.as_raw_fd(), libc::CLONE_NEWNET) == -1 {
            return errno();
        }
        let mut fds = [-1; MAX_PORTS];
        for (fd, port) in fds.iter_mut().zip(ports) {
            *fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0);
            if *fd == -1 {
                return errno();
            }
            let yes: libc::c_int = 1;
            let size = size_of::<libc::c_int>() as libc::socklen_t;
            // Die Adresse gibt es vielleicht noch nicht: bubblewrap richtet das
            // Netz gerade erst ein.
            for option in [
                (libc::IPPROTO_IP, libc::IP_FREEBIND),
                (libc::SOL_SOCKET, libc::SO_REUSEADDR),
            ] {
                libc::setsockopt(*fd, option.0, option.1, (&raw const yes).cast(), size);
            }
            let mut address: libc::sockaddr_in = std::mem::zeroed();
            address.sin_family = libc::AF_INET as libc::sa_family_t;
            address.sin_port = port.to_be();
            address.sin_addr.s_addr = u32::from_ne_bytes([127, 0, 0, 1]);
            let size = size_of::<libc::sockaddr_in>() as libc::socklen_t;
            if libc::bind(*fd, (&raw const address).cast(), size) == -1
                || libc::listen(*fd, 128) == -1
            {
                return errno();
            }
        }
        let mut space = [0u64; 16];
        let mut byte = 0u8;
        let mut part = libc::iovec {
            iov_base: (&raw mut byte).cast(),
            iov_len: 1,
        };
        let len = std::mem::size_of_val(&fds[..ports.len()]) as u32;
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = space.as_mut_ptr().cast();
        message.msg_controllen = libc::CMSG_SPACE(len) as _;
        let header = libc::CMSG_FIRSTHDR(&message);
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(len) as _;
        std::ptr::copy_nonoverlapping(
            fds.as_ptr().cast::<u8>(),
            libc::CMSG_DATA(header),
            len as usize,
        );
        if libc::sendmsg(to, &message, 0) == -1 {
            return errno();
        }
        0
    }
}

/// Nimmt höchstens `count` Griffe entgegen. Keine, wenn der Helfer scheiterte.
fn receive(from: RawFd, count: usize) -> io::Result<Vec<OwnedFd>> {
    let mut space = [0u64; 16];
    let mut byte = 0u8;
    let mut part = libc::iovec {
        iov_base: (&raw mut byte).cast(),
        iov_len: 1,
    };
    // SAFETY: Alle Puffer leben bis zum Ende, ihre Größen stimmen. Empfangene
    // Griffe sind neu und gehören uns.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = space.as_mut_ptr().cast();
        message.msg_controllen = std::mem::size_of_val(&space) as _;
        if libc::recvmsg(from, &mut message, libc::MSG_CMSG_CLOEXEC) == -1 {
            return Err(io::Error::last_os_error());
        }
        let header = libc::CMSG_FIRSTHDR(&message);
        if header.is_null() || (*header).cmsg_type != libc::SCM_RIGHTS {
            return Ok(Vec::new());
        }
        let Some(bytes) = cmsg_payload_len((*header).cmsg_len as usize, libc::CMSG_LEN(0) as usize)
        else {
            return Ok(Vec::new());
        };
        let got = (bytes / size_of::<RawFd>()).min(count);
        let data = libc::CMSG_DATA(header).cast::<RawFd>();
        Ok((0..got)
            .map(|i| OwnedFd::from_raw_fd(data.add(i).read_unaligned()))
            .collect())
    }
}

/// Nimmt Verbindungen an, bis bubblewrap und damit der Agent zu Ende ist.
fn accept(listeners: Vec<(TcpListener, Way)>, alive: &OwnedFd) {
    let open = Arc::default();
    let watch = |fd: RawFd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        let mut fds: Vec<libc::pollfd> = std::iter::once(alive.as_raw_fd())
            .chain(listeners.iter().map(|(l, _)| l.as_raw_fd()))
            .map(watch)
            .collect();
        // SAFETY: `fds` ist so lang wie angegeben.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if ready == -1 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if fds[0].revents != 0 {
            return;
        }
        for (slot, (listener, way)) in fds[1..].iter().zip(&listeners) {
            if slot.revents != 0
                && let Ok((client, _)) = listener.accept()
            {
                way.take(client, &open);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toetet_nur_gueltige_kindprozesse() {
        assert!(!can_kill(-1));
        assert!(!can_kill(0));
        assert!(!can_kill(1));
        assert!(can_kill(2));
        assert!(can_kill(12345));
    }

    #[test]
    fn child_pid_lehnt_ungueltige_nummern_und_riesige_meldungen_ab() {
        let read = |payload: &[u8]| {
            let (reader, writer) = pipe().unwrap();
            let mut file = std::fs::File::from(writer);
            file.write_all(payload).unwrap();
            drop(file);
            child_pid(reader)
        };
        assert_eq!(read(br#"{"child-pid": 42}"#), Some(42));
        assert_eq!(read(br#"{"child-pid": 0}"#), None);
        assert_eq!(read(br#"{"child-pid": -1}"#), None);
        assert_eq!(read(&vec![b' '; MAX_INFO + 10]), None);
    }

    #[test]
    fn wait_error_prueft_wifexited_und_wifsignaled() {
        let exited = wait_error(libc::EPERM << 8);
        assert_eq!(exited.raw_os_error(), Some(libc::EPERM));
        let zero = wait_error(0);
        assert_eq!(zero.raw_os_error(), None);
        let signaled = wait_error(libc::SIGKILL);
        assert!(signaled.to_string().contains("Signal"));
    }

    #[test]
    fn cmsg_payload_len_verhindert_unterlauf() {
        assert_eq!(cmsg_payload_len(12, 16), None);
        assert_eq!(cmsg_payload_len(16, 16), Some(0));
        assert_eq!(cmsg_payload_len(20, 16), Some(4));
    }

    #[test]
    fn theirs_schliesst_eigene_enden_beim_drop() {
        let link = Link::new().unwrap();
        let (info, go, alive) = (link.info, link.go, link.alive);
        let fds = [
            link.theirs[0].as_raw_fd(),
            link.theirs[1].as_raw_fd(),
            link.theirs[2].as_raw_fd(),
        ];
        let shared = Arc::new(Mutex::new(Some(link.theirs)));
        let guard = Theirs {
            fds,
            owned: Arc::clone(&shared),
        };
        drop(guard);
        assert!(shared.lock().unwrap().is_none());
        let mut buf = [0u8; 1];
        assert_eq!(std::fs::File::from(info).read(&mut buf).unwrap(), 0);
        drop((go, alive));
    }

    #[test]
    fn serve_haelt_deskriptoren_bis_zum_start_offen() {
        let link = Link::new().unwrap();
        let mut cmd = Command::new("true");
        link.serve(&mut cmd, vec![]).unwrap();
        let status = cmd.status().unwrap();
        assert!(status.success());
    }
}
