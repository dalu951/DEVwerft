//! Einmalige Einrichtung: legt die Konten an. Dafür fragt Windows nach
//! Administratorrechten; alles andere braucht keine.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALIAS_EXISTS, ERROR_CANCELLED};
use windows_sys::Win32::NetworkManagement::NetManagement::{
    LOCALGROUP_INFO_1, LOCALGROUP_MEMBERS_INFO_0, NERR_GroupExists, NERR_UserExists,
    NERR_UserNotFound, NetLocalGroupAdd, NetLocalGroupAddMembers, NetLocalGroupDel, NetUserAdd,
    NetUserDel, NetUserSetInfo, UF_DONT_EXPIRE_PASSWD, UF_PASSWD_CANT_CHANGE, UF_SCRIPT,
    USER_INFO_1, USER_INFO_1003, USER_PRIV_USER,
};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, REG_DWORD, RegDeleteKeyValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

use super::account::{Names, forget_password, keep_password, rule_name};
use super::sid::Sid;
use super::{check, check_bool, wide};

pub(super) const INSTALL: &str = "--devwerft-schutz-einrichten";
pub(super) const UNINSTALL: &str = "--devwerft-schutz-entfernen";

/// Hier merkt sich Windows Konten, die der Anmeldebildschirm nicht zeigt.
const HIDDEN: &str =
    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\SpecialAccounts\UserList";

/// Was der Teil mit Administratorrechten erfährt. Er kann unter einem anderen
/// Nutzer laufen und findet das Kennwort deshalb nicht im Schlüsselbund.
#[derive(Serialize, Deserialize)]
struct Order {
    user: String,
    password: String,
    /// Hierhin kommt eine Fehlermeldung.
    answer: PathBuf,
}

/// Legt die Konten an oder repariert sie. `folder` ist ein Ordner, den nur der
/// Nutzer selbst lesen kann. Wartet, bis die Nachfrage beantwortet ist.
pub fn setup(folder: &Path) -> io::Result<()> {
    let password = new_password()?;
    run(INSTALL, folder, password.clone())?;
    keep_password(&password)
}

/// Entfernt die Konten und ihre Regeln wieder.
pub fn remove(folder: &Path) -> io::Result<()> {
    run(UNINSTALL, folder, String::new())?;
    forget_password();
    Ok(())
}

fn run(role: &str, folder: &Path, password: String) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    // Verschwindet mit dem Ende dieser Funktion.
    let place = tempfile::Builder::new()
        .prefix("schutz-")
        .tempdir_in(folder)?;
    let answer = place.path().join("antwort.txt");
    let order = place.path().join("auftrag.json");
    let user = Sid::of_user()?.text()?;
    fs::write(
        &order,
        serde_json::to_vec(&Order {
            user,
            password,
            answer: answer.clone(),
        })?,
    )?;
    let code = elevated(&format!("{role} \"{}\"", order.display()))?;
    if code == 0 {
        return Ok(());
    }
    let reason = fs::read_to_string(&answer).unwrap_or_default();
    Err(io::Error::other(format!(
        "Die Einrichtung des Schutzes ist fehlgeschlagen: {}",
        if reason.trim().is_empty() {
            format!("Code {code}")
        } else {
            reason.trim().to_string()
        }
    )))
}

/// Startet das eigene Programm mit Administratorrechten und wartet darauf.
fn elevated(parameters: &str) -> io::Result<u32> {
    let program = wide(std::env::current_exe()?);
    let (verb, parameters) = (wide("runas"), wide(parameters));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: program.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: Alle Texte in `info` leben bis zum Ende. Der Griff gehört uns.
    unsafe {
        check_bool(ShellExecuteExW(&mut info)).map_err(|err| {
            if err.raw_os_error() == Some(ERROR_CANCELLED as i32) {
                io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Die Nachfrage von Windows wurde abgelehnt. Der Schutz ist nicht eingerichtet.",
                )
            } else {
                err
            }
        })?;
        let mut code = 1;
        WaitForSingleObject(info.hProcess, INFINITE);
        let read = check_bool(GetExitCodeProcess(info.hProcess, &mut code));
        CloseHandle(info.hProcess);
        read.map(|()| code)
    }
}

/// Erfüllt auch strenge Vorgaben für Kennwörter: 43 Zeichen aus allen Gruppen.
fn new_password() -> io::Result<String> {
    use base64::Engine;
    let mut raw = [0u8; 32];
    fill_random(&mut raw)?;
    let text = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
    Ok(format!("{text}aA1!"))
}

fn fill_random(into: &mut [u8]) -> io::Result<()> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    // SAFETY: Der Puffer ist so lang wie angegeben.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            into.as_mut_ptr(),
            into.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other("Windows liefert keine Zufallszahlen."));
    }
    Ok(())
}

pub(super) fn install_elevated(order: Option<OsString>) -> i32 {
    answered(order, |order| {
        let names = Names::of(&Sid::parse(&order.user)?)?;
        install(&names, &order.password)
    })
}

pub(super) fn uninstall_elevated(order: Option<OsString>) -> i32 {
    answered(order, |order| {
        uninstall(&Names::of(&Sid::parse(&order.user)?)?)
    })
}

fn answered(order: Option<OsString>, act: impl FnOnce(&Order) -> io::Result<()>) -> i32 {
    let read = || -> Option<Order> { serde_json::from_slice(&fs::read(order?).ok()?).ok() };
    let Some(order) = read() else { return 2 };
    match act(&order) {
        Ok(()) => 0,
        Err(err) => {
            let _ = fs::write(&order.answer, err.to_string());
            1
        }
    }
}

fn install(names: &Names, password: &str) -> io::Result<()> {
    let (mut group, mut about) = (
        wide(&names.group),
        wide("Agenten, die DEVwerft abgeschottet startet"),
    );
    let info = LOCALGROUP_INFO_1 {
        lgrpi1_name: group.as_mut_ptr(),
        lgrpi1_comment: about.as_mut_ptr(),
    };
    // SAFETY: `info` und die Texte darin leben bis nach dem Aufruf.
    let code = unsafe {
        NetLocalGroupAdd(
            std::ptr::null(),
            1,
            std::ptr::from_ref(&info).cast(),
            std::ptr::null_mut(),
        )
    };
    if code != NERR_GroupExists && code != ERROR_ALIAS_EXISTS {
        check(code)?;
    }
    for name in [&names.open, &names.filtered] {
        add_user(name, password)?;
        join(&names.group, name)?;
        let hidden = 0u32;
        // SAFETY: Der Wert ist vier Byte lang.
        check(unsafe {
            RegSetKeyValueW(
                HKEY_LOCAL_MACHINE,
                wide(HIDDEN).as_ptr(),
                wide(name).as_ptr(),
                REG_DWORD,
                std::ptr::from_ref(&hidden).cast(),
                4,
            )
        })?;
    }
    block(names)
}

fn add_user(name: &str, password: &str) -> io::Result<()> {
    let (mut user, mut secret) = (wide(name), wide(password));
    let mut about = wide("Unter diesem Konto arbeiten Agenten in DEVwerft");
    let info = USER_INFO_1 {
        usri1_name: user.as_mut_ptr(),
        usri1_password: secret.as_mut_ptr(),
        usri1_priv: USER_PRIV_USER,
        usri1_comment: about.as_mut_ptr(),
        usri1_flags: UF_SCRIPT | UF_DONT_EXPIRE_PASSWD | UF_PASSWD_CANT_CHANGE,
        ..Default::default()
    };
    // SAFETY: Alle Texte leben bis nach den Aufrufen.
    unsafe {
        let code = NetUserAdd(
            std::ptr::null(),
            1,
            std::ptr::from_ref(&info).cast(),
            std::ptr::null_mut(),
        );
        if code != NERR_UserExists {
            return check(code);
        }
        let fresh = USER_INFO_1003 {
            usri1003_password: secret.as_mut_ptr(),
        };
        check(NetUserSetInfo(
            std::ptr::null(),
            user.as_ptr(),
            1003,
            std::ptr::from_ref(&fresh).cast(),
            std::ptr::null_mut(),
        ))
    }
}

fn join(group: &str, user: &str) -> io::Result<()> {
    const ALREADY_IN: u32 = 1378;
    let sid = Sid::of_account(user)?;
    let member = LOCALGROUP_MEMBERS_INFO_0 {
        lgrmi0_sid: sid.raw(),
    };
    // SAFETY: Genau ein Eintrag, dessen Kennung bis nach dem Aufruf lebt.
    match unsafe {
        NetLocalGroupAddMembers(
            std::ptr::null(),
            wide(group).as_ptr(),
            0,
            std::ptr::from_ref(&member).cast(),
            1,
        )
    } {
        ALREADY_IN => Ok(()),
        code => check(code),
    }
}

/// Sperrt das gefilterte Konto vom Netz aus. Verbindungen im eigenen Rechner
/// prüft die Firewall nicht, darüber erreicht der Agent den Filter der App.
fn block(names: &Names) -> io::Result<()> {
    let rule = rule_name(&names.group);
    let sid = Sid::of_account(&names.filtered)?.text()?;
    powershell(&format!(
        "Remove-NetFirewallRule -Name '{rule}' -ErrorAction SilentlyContinue; \
         New-NetFirewallRule -Name '{rule}' -DisplayName 'DEVwerft: Netzregeln für Agenten' \
         -Direction Outbound -Action Block -Profile Any -LocalUser 'D:(A;;CC;;;{sid})' | Out-Null"
    ))
}

fn powershell(script: &str) -> io::Result<()> {
    // Mit Administratorrechten zählt keine Umgebungsvariable: Sie könnte auf ein
    // untergeschobenes Programm oder Modul zeigen.
    let home = system_directory()?.join(r"WindowsPowerShell\v1.0");
    let out = crate::process::command(home.join("powershell.exe"))
        .env("PSModulePath", home.join("Modules"))
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("$ErrorActionPreference = 'Stop'; {script}"))
        .stdin(Stdio::null())
        .output()?;
    if out.status.success() {
        return Ok(());
    }
    Err(io::Error::other(
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    ))
}

fn system_directory() -> io::Result<PathBuf> {
    let mut text = [0u16; 260];
    // SAFETY: Der Puffer ist so lang wie angegeben.
    let len = unsafe { GetSystemDirectoryW(text.as_mut_ptr(), text.len() as u32) } as usize;
    if len == 0 || len >= text.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&text[..len])))
}

fn uninstall(names: &Names) -> io::Result<()> {
    let rule = rule_name(&names.group);
    // Mit den Konten verschwinden auch ihre Benutzerordner.
    let users = [&names.open, &names.filtered].map(|n| Sid::of_account(n).and_then(|s| s.text()));
    let profiles: String = users
        .iter()
        .flatten()
        .map(|sid| {
            format!(
                " Get-CimInstance Win32_UserProfile -Filter \"SID='{sid}'\" | Remove-CimInstance;"
            )
        })
        .collect();
    powershell(&format!(
        "$ErrorActionPreference = 'Continue'; Remove-NetFirewallRule -Name '{rule}' \
         -ErrorAction SilentlyContinue;{profiles} exit 0"
    ))?;
    for name in [&names.open, &names.filtered] {
        // SAFETY: Die Namen enden mit einer Null.
        unsafe {
            let code = NetUserDel(std::ptr::null(), wide(name).as_ptr());
            if code != NERR_UserNotFound {
                check(code)?;
            }
            RegDeleteKeyValueW(
                HKEY_LOCAL_MACHINE,
                wide(HIDDEN).as_ptr(),
                wide(name).as_ptr(),
            );
        }
    }
    // SAFETY: Der Name endet mit einer Null. Ohne Mitglieder ist die Gruppe
    // wirkungslos, deshalb ist ein Fehler hier keiner.
    unsafe { NetLocalGroupDel(std::ptr::null(), wide(&names.group).as_ptr()) };
    Ok(())
}
