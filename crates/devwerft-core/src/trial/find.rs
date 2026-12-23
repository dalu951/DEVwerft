//! Sucht einen Browser, der sich fernsteuern lässt. Alle auf Chromium
//! aufbauenden sprechen dasselbe Protokoll; Edge gehört zu Windows.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Namen im Suchpfad (Linux).
const NAMES: [&str; 8] = [
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "microsoft-edge-stable",
    "microsoft-edge",
    "brave-browser",
    "vivaldi-stable",
];
/// Unter „Programme“ (macOS).
const MAC: [&str; 5] = [
    "Google Chrome.app/Contents/MacOS/Google Chrome",
    "Chromium.app/Contents/MacOS/Chromium",
    "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "Brave Browser.app/Contents/MacOS/Brave Browser",
    "Vivaldi.app/Contents/MacOS/Vivaldi",
];
const WINDOWS: [&str; 4] = [
    "Google\\Chrome\\Application\\chrome.exe",
    "Chromium\\Application\\chrome.exe",
    "Microsoft\\Edge\\Application\\msedge.exe",
    "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
];

/// Browser in der Reihenfolge, in der sie versucht werden. Zuerst die des
/// Nutzers, denn sie halten sich selbst aktuell; danach der nachgeladene.
pub fn find_browser(own: Option<&Path>) -> Vec<PathBuf> {
    let mut found = installed(&|name| env::var_os(name));
    found.extend(own.and_then(super::fetch::fetched));
    found
}

fn installed(var: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let candidates: Vec<PathBuf> = if cfg!(windows) {
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(|name| var(name))
            .flat_map(|dir| WINDOWS.map(|p| PathBuf::from(&dir).join(p)))
            .collect()
    } else if cfg!(target_os = "macos") {
        let home = var("HOME").map(|h| PathBuf::from(h).join("Applications"));
        [Some(PathBuf::from("/Applications")), home]
            .into_iter()
            .flatten()
            .flat_map(|dir| MAC.map(|p| dir.join(p)))
            .collect()
    } else {
        let path = var("PATH").unwrap_or_default();
        let dirs: Vec<PathBuf> = env::split_paths(&path)
            .filter(|d| d.is_absolute())
            .collect();
        NAMES
            .iter()
            .filter_map(|name| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()))
            .collect()
    };
    candidates.into_iter().filter(|p| p.is_file()).collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn findet_browser_im_suchpfad_in_fester_reihenfolge() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["brave-browser", "chromium", "firefox"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let path = dir.path().as_os_str().to_os_string();
        let found = installed(&|name| (name == "PATH").then(|| path.clone()));
        assert_eq!(
            found,
            [
                dir.path().join("chromium"),
                dir.path().join("brave-browser")
            ]
        );
        assert!(installed(&|_| None).is_empty());
    }
}
