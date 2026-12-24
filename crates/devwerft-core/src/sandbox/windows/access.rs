//! Trägt die Regeln als Dateirechte ein. Rechte bleiben nach dem Lauf stehen:
//! Ohne passende Kennung nützen sie niemandem, und beim nächsten Start ist
//! nichts mehr zu tun.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ACCESS_MODE, DENY_ACCESS, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW,
    GetSecurityInfo, SE_FILE_OBJECT, SE_WINDOW_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW,
    SetSecurityInfo, TRUSTEE_IS_SID,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION,
    EqualSid, GetAce, GetSecurityDescriptorControl, INHERIT_ONLY_ACE, INHERITED_ACE,
    InitializeSecurityDescriptor, OBJECT_INHERIT_ACE, PSECURITY_DESCRIPTOR, PSID,
    SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED, SE_DACL_PROTECTED, SECURITY_DESCRIPTOR,
    SetFileSecurityW, SetSecurityDescriptorControl, SetSecurityDescriptorDacl,
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ALL_ACCESS, FILE_APPEND_DATA, FILE_DELETE_CHILD, FILE_GENERIC_EXECUTE,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES, FILE_TRAVERSE,
    FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, FILE_WRITE_EA, READ_CONTROL, SYNCHRONIZE, WRITE_DAC,
    WRITE_OWNER,
};
use windows_sys::Win32::System::StationsAndDesktops::HWINSTA;

use super::account::Account;
use super::sid::Sid;
use super::{check, check_bool, wide};
use crate::sandbox::policy::{Access, Policy};

const READ: u32 = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
const WRITE: u32 = READ | FILE_GENERIC_WRITE | DELETE;
const NAMES: u32 = FILE_READ_ATTRIBUTES | FILE_TRAVERSE | READ_CONTROL | SYNCHRONIZE;
/// Alles, womit sich etwas verändern ließe.
const CHANGE: u32 = FILE_WRITE_DATA
    | FILE_APPEND_DATA
    | FILE_WRITE_EA
    | FILE_WRITE_ATTRIBUTES
    | FILE_DELETE_CHILD
    | DELETE
    | WRITE_DAC
    | WRITE_OWNER;

/// Für den Ordner und alles darin, auch was später entsteht.
const ALL: u32 = CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE;
const INSIDE: u32 = ALL | INHERIT_ONLY_ACE;
const ONLY_HERE: u32 = 0;

struct Entry<'a> {
    sid: &'a Sid,
    mode: ACCESS_MODE,
    mask: u32,
    inherit: u32,
}

fn allow(sid: &Sid, mask: u32, inherit: u32) -> Entry<'_> {
    Entry {
        sid,
        mode: GRANT_ACCESS,
        mask,
        inherit,
    }
}

fn deny(sid: &Sid, mask: u32, inherit: u32) -> Entry<'_> {
    Entry {
        sid,
        mode: DENY_ACCESS,
        mask,
        inherit,
    }
}

/// Lässt das Konto an das, was `policy` erlaubt, und liefert die Kennungen, die
/// dieser Lauf dafür braucht. `shared` ist der Zwischenspeicher aller Agenten.
pub(in crate::sandbox) fn apply(
    policy: &Policy,
    account: &Account,
    shared: &Path,
) -> io::Result<Vec<String>> {
    // Lesen, Ergänzen, Schreiben: Zwei Starts dürfen sich nicht überholen.
    static LOCK: Mutex<()> = Mutex::new(());
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let group = Sid::parse(&account.group)?;
    let user = Sid::of_user()?;
    let owner = Sid::parse("S-1-3-4")?;
    let names = Sid::of_path_names()?;

    let grants: Vec<(&PathBuf, Access)> = policy
        .grants
        .iter()
        .filter(|(path, access)| {
            // Steckt der Ordner schon in einem mit denselben Rechten?
            let around = path.ancestors().skip(1).find_map(|p| policy.grants.get(p));
            around != Some(*access)
        })
        .map(|(path, access)| (path, *access))
        .collect();
    for (path, _) in &grants {
        if policy.home.starts_with(path) {
            return Err(io::Error::other(
                "Der Benutzerordner selbst lässt sich unter Windows nicht als Projekt abschotten. \
                 Lege dein Projekt in einem Unterordner an.",
            ));
        }
    }
    let open = |path: &Path, access: Access| -> io::Result<Option<String>> {
        let own = Sid::of_grant(path, access)?;
        let done = match access {
            Access::Read => add(path, &[allow(&group, READ, ALL), allow(&own, READ, ALL)]),
            Access::Write => {
                let mut entries = vec![
                    allow(&group, WRITE, ALL),
                    allow(&own, WRITE, ALL),
                    // Was der Agent anlegt, gehört seinem Konto. Du behältst
                    // trotzdem alle Rechte.
                    allow(&user, FILE_ALL_ACCESS, ALL),
                ];
                if path != shared {
                    // Ein Agent in einem anderen Projekt kann sich als Besitzer
                    // keine Rechte nehmen. Im Zwischenspeicher haben ohnehin alle
                    // dieselben, und Python legt dort Ordner mit eigenen Rechten
                    // an, was Windows mit diesem Eintrag ablehnt.
                    entries.push(allow(&owner, READ_CONTROL, INSIDE));
                }
                add(path, &entries)
            }
        };
        match (done, access) {
            (Ok(()), _) => own.text().map(Some),
            // Programme, die ein Administrator installiert hat, darf ohnehin
            // jedes Konto lesen, ihre Rechte aber nur er ändern.
            (Err(_), Access::Read) => Ok(None),
            (Err(err), Access::Write) => Err(io::Error::new(
                err.kind(),
                format!(
                    "Der Schutz kann diesen Ordner nicht freigeben, weil dir die Rechte dafür \
                     fehlen: {} ({err})",
                    path.display()
                ),
            )),
        }
    };
    // Beim ersten Mal geht Windows jeden Ordner ganz durch. Getrennte Ordner
    // gehen gleichzeitig, verschachtelte nacheinander, der äußere zuerst.
    let mut groups: Vec<Vec<(&PathBuf, Access)>> = Vec::new();
    for grant in grants.iter().copied() {
        match groups.last_mut() {
            Some(group) if grant.0.starts_with(group[0].0) => group.push(grant),
            _ => groups.push(vec![grant]),
        }
    }
    let done: Vec<io::Result<Option<String>>> = std::thread::scope(|scope| {
        let open = &open;
        let running: Vec<_> = groups
            .iter()
            .map(|group| {
                scope.spawn(move || {
                    group
                        .iter()
                        .map(|(path, access)| open(path, *access))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|thread| thread.join().unwrap_or_default())
            .collect()
    });
    let mut sids = vec![names.text()?];
    for sid in done {
        sids.extend(sid?);
    }
    let ancestors: BTreeSet<PathBuf> = grants
        .iter()
        .flat_map(|(path, _)| path.ancestors().skip(1))
        .filter(|dir| dir.starts_with(&policy.home))
        .map(Path::to_path_buf)
        .collect();
    for dir in &ancestors {
        // Programme fragen auf dem Weg zu ihren Dateien jeden Ordner ab. Sein
        // Inhalt bleibt verborgen.
        let entries = [
            allow(&group, NAMES, ONLY_HERE),
            allow(&names, NAMES, ONLY_HERE),
        ];
        add_here(dir, &entries)?;
    }
    for path in &policy.protect {
        add(path, &[deny(&group, CHANGE, ALL)])?;
        // Sonst ließe sich der ganze Ordner beiseiteschieben und neu anlegen.
        if let Some(dir) = path.parent().filter(|dir| dir.ends_with(".git")) {
            add_here(dir, &[deny(&group, DELETE, ONLY_HERE)])?;
        }
    }
    for path in &policy.hide {
        add(path, &[deny(&group, FILE_ALL_ACCESS & !SYNCHRONIZE, ALL)])?;
    }
    Ok(sids)
}

/// Die Rechte eines Ordners, solange `sd` lebt.
struct Current {
    sd: PSECURITY_DESCRIPTOR,
    dacl: *mut ACL,
}

impl Current {
    fn read(path: &[u16]) -> io::Result<Self> {
        let mut dacl = std::ptr::null_mut();
        let mut sd = std::ptr::null_mut();
        // SAFETY: `path` endet mit einer Null, beide Zeiger nehmen das Ergebnis auf.
        check(unsafe {
            GetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut sd,
            )
        })?;
        Ok(Self { sd, dacl })
    }

    /// Ob der Eintrag schon genau hier steht (nicht nur geerbt).
    fn has(&self, entry: &Entry<'_>) -> bool {
        if self.dacl.is_null() {
            return false;
        }
        // SAFETY: `dacl` ist gültig, solange `sd` lebt, und `GetAce` liefert nur
        // Einträge darin. Erlauben und Verbieten sind gleich aufgebaut.
        unsafe {
            (0..u32::from((*self.dacl).AceCount)).any(|i| {
                let mut raw = std::ptr::null_mut();
                if GetAce(self.dacl, i, &mut raw) == 0 {
                    return false;
                }
                let header = &*raw.cast::<ACE_HEADER>();
                // 0: erlauben, 1: verbieten.
                let kind = u8::from(entry.mode == DENY_ACCESS);
                let flags = u32::from(header.AceFlags);
                if header.AceType != kind || flags & INHERITED_ACE != 0 {
                    return false;
                }
                let ace = raw.cast::<ACCESS_ALLOWED_ACE>();
                let sid: PSID = std::ptr::addr_of_mut!((*ace).SidStart).cast();
                (*ace).Mask & entry.mask == entry.mask
                    && flags & (ALL | INHERIT_ONLY_ACE) == entry.inherit
                    && EqualSid(sid, entry.sid.raw()) != 0
            })
        }
    }

    fn with(&self, entries: &[Entry<'_>]) -> io::Result<NewAcl> {
        let list: Vec<EXPLICIT_ACCESS_W> = entries
            .iter()
            .map(|entry| {
                let mut access = EXPLICIT_ACCESS_W {
                    grfAccessPermissions: entry.mask,
                    grfAccessMode: entry.mode,
                    grfInheritance: entry.inherit,
                    ..Default::default()
                };
                access.Trustee.TrusteeForm = TRUSTEE_IS_SID;
                access.Trustee.ptstrName = entry.sid.raw().cast();
                access
            })
            .collect();
        let mut acl = std::ptr::null_mut();
        // SAFETY: Die Kennungen in `list` leben so lange wie `entries`.
        check(unsafe { SetEntriesInAclW(list.len() as u32, list.as_ptr(), self.dacl, &mut acl) })?;
        Ok(NewAcl(acl))
    }
}

impl Drop for Current {
    fn drop(&mut self) {
        // SAFETY: Von Windows angelegt und nur hier freigegeben.
        unsafe { LocalFree(self.sd) };
    }
}

struct NewAcl(*mut ACL);

impl Drop for NewAcl {
    fn drop(&mut self) {
        // SAFETY: Von Windows angelegt und nur hier freigegeben.
        unsafe { LocalFree(self.0.cast()) };
    }
}

/// Für Dateien gibt es nichts zu vererben.
fn fitting<'a>(path: &Path, entries: &[Entry<'a>]) -> Vec<Entry<'a>> {
    let file = path.is_file();
    entries
        .iter()
        .filter(|e| !(file && e.inherit & INHERIT_ONLY_ACE != 0))
        .map(|e| Entry {
            inherit: if file { ONLY_HERE } else { e.inherit },
            ..*e
        })
        .collect()
}

/// Ergänzt Einträge und gibt sie an alles weiter, was schon darin liegt. Beim
/// ersten Mal dauert das in großen Ordnern einen Moment.
fn add(path: &Path, entries: &[Entry<'_>]) -> io::Result<()> {
    let name = wide(path);
    let current = Current::read(&name)?;
    let entries = fitting(path, entries);
    if entries.iter().all(|entry| current.has(entry)) {
        return Ok(());
    }
    let acl = current.with(&entries)?;
    // SAFETY: `name` endet mit einer Null, `acl` lebt bis zum Ende.
    check(unsafe {
        SetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl.0,
            std::ptr::null(),
        )
    })
}

/// Lässt das Konto an die Sitzung des Nutzers, aber weder an seinen Bildschirm
/// noch an seine Zwischenablage. Ohne diese Tür startet kein Programm, das
/// Fenster auch nur kennt.
pub(super) fn admit_to_station(station: HWINSTA, account: &Sid) -> io::Result<()> {
    /// Arbeitsplätze auflisten, Eigenschaften lesen, gemeinsame Namen nutzen.
    /// 0x0040 (Windows beenden) verlangt Windows beim Start jedes Programms, das
    /// Fenster kennt, sonst bleibt es hängen. Beenden verbietet der Job.
    const ENTER: u32 = 0x0001 | 0x0002 | 0x0020 | 0x0040 | 0x0100 | READ_CONTROL;
    let mut dacl = std::ptr::null_mut();
    let mut sd = std::ptr::null_mut();
    // SAFETY: `station` ist gültig, beide Zeiger nehmen das Ergebnis auf.
    check(unsafe {
        GetSecurityInfo(
            station,
            SE_WINDOW_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    })?;
    let current = Current { sd, dacl };
    let entry = [allow(account, ENTER, ONLY_HERE)];
    if current.has(&entry[0]) {
        return Ok(());
    }
    let acl = current.with(&entry)?;
    // SAFETY: `acl` lebt bis zum Ende.
    check(unsafe {
        SetSecurityInfo(
            station,
            SE_WINDOW_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl.0,
            std::ptr::null(),
        )
    })
}

/// Ergänzt Einträge nur an diesem Ordner. `SetNamedSecurityInfoW` ginge auch
/// dann den ganzen Inhalt durch, beim Benutzerordner also alles.
fn add_here(dir: &Path, entries: &[Entry<'_>]) -> io::Result<()> {
    let name = wide(dir);
    let current = Current::read(&name)?;
    if entries.iter().all(|entry| current.has(entry)) {
        return Ok(());
    }
    let acl = current.with(entries)?;
    let mut sd = SECURITY_DESCRIPTOR::default();
    let raw: PSECURITY_DESCRIPTOR = std::ptr::from_mut(&mut sd).cast();
    // SAFETY: `sd` und `acl` leben bis zum Ende, `current.sd` ist gültig.
    unsafe {
        let (mut control, mut revision) = (0, 0);
        check_bool(GetSecurityDescriptorControl(
            current.sd,
            &mut control,
            &mut revision,
        ))?;
        check_bool(InitializeSecurityDescriptor(raw, 1))?;
        check_bool(SetSecurityDescriptorDacl(raw, 1, acl.0, 0))?;
        // Ob der Ordner selbst Rechte erbt, bleibt, wie es war.
        let mut keep = control & SE_DACL_PROTECTED;
        if control & SE_DACL_AUTO_INHERITED != 0 {
            keep |= SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ;
        }
        check_bool(SetSecurityDescriptorControl(
            raw,
            SE_DACL_PROTECTED | SE_DACL_AUTO_INHERITED | SE_DACL_AUTO_INHERIT_REQ,
            keep,
        ))?;
        check_bool(SetFileSecurityW(
            name.as_ptr(),
            DACL_SECURITY_INFORMATION,
            raw,
        ))
    }
    .map_err(|err| {
        if err.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
            io::Error::new(
                err.kind(),
                format!(
                    "Der Schutz darf die Rechte dieses Ordners nicht ändern: {}",
                    dir.display()
                ),
            )
        } else {
            err
        }
    })
}
