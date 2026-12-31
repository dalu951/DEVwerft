//! Windows: eine Energieanforderung, die nur das Einschlafen aus Untätigkeit
//! verhindert. Windows löscht sie mit dem Prozess.

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired,
    PowerSetRequest, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

/// `POWER_REQUEST_CONTEXT_VERSION` aus `winnt.h`.
const VERSION: u32 = 0;

pub struct Request(HANDLE);

// Ein Handle gilt im ganzen Prozess, nicht nur in einem Thread.
unsafe impl Send for Request {}

impl Drop for Request {
    fn drop(&mut self) {
        // SAFETY: Das Handle gehört diesem Wert und ist noch offen.
        unsafe {
            PowerClearRequest(self.0, PowerRequestSystemRequired);
            CloseHandle(self.0);
        }
    }
}

pub fn lock() -> Result<Request, String> {
    let mut reason: Vec<u16> = "DEVwerft: Agenten arbeiten\0".encode_utf16().collect();
    let context = REASON_CONTEXT {
        Version: VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 {
            SimpleReasonString: reason.as_mut_ptr(),
        },
    };
    let failed = || std::io::Error::last_os_error().to_string();
    // SAFETY: `context` und `reason` leben länger als der Aufruf, Windows kopiert den Text.
    let handle = unsafe { PowerCreateRequest(&context) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(failed());
    }
    // SAFETY: Das Handle ist gerade entstanden.
    if unsafe { PowerSetRequest(handle, PowerRequestSystemRequired) } == 0 {
        let error = failed();
        // SAFETY: Danach benutzt es niemand mehr.
        unsafe { CloseHandle(handle) };
        return Err(error);
    }
    Ok(Request(handle))
}

pub fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` ist ein gültiger, beschreibbarer Wert.
    let known = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    // 0 heißt ohne Netzteil, 255 unbekannt.
    known && status.ACLineStatus == 0
}
