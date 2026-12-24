//! Der Weg vom Programm der App zum Agenten. Ein fremdes Konto lässt sich nur
//! über einen Zwischenschritt starten, deshalb spielt das eigene Programm
//! nacheinander drei Rollen:
//!
//! 1. außen, als Nutzer: kennt das Kennwort und startet unter dem Agentenkonto
//! 2. Mitte, als Agentenkonto: nimmt sich alle Rechte, die der Lauf nicht hat
//! 3. innen, eingeschränkt: startet das eigentliche Programm
//!
//! Ein- und Ausgabe reichen alle drei unverändert durch.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    ACL, CreateRestrictedToken, DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE,
    GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES, SetKernelObjectSecurity, SetTokenInformation,
    TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DEFAULT_DACL, TOKEN_DUPLICATE, TOKEN_QUERY,
    TokenDefaultDacl,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, GetProcessWindowStation, GetUserObjectInformationW, HDESK,
    UOI_NAME,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    CreateProcessWithLogonW, EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE,
    LOGON_WITH_PROFILE, PROCESS_INFORMATION, ResumeThread, STARTF_USESHOWWINDOW,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};

use super::account::{Names, password};
use super::objects::{Attribute, Modest, Space};
use super::shell::Place;
use super::sid::{Sid, Token};
use super::{check_bool, wide};
use crate::sandbox::finish;

pub(super) const OUTER: &str = "--devwerft-abschottung";
pub(super) const MIDDLE: &str = "--devwerft-abschottung-konto";
pub(super) const INNER: &str = "--devwerft-abschottung-lauf";

/// Kennungen des Laufs, mit Kommas getrennt.
const SIDS: &str = "DEVWERFT_ABSCHOTTUNG_RECHTE";
/// Gesetzt, wenn der Lauf nur über den Filter ins Netz darf.
const FILTERED: &str = "DEVWERFT_ABSCHOTTUNG_NETZ";
/// Wo Git liegt und wo die Plätze für Git Bash sind.
const SHELL: &str = "DEVWERFT_ABSCHOTTUNG_GIT";
const PLACES: &str = "DEVWERFT_ABSCHOTTUNG_PLAETZE";
/// Name des Ordners für benannte Objekte.
const OBJECTS: &str = "DEVWERFT_ABSCHOTTUNG_OBJEKTE";
/// Programm und Argumente, auf mehrere Variablen verteilt: Die Befehlszeile für
/// ein fremdes Konto fasst nur 1024 Zeichen, eine Variable 32767.
const PART: &str = "DEVWERFT_ABSCHOTTUNG_AUFRUF_";
const PART_LEN: usize = 30_000;

/// Programme mit diesem Code sind an der Abschottung gescheitert, nicht an sich.
const FAILED: i32 = 125;

/// Der Aufruf, der `program` unter dem Agentenkonto startet.
pub(in crate::sandbox) fn relay(
    program: &Path,
    args: &[String],
    sids: &[String],
    filtered: bool,
    shell: Option<(&Path, &Path)>,
) -> io::Result<Command> {
    let mut command = crate::process::command(std::env::current_exe()?);
    command.arg(OUTER).arg(program).args(args);
    command.env(SIDS, sids.join(","));
    if filtered {
        command.env(FILTERED, "1");
    } else {
        command.env_remove(FILTERED);
    }
    match shell {
        Some((root, places)) => command.env(SHELL, root).env(PLACES, places),
        None => command.env_remove(SHELL),
    };
    Ok(command)
}

/// Ob ein Programm unter dem Agentenkonto wirklich läuft. Vorgaben der Firma
/// oder ein abgeschalteter Dienst können es verhindern.
pub(in crate::sandbox) fn works() -> bool {
    let run = || -> io::Result<bool> {
        let names = Sid::of_path_names()?.text()?;
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let system = Path::new(&root).join("System32");
        let mut command = relay(
            &system.join("cmd.exe"),
            &["/d".into(), "/c".into(), "echo bereit".into()],
            &[names],
            false,
            None,
        )?;
        command.current_dir(&system);
        // Beim ersten Mal legt Windows den Ordner des Kontos an.
        let limit = Duration::from_secs(120);
        let out = finish(command, None, limit, &AtomicBool::new(false))?;
        let works = out.success && out.stdout.trim() == "bereit";
        if !works {
            crate::diagnostics::fault(
                "Der Schutz ist eingerichtet, startet aber nicht",
                out.stderr.trim(),
            );
        }
        Ok(works)
    };
    run().unwrap_or(false)
}

/// Die Ausgabe geht an die App, die sie dem Nutzer als Fehler des Agenten zeigt.
#[allow(clippy::print_stderr)]
fn report(step: u8, result: io::Result<i32>) -> i32 {
    result.unwrap_or_else(|err| {
        eprintln!("DEVwerft konnte den Agenten nicht abgeschottet starten (Schritt {step}): {err}");
        FAILED
    })
}

pub(super) fn outer(call: Vec<OsString>) -> i32 {
    report(1, start_as_account(&call))
}

pub(super) fn middle() -> i32 {
    report(2, start_restricted())
}

pub(super) fn inner() -> i32 {
    report(3, start_program())
}

fn start_as_account(call: &[OsString]) -> io::Result<i32> {
    let names = Names::of(&Sid::of_user()?)?;
    let account = match std::env::var_os(FILTERED) {
        Some(_) => names.filtered.clone(),
        None => names.open.clone(),
    };
    let secret = password().ok_or_else(|| io::Error::other("Die Einrichtung fehlt."))?;
    let job = limits()?;
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.to_string_lossy().starts_with(PART))
        .collect();
    let mut call = call.to_vec();
    // Lebt bis zum Ende des Laufs und hält so lange den Platz.
    let place = std::env::var_os(SHELL)
        .zip(std::env::var_os(PLACES))
        .and_then(|(root, folder)| {
            Place::take(root.into(), Path::new(&folder), &names)
                // Ohne Git Bash können viele Agenten trotzdem arbeiten.
                .map_err(|err| crate::diagnostics::fault("Git Bash fehlt im Schutz", err))
                .ok()
        });
    if let Some(place) = &place {
        place.announce(&mut env);
        if let Some(program) = call.first_mut() {
            *program = place.moved(Path::new(program)).into();
        }
        add_sid(&mut env, &place.sid()?.text()?);
    }
    // Ohne ihn scheitern einige Werkzeuge, aber nicht der Lauf.
    let space = Space::create(&names)
        .map_err(|err| crate::diagnostics::fault("Eigene Objekte fehlen im Schutz", err))
        .ok();
    env.retain(|(name, _)| name != OBJECTS);
    if let Some(space) = &space {
        add_sid(&mut env, &space.sid);
        env.push((OBJECTS.into(), space.name.clone().into()));
    }
    env.extend(pack(&call));
    let program = std::env::current_exe()?;
    let mut line = command_line(&program, MIDDLE);
    let mut start = startup()?;
    // Lebt, bis der Lauf endet: Ohne Griff verschwände der Arbeitsplatz.
    let desk = Desk::open(&Sid::of_account(&account)?)?;
    let mut station = wide(&desk.path);
    start.lpDesktop = station.as_mut_ptr();
    // Gleiches Konto, also könnten andere Agenten diesen Prozess übernehmen, und
    // er hat noch alle Rechte. Die Tür schließt, bevor er losläuft.
    let closed = Descriptor::parse("D:P(A;;GA;;;SY)(A;;RC;;;OW)")?;
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: Alle Texte und Strukturen leben bis nach dem Aufruf, der
    // Umgebungsblock endet mit zwei Nullen.
    unsafe {
        check_bool(CreateProcessWithLogonW(
            wide(&account).as_ptr(),
            wide(".").as_ptr(),
            wide(&secret).as_ptr(),
            LOGON_WITH_PROFILE,
            wide(&program).as_ptr(),
            line.as_mut_ptr(),
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            block(env).as_ptr().cast(),
            wide(std::env::current_dir()?).as_ptr(),
            &start,
            &mut started,
        ))?;
    }
    let child = Child::own(&started);
    // SAFETY: Beide Griffe sind offen. Endet dieser Prozess, schließt Windows den
    // Job und beendet damit alles, was unter dem Agentenkonto läuft.
    unsafe {
        let lock = |handle| {
            check_bool(SetKernelObjectSecurity(
                handle,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                closed.0,
            ))
        };
        let ready = check_bool(AssignProcessToJobObject(
            job.as_raw_handle(),
            child.process.as_raw_handle(),
        ))
        .and_then(|()| lock(child.process.as_raw_handle()))
        .and_then(|()| lock(child.thread.as_raw_handle()));
        if let Err(err) = ready {
            TerminateProcess(child.process.as_raw_handle(), 1);
            return Err(err);
        }
        ResumeThread(child.thread.as_raw_handle());
    }
    child.wait()
}

fn add_sid(env: &mut [(OsString, OsString)], sid: &str) {
    for (name, value) in env {
        if name == SIDS {
            value.push(",");
            value.push(sid);
        }
    }
}

fn start_restricted() -> io::Result<i32> {
    let own =
        Token::own(TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT)?;
    let logon = Sid::of_logon(&own)?;
    // Ohne „Authentifizierte Benutzer“: Die dürfen auf Laufwerken außerhalb von
    // Windows vieles ändern.
    let mut sids = vec![
        Sid::of_user()?,
        logon.clone(),
        Sid::parse("S-1-1-0")?,      // Jeder
        Sid::parse("S-1-5-32-545")?, // Benutzer
        Sid::parse("S-1-5-12")?,     // Eingeschränkt
        // Besitzer. Python gibt eigene temporäre Ordner nur ihm frei.
        Sid::parse("S-1-3-4")?,
    ];
    for sid in std::env::var(SIDS).unwrap_or_default().split(',') {
        if !sid.is_empty() {
            sids.push(Sid::parse(sid)?);
        }
    }
    let list: Vec<SID_AND_ATTRIBUTES> = sids
        .iter()
        .map(|sid| SID_AND_ATTRIBUTES {
            Sid: sid.raw(),
            Attributes: 0,
        })
        .collect();
    let mut raw: HANDLE = std::ptr::null_mut();
    // SAFETY: Die Kennungen in `list` leben bis zum Ende.
    unsafe {
        check_bool(CreateRestrictedToken(
            own.0,
            DISABLE_MAX_PRIVILEGE,
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            list.len() as u32,
            list.as_ptr(),
            &mut raw,
        ))?;
    }
    let token = Token(raw);
    // Neue Prozesse des Laufs gehören nur ihm: Ein Agent in einem anderen
    // Projekt läuft unter demselben Konto, hat aber eine andere Anmeldung.
    let mine = Descriptor::parse(&format!(
        "D:(A;;GA;;;SY)(A;;GA;;;{})(A;;RC;;;OW)",
        logon.text()?
    ))?;
    let default = TOKEN_DEFAULT_DACL {
        DefaultDacl: mine.dacl()?,
    };
    // SAFETY: `default` und die Regeln darin leben bis nach dem Aufruf.
    unsafe {
        check_bool(SetTokenInformation(
            token.0,
            TokenDefaultDacl,
            std::ptr::from_ref(&default).cast(),
            size_of::<TOKEN_DEFAULT_DACL>() as u32,
        ))?;
    }

    let program = std::env::current_exe()?;
    let isolation = std::env::var(OBJECTS)
        .ok()
        .and_then(|name| Attribute::new(&name).ok());
    let mut start = STARTUPINFOEXW {
        StartupInfo: startup()?,
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    let mut launch = |start: &STARTUPINFOEXW, flags: u32| {
        let mut line = command_line(&program, INNER);
        // SAFETY: wie beim Start unter dem Konto. Ohne Umgebungsblock erbt der
        // Prozess die eigene Umgebung.
        check_bool(unsafe {
            CreateProcessAsUserW(
                token.0,
                wide(&program).as_ptr(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                CREATE_NO_WINDOW | flags,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::from_ref(start).cast(),
                &mut started,
            )
        })
    };
    let done = isolation.as_ref().map(|isolation| {
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.lpAttributeList = isolation.raw();
        let _modest = Modest::ask()?;
        launch(&start, EXTENDED_STARTUPINFO_PRESENT)
    });
    if let Some(Err(e)) = &done {
        eprintln!("PROBE BNO {e}");
    }
    if !matches!(done, Some(Ok(()))) {
        // Ältere Fassungen von Windows kennen das nicht.
        start.StartupInfo.cb = size_of::<STARTUPINFOW>() as u32;
        launch(&start, 0)?;
    }
    Child::own(&started).wait()
}

fn start_program() -> io::Result<i32> {
    let mut call = unpack().into_iter();
    let program = call
        .next()
        .ok_or_else(|| io::Error::other("Der Aufruf fehlt."))?;
    let mut command = crate::process::command(PathBuf::from(program));
    command.args(call);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("DEVWERFT_ABSCHOTTUNG_") {
            command.env_remove(name);
        }
    }
    Ok(command.status()?.code().unwrap_or(FAILED))
}

/// Teilt den Aufruf auf Variablen auf. Eine Null kann in keinem Argument stehen,
/// in einer Variable aber auch nicht; JSON umgeht beides.
fn pack(call: &[OsString]) -> Vec<(OsString, OsString)> {
    let raw: Vec<Vec<u16>> = call
        .iter()
        .map(|part| part.encode_wide().collect())
        .collect();
    let text = serde_json::to_string(&raw.iter().map(|p| text_of(p)).collect::<Vec<_>>())
        .unwrap_or_default();
    let units: Vec<char> = text.chars().collect();
    units
        .chunks(PART_LEN / 2)
        .enumerate()
        .map(|(i, part)| {
            (
                format!("{PART}{i}").into(),
                part.iter().collect::<String>().into(),
            )
        })
        .collect()
}

fn text_of(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn unpack() -> Vec<String> {
    let text: String = (0..)
        .map_while(|i| std::env::var(format!("{PART}{i}")).ok())
        .collect();
    serde_json::from_str(&text).unwrap_or_default()
}

fn command_line(program: &Path, role: &str) -> Vec<u16> {
    let mut line = OsString::from("\"");
    line.push(program);
    line.push("\" ");
    line.push(role);
    wide(line)
}

/// Umgebungsblock: `NAME=Wert`, je mit Null, am Ende noch eine. Windows verlangt
/// ihn nach Namen sortiert.
fn block(mut env: Vec<(OsString, OsString)>) -> Vec<u16> {
    env.sort_by_key(|(name, _)| name.to_string_lossy().to_uppercase());
    let mut out = Vec::new();
    for (name, value) in env {
        out.extend(name.encode_wide());
        out.extend(OsStr::new("=").encode_wide());
        out.extend(value.encode_wide());
        out.push(0);
    }
    out.push(0);
    out
}

/// Gibt die eigene Ein- und Ausgabe weiter.
fn startup() -> io::Result<STARTUPINFOW> {
    let mut start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW,
        // 0: SW_HIDE
        wShowWindow: 0,
        ..Default::default()
    };
    // SAFETY: Eigene Griffe. Ein fehlender ist null und lässt sich nicht
    // vererben, das stört niemanden.
    unsafe {
        start.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
        start.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
        start.hStdError = GetStdHandle(STD_ERROR_HANDLE);
        for handle in [start.hStdInput, start.hStdOutput, start.hStdError] {
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        }
    }
    Ok(start)
}

/// Ein eigener, unsichtbarer Arbeitsplatz. Auf dem des Nutzers könnte ein Agent
/// mitlesen, was auf dem Bildschirm steht, und in fremde Fenster tippen.
struct Desk {
    raw: HDESK,
    path: String,
}

impl Desk {
    fn open(account: &Sid) -> io::Result<Self> {
        const NAME: &str = "DEVwerft-Agenten";
        // SAFETY: Den Griff verwaltet Windows, er wird nicht geschlossen.
        let station = unsafe { GetProcessWindowStation() };
        let mut name = [0u16; 128];
        let mut len = 0;
        // SAFETY: `name` ist so groß wie angegeben.
        unsafe {
            check_bool(GetUserObjectInformationW(
                station,
                UOI_NAME,
                name.as_mut_ptr().cast(),
                size_of_val(&name) as u32,
                &mut len,
            ))?;
        }
        let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        super::access::admit_to_station(station, account)?;
        let rules = Descriptor::parse(&format!(
            "D:P(A;;GA;;;{})(A;;GA;;;{})",
            account.text()?,
            Sid::of_user()?.text()?
        ))?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: rules.0,
            bInheritHandle: 0,
        };
        // SAFETY: Alle Angaben leben bis nach dem Aufruf. Gibt es den
        // Arbeitsplatz schon, öffnet Windows ihn.
        let raw = unsafe {
            CreateDesktopW(
                wide(NAME).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                GENERIC_ALL,
                &security,
            )
        };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            raw,
            path: format!("{}\\{NAME}", String::from_utf16_lossy(&name[..end])),
        })
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // SAFETY: Der Griff gehört diesem Objekt.
        unsafe { CloseDesktop(self.raw) };
    }
}

struct Child {
    process: OwnedHandle,
    thread: OwnedHandle,
}

impl Child {
    fn own(started: &PROCESS_INFORMATION) -> Self {
        // SAFETY: Beide Griffe stammen aus einem gelungenen Start und gehören uns.
        unsafe {
            Self {
                process: OwnedHandle::from_raw_handle(started.hProcess),
                thread: OwnedHandle::from_raw_handle(started.hThread),
            }
        }
    }

    fn wait(&self) -> io::Result<i32> {
        let mut code = 0u32;
        // SAFETY: Der Griff ist offen.
        unsafe {
            WaitForSingleObject(self.process.as_raw_handle(), INFINITE);
            check_bool(GetExitCodeProcess(self.process.as_raw_handle(), &mut code))?;
        }
        Ok(code as i32)
    }
}

/// Ein Job, der mit diesem Prozess endet. Seine Programme erreichen weder
/// Fenster noch Zwischenablage des Nutzers.
fn limits() -> io::Result<OwnedHandle> {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let windows = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };
    // SAFETY: Neuer, eigener Job; beide Strukturen passen zu ihrer Klasse.
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        check_bool(SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&info).cast(),
            size_of_val(&info) as u32,
        ))?;
        check_bool(SetInformationJobObject(
            raw,
            JobObjectBasicUIRestrictions,
            std::ptr::from_ref(&windows).cast(),
            size_of_val(&windows) as u32,
        ))?;
        Ok(job)
    }
}

/// Zugriffsregeln aus ihrer Kurzschrift.
pub(super) struct Descriptor(pub PSECURITY_DESCRIPTOR);

impl Descriptor {
    pub fn parse(text: &str) -> io::Result<Self> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: Bei Erfolg gehört der Speicher uns.
        check_bool(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(text).as_ptr(),
                SDDL_REVISION_1,
                &mut raw,
                std::ptr::null_mut(),
            )
        })?;
        Ok(Self(raw))
    }

    fn dacl(&self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted) = (0, 0);
        let mut dacl = std::ptr::null_mut();
        // SAFETY: Die Regeln sind gültig, solange `self` lebt.
        check_bool(unsafe {
            GetSecurityDescriptorDacl(self.0, &mut present, &mut dacl, &mut defaulted)
        })?;
        Ok(dacl)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Von Windows angelegt und nur hier freigegeben.
        unsafe { LocalFree(self.0) };
    }
}
