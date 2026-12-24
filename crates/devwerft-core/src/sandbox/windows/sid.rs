//! Kennungen (SIDs) von Konten und Freigaben.

use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows_sys::Win32::Security::{
    GetLengthSid, GetTokenInformation, LookupAccountNameW, PSID, TOKEN_GROUPS,
    TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER, TokenLogonSid, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::super::policy::Access;
use super::{check_bool, wide};

/// Eine Kennung im eigenen Speicher. `u32`, damit die Ausrichtung stimmt.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Sid(Vec<u32>);

impl Sid {
    /// # Safety
    /// `raw` muss auf eine gültige Kennung zeigen.
    unsafe fn copy(raw: PSID) -> Self {
        // SAFETY: Laut Vertrag gültig; eine Kennung ist immer ein Vielfaches
        // von vier Byte lang.
        unsafe {
            let words = GetLengthSid(raw) as usize / 4;
            let mut data = vec![0u32; words];
            std::ptr::copy_nonoverlapping(raw.cast::<u32>(), data.as_mut_ptr(), words);
            Self(data)
        }
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let mut raw: PSID = std::ptr::null_mut();
        // SAFETY: Bei Erfolg zeigt `raw` auf eine Kennung, die wir freigeben.
        unsafe {
            check_bool(ConvertStringSidToSidW(wide(text).as_ptr(), &mut raw))?;
            let sid = Self::copy(raw);
            LocalFree(raw);
            Ok(sid)
        }
    }

    pub fn text(&self) -> io::Result<String> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: Bei Erfolg zeigt `raw` auf einen Text mit abschließender Null.
        unsafe {
            check_bool(ConvertSidToStringSidW(self.raw(), &mut raw))?;
            let len = (0..).take_while(|i| *raw.add(*i) != 0).count();
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
            LocalFree(raw.cast());
            Ok(text)
        }
    }

    pub fn raw(&self) -> PSID {
        self.0.as_ptr().cast_mut().cast()
    }

    /// Kennung für den Zugriff auf `path`. Immer dieselbe, damit einmal
    /// gesetzte Rechte beim nächsten Lauf wieder gelten.
    pub fn of_grant(path: &Path, access: Access) -> io::Result<Self> {
        let kind = match access {
            Access::Read => "lesen",
            Access::Write => "schreiben",
        };
        // Windows unterscheidet Groß- und Kleinschreibung nicht.
        Self::derived(kind, &path.to_string_lossy().to_lowercase())
    }

    /// Kennung für einen Platz von Git Bash, den nur ein Lauf auf einmal hat.
    pub fn of_place(path: &Path) -> io::Result<Self> {
        Self::derived("platz", &path.to_string_lossy().to_lowercase())
    }

    /// Kennung für den Ordner, in dem ein Lauf benannte Objekte anlegt.
    pub fn of_space(name: &str) -> io::Result<Self> {
        Self::derived("objekte", name)
    }

    /// Kennung, die jeder Lauf hat. Sie öffnet nur die Eigenschaften der Ordner
    /// auf dem Weg zu einem erlaubten.
    pub fn of_path_names() -> io::Result<Self> {
        Self::derived("weg", "")
    }

    fn derived(kind: &str, of: &str) -> io::Result<Self> {
        let hash = Sha256::digest(format!("devwerft\0{kind}\0{of}"));
        let part = |i: usize| u32::from_be_bytes([0, 1, 2, 3].map(|b| hash[i * 4 + b]));
        Self::parse(&format!(
            "S-1-5-21-{}-{}-{}-{}",
            part(0),
            part(1),
            part(2),
            part(3)
        ))
    }

    /// Konto oder Gruppe dieses Rechners.
    pub fn of_account(name: &str) -> io::Result<Self> {
        let mut sid = [0u32; 32];
        let mut domain = [0u16; 256];
        let (mut sid_len, mut domain_len, mut kind) = (128u32, 256u32, 0);
        // SAFETY: Alle Puffer sind so groß wie angegeben.
        unsafe {
            check_bool(LookupAccountNameW(
                std::ptr::null(),
                wide(name).as_ptr(),
                sid.as_mut_ptr().cast(),
                &mut sid_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                &mut kind,
            ))?;
            Ok(Self::copy(sid.as_mut_ptr().cast()))
        }
    }

    /// Der Nutzer, dem dieser Prozess gehört.
    pub fn of_user() -> io::Result<Self> {
        let token = Token::own(TOKEN_QUERY)?;
        let info = token.info(TokenUser)?;
        // SAFETY: Windows legt an den Anfang ein `TOKEN_USER`, das in den
        // Puffer zeigt.
        unsafe { Ok(Self::copy((*info.as_ptr().cast::<TOKEN_USER>()).User.Sid)) }
    }

    /// Kennung dieser Anmeldung. Jeder Lauf hat eine eigene.
    pub fn of_logon(token: &Token) -> io::Result<Self> {
        let info = token.info(TokenLogonSid)?;
        // SAFETY: wie oben, mit `TOKEN_GROUPS`; `GroupCount` ist geprüft.
        unsafe {
            let groups = &*info.as_ptr().cast::<TOKEN_GROUPS>();
            if groups.GroupCount == 0 {
                return Err(io::Error::other("Die Anmeldung hat keine Kennung."));
            }
            Ok(Self::copy(groups.Groups[0].Sid))
        }
    }
}

/// Zugangsmarke eines Prozesses.
pub(super) struct Token(pub HANDLE);

impl Token {
    pub fn own(rights: u32) -> io::Result<Self> {
        let mut raw: HANDLE = std::ptr::null_mut();
        // SAFETY: Der eigene Prozess ist immer gültig.
        unsafe { check_bool(OpenProcessToken(GetCurrentProcess(), rights, &mut raw))? };
        Ok(Self(raw))
    }

    /// `u64`, damit die Ausrichtung für Zeiger stimmt.
    pub fn info(&self, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
        let mut len = 0u32;
        // SAFETY: Der erste Aufruf fragt nur nach der Größe, der zweite bekommt
        // einen Puffer dieser Größe.
        unsafe {
            GetTokenInformation(self.0, class, std::ptr::null_mut(), 0, &mut len);
            let mut data = vec![0u64; (len as usize).div_ceil(8).max(1)];
            check_bool(GetTokenInformation(
                self.0,
                class,
                data.as_mut_ptr().cast(),
                len,
                &mut len,
            ))?;
            Ok(data)
        }
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: Der Griff gehört diesem Objekt.
        unsafe { CloseHandle(self.0) };
    }
}
