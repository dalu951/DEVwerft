//! macOS: `caffeinate` gehört zum System. `-i` verhindert nur das Einschlafen
//! aus Untätigkeit, und mit `-w` endet es mit der App, auch nach einem Absturz.

use std::process::{Child, Stdio};

use crate::process::command;

pub struct Caffeinate(Child);

impl Drop for Caffeinate {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn lock() -> Result<Caffeinate, String> {
    command("/usr/bin/caffeinate")
        .args(["-i", "-w", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Caffeinate)
        .map_err(|err| err.to_string())
}

pub fn on_battery() -> bool {
    command("/usr/bin/pmset")
        .args(["-g", "batt"])
        .output()
        .is_ok_and(|out| from_battery(&String::from_utf8_lossy(&out.stdout)))
}

fn from_battery(report: &str) -> bool {
    report
        .lines()
        .next()
        .is_some_and(|line| line.contains("'Battery Power'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assertions() -> String {
        let out = command("/usr/bin/pmset")
            .args(["-g", "assertions"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn die_sperre_gilt_genau_so_lange_wie_der_wert() {
        let lock = lock().unwrap();
        let own = format!("pid {}(caffeinate)", lock.0.id());
        let mut seen = false;
        for _ in 0..50 {
            seen = assertions().contains(&own);
            if seen {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(seen, "{}", assertions());
        drop(lock);
        assert!(!assertions().contains(&own));
    }

    #[test]
    fn erkennt_den_akku() {
        assert!(from_battery(
            "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t80%; discharging;"
        ));
        assert!(!from_battery(
            "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t80%; charging;"
        ));
        assert!(!from_battery(""));
    }
}
