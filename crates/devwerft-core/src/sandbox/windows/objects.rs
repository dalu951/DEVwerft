//! Benannte Objekte von Windows: Sperren und gemeinsamer Speicher, über die
//! Programme sich absprechen. Der gemeinsame Ordner dafür gehört dem angemeldeten
//! Nutzer, das Konto der Agenten darf dort nichts anlegen. Ohne eigenen Ordner
//! startet weder der Rust-Compiler noch MSBuild.
//!
//! Jeder Lauf bekommt deshalb seinen eigenen (`BNO isolation`, ab Windows 10
//! 1709). Dort sieht er weder Objekte des Nutzers noch die anderer Agenten.

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{HANDLE, RtlNtStatusToDosError, UNICODE_STRING};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    DeleteProcThreadAttributeList, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    UpdateProcThreadAttribute,
};

use super::account::Names;
use super::relay::Descriptor;
use super::sid::Sid;
use super::{check_bool, wide};

/// Der Ordner eines Laufs. Er verschwindet mit dem letzten Griff darauf.
pub(super) struct Space {
    pub name: String,
    pub sid: String,
    _folder: OwnedHandle,
}

impl Space {
    pub fn create(names: &Names) -> io::Result<Self> {
        // Solange dieser Prozess lebt, trägt kein anderer seine Nummer.
        let name = format!("DEVwerft-{}", std::process::id());
        let sid = Sid::of_space(&name)?.text()?;
        let rules = Descriptor::parse(&format!(
            "D:P(A;;GA;;;{})(A;;GA;;;{})(A;;0x2000f;;;{sid})",
            Sid::of_user()?.text()?,
            Sid::of_account(&names.group)?.text()?,
        ))?;
        let path = format!(r"\Sessions\{}\BaseNamedObjects\{name}", session()?);
        let folder =
            create(&path, &rules)?.ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
        Ok(Self {
            name,
            sid,
            _folder: folder,
        })
    }
}

/// Die Sitzung am Bildschirm, zu der dieser Prozess gehört.
pub(super) fn session() -> io::Result<u32> {
    let mut session = 0;
    // SAFETY: `session` nimmt das Ergebnis auf.
    check_bool(unsafe { ProcessIdToSessionId(std::process::id(), &mut session) })?;
    Ok(session)
}

/// Legt einen Ordner für Objekte an. `None`: Es gibt ihn schon.
pub(super) fn create(path: &str, rules: &Descriptor) -> io::Result<Option<OwnedHandle>> {
    const TAKEN: i32 = 0xC000_0035_u32 as i32;
    let mut name = wide(path);
    let len = (name.len() - 1) * 2;
    let text = UNICODE_STRING {
        Length: len as u16,
        MaximumLength: len as u16 + 2,
        Buffer: name.as_mut_ptr(),
    };
    let about = ObjectAttributes {
        length: size_of::<ObjectAttributes>() as u32,
        root: std::ptr::null_mut(),
        name: &text,
        attributes: 0x40, // Groß- und Kleinschreibung egal
        security: rules.0,
        quality: std::ptr::null(),
    };
    let mut raw: HANDLE = std::ptr::null_mut();
    // SAFETY: `about` und alles, worauf es zeigt, lebt bis nach dem Aufruf. Bei
    // Erfolg gehört der Griff uns.
    unsafe {
        match NtCreateDirectoryObject(&mut raw, 0x000F_000F, &about) {
            TAKEN => Ok(None),
            status if status < 0 => {
                let code = RtlNtStatusToDosError(status);
                Err(io::Error::from_raw_os_error(code as i32))
            }
            _ => Ok(Some(OwnedHandle::from_raw_handle(raw))),
        }
    }
}

/// Die Angabe für `CreateProcess`, mit der ein Prozess und alles, was er startet,
/// den Ordner `name` benutzt.
pub(super) struct Attribute {
    list: Vec<usize>,
    _value: Box<Isolation>,
}

impl Attribute {
    pub fn new(name: &str) -> io::Result<Self> {
        // In den Kopfdateien von Windows heißt sie
        // `PROC_THREAD_ATTRIBUTE_BNO_ISOLATION`, beschrieben ist sie nicht.
        const BNO_ISOLATION: usize = 0x0002_0013;
        let mut value = Box::new(Isolation {
            enabled: 1,
            prefix: [0; 136],
        });
        let text = wide(name);
        value
            .prefix
            .get_mut(..text.len())
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?
            .copy_from_slice(&text);
        let mut size = 0;
        // SAFETY: Der erste Aufruf fragt nur nach der Größe, der zweite bekommt
        // eine Liste dieser Größe. `value` lebt so lange wie die Liste.
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
            let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
            let raw = list.as_mut_ptr().cast();
            check_bool(InitializeProcThreadAttributeList(raw, 1, 0, &mut size))?;
            let own = Self {
                list,
                _value: value,
            };
            check_bool(UpdateProcThreadAttribute(
                own.raw(),
                0,
                BNO_ISOLATION,
                std::ptr::from_ref(&*own._value).cast(),
                size_of::<Isolation>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            ))?;
            Ok(own)
        }
    }

    pub fn raw(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.list.as_ptr().cast_mut().cast()
    }
}

impl Drop for Attribute {
    fn drop(&mut self) {
        // SAFETY: Die Liste ist angelegt und wird nur hier freigegeben.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}

/// Solange dieser Wert lebt, bittet `CreateProcess` in diesem Prozess nur um
/// Lesen im gemeinsamen Ordner. Es verlangt sonst alle Rechte daran, die das Konto
/// der Agenten nicht hat und für den schon angelegten eigenen Ordner nicht
/// braucht. Rechte gewinnt der Prozess dadurch keine, ausgetauscht wird nur seine
/// eigene Frage.
pub(super) struct Modest {
    slot: *mut usize,
    before: usize,
}

impl Modest {
    pub fn ask() -> io::Result<Self> {
        // SAFETY: KernelBase ist in jedem Prozess geladen und bleibt es.
        let base = unsafe { GetModuleHandleW(wide("KernelBase.dll").as_ptr()) };
        if base.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `base` ist der Anfang eines geladenen Moduls.
        let slot = unsafe { import(base.cast(), b"NtOpenDirectoryObject") }
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        // SAFETY: `slot` zeigt in die Tabelle, `reading` hat dieselbe Form.
        let before = unsafe { put(slot, reading as *const () as usize)? };
        Ok(Self { slot, before })
    }
}

impl Drop for Modest {
    fn drop(&mut self) {
        // SAFETY: Derselbe Platz wie beim Austausch, mit dem alten Inhalt.
        let _ = unsafe { put(self.slot, self.before) };
    }
}

unsafe extern "system" fn reading(
    handle: *mut HANDLE,
    access: u32,
    about: *const ObjectAttributes,
) -> i32 {
    const EVERYTHING: u32 = 0xF;
    const READING: u32 = 0x3;
    let access = if access == EVERYTHING {
        READING
    } else {
        access
    };
    // SAFETY: Reicht die Angaben des Aufrufers unverändert weiter.
    unsafe { NtOpenDirectoryObject(handle, access, about) }
}

/// Der Platz in der Tabelle des Moduls, über den es `name` aus einem anderen aufruft.
///
/// # Safety
/// `base` muss der Anfang eines geladenen 64-Bit-Moduls sein.
unsafe fn import(base: *const u8, name: &[u8]) -> Option<*mut usize> {
    // SAFETY: Aufbau laut PE-Format, die Listen enden mit einem leeren Eintrag.
    unsafe {
        let number = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
        let header = number(0x3C);
        let mut module = number(header + 24 + 112 + 8);
        while number(module + 12) != 0 {
            let (names, slots) = (number(module), number(module + 16));
            for i in 0.. {
                let entry = base.add(names + i * 8).cast::<u64>().read_unaligned();
                if entry == 0 {
                    break;
                }
                // Das oberste Bit heißt: nach Nummer statt nach Name.
                if entry >> 63 == 0 {
                    let text = std::ffi::CStr::from_ptr(base.add(entry as usize + 2).cast());
                    if text.to_bytes() == name {
                        return Some(base.add(slots + i * 8).cast_mut().cast());
                    }
                }
            }
            module += 20;
        }
        None
    }
}

/// Schreibt `value` nach `slot` und liefert, was dort stand.
///
/// # Safety
/// `slot` muss in eine Tabelle dieses Prozesses zeigen, die niemand sonst gerade
/// benutzt.
unsafe fn put(slot: *mut usize, value: usize) -> io::Result<usize> {
    // SAFETY: Laut Vertrag gültig. Der Schutz der Seite gilt danach wie vorher.
    unsafe {
        let mut protection = 0;
        let size = size_of::<usize>();
        check_bool(VirtualProtect(
            slot.cast(),
            size,
            PAGE_READWRITE,
            &mut protection,
        ))?;
        let before = slot.replace(value);
        VirtualProtect(slot.cast(), size, protection, &mut protection);
        Ok(before)
    }
}

#[repr(C)]
struct Isolation {
    enabled: i32,
    prefix: [u16; 136],
}

#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: HANDLE,
    name: *const UNICODE_STRING,
    attributes: u32,
    security: *const std::ffi::c_void,
    quality: *const std::ffi::c_void,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateDirectoryObject(
        handle: *mut HANDLE,
        access: u32,
        about: *const ObjectAttributes,
    ) -> i32;
    fn NtOpenDirectoryObject(
        handle: *mut HANDLE,
        access: u32,
        about: *const ObjectAttributes,
    ) -> i32;
}
