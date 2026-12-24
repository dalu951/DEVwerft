//! Die Konten der Agenten: Namen, Kennwort im Schlüsselbund und ob alles da ist.

use std::io;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};

use super::sid::Sid;
use super::{check, check_bool, wide};

/// Eintrag im Schlüsselbund von Windows.
const VAULT: &str = "DEVwerft Agentenkonto";

/// Namen der Konten eines Nutzers. Sie hängen von ihm ab, damit sich mehrere
/// Nutzer eines Rechners nicht in die Quere kommen.
pub(super) struct Names {
    pub open: String,
    /// Darf nur über den Filter der App ins Netz.
    pub filtered: String,
    pub group: String,
}

impl Names {
    pub fn of(user: &Sid) -> io::Result<Self> {
        let hash = Sha256::digest(user.text()?);
        let id: String = hash[..4].iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self {
            open: format!("dw-{id}"),
            filtered: format!("dw-{id}-netz"),
            group: format!("DEVwerft-{id}"),
        })
    }
}

/// Womit ein Lauf startet.
#[derive(Clone)]
pub(in crate::sandbox) struct Account {
    /// Kennung der Gruppe, zu der beide Konten gehören.
    pub(super) group: String,
    pub(super) filtered_sid: String,
}

/// Die Konten, falls die Einrichtung gelaufen ist.
pub(in crate::sandbox) fn ready() -> Option<Account> {
    let names = Names::of(&Sid::of_user().ok()?).ok()?;
    password()?;
    Sid::of_account(&names.open).ok()?;
    let text = |name: &str| Sid::of_account(name).ok()?.text().ok();
    Some(Account {
        group: text(&names.group)?,
        filtered_sid: text(&names.filtered)?,
    })
}

pub(super) fn password() -> Option<String> {
    let mut raw: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: Bei Erfolg zeigt `raw` auf einen Eintrag, den wir freigeben. Sein
    // Inhalt ist `CredentialBlobSize` Byte lang.
    unsafe {
        if CredReadW(wide(VAULT).as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return None;
        }
        let entry = &*raw;
        let secret = std::slice::from_raw_parts(
            entry.CredentialBlob,
            entry.CredentialBlobSize as usize,
        )
        .to_vec();
        CredFree(raw.cast());
        String::from_utf8(secret).ok()
    }
}

pub(super) fn keep_password(password: &str) -> io::Result<()> {
    let mut name = wide(VAULT);
    let mut secret = password.as_bytes().to_vec();
    let entry = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        Comment: std::ptr::null_mut(),
        LastWritten: FILETIME::default(),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: std::ptr::null_mut(),
        UserName: std::ptr::null_mut(),
    };
    // SAFETY: Alle Zeiger in `entry` leben bis nach dem Aufruf.
    check_bool(unsafe { CredWriteW(&entry, 0) })
}

pub(super) fn forget_password() {
    // SAFETY: Der Name endet mit einer Null. Fehlt der Eintrag, ist nichts zu tun.
    unsafe { CredDeleteW(wide(VAULT).as_ptr(), CRED_TYPE_GENERIC, 0) };
}

/// Name der Firewall-Regel für das gefilterte Konto.
pub(super) fn rule_name(group: &str) -> String {
    format!("{group}-Netz")
}

const FIREWALL: &str =
    r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";

/// Ob die Firewall von Windows das gefilterte Konto wirklich aussperrt. Manche
/// Schutzprogramme schalten sie ab; dann hielte die Regel niemanden auf.
pub(in crate::sandbox) fn firewall_blocks(account: &Account) -> bool {
    let Ok(names) = Sid::of_user().and_then(|user| Names::of(&user)) else {
        return false;
    };
    let on = ["DomainProfile", "StandardProfile", "PublicProfile"]
        .iter()
        .all(|profile| {
            let local = number(&format!(r"{FIREWALL}\{profile}"), "EnableFirewall");
            let policy = number(
                &format!(r"SOFTWARE\Policies\Microsoft\WindowsFirewall\{profile}"),
                "EnableFirewall",
            );
            policy.or(local) == Some(1)
        });
    let rule = string(
        &format!(r"{FIREWALL}\FirewallRules"),
        &rule_name(&names.group),
    )
    .unwrap_or_default();
    on && ["Action=Block", "Active=TRUE", "Dir=Out"]
        .iter()
        .all(|part| rule.contains(part))
        && rule.contains(&account.filtered_sid)
}

fn number(key: &str, name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut len = 4u32;
    // SAFETY: `value` nimmt genau die vier Byte einer Zahl auf.
    check(unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            std::ptr::from_mut(&mut value).cast(),
            &mut len,
        )
    })
    .ok()?;
    Some(value)
}

fn string(key: &str, name: &str) -> Option<String> {
    let mut value = vec![0u16; 4096];
    let mut len = value.len() as u32 * 2;
    // SAFETY: `len` ist die Größe von `value` in Byte.
    check(unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut len,
        )
    })
    .ok()?;
    value.truncate((len as usize / 2).saturating_sub(1));
    Some(String::from_utf16_lossy(&value))
}
