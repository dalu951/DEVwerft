//! macOS: Regeln für `sandbox-exec`. Wie bei den anderen Umsetzungen ist der
//! Benutzerordner gesperrt und nur Erlaubtes geöffnet. Bei Seatbelt gilt die
//! letzte passende Regel.

use std::collections::BTreeSet;
use std::path::Path;

use super::policy::{Access, Policy};
use crate::harness::HarnessKind;

/// Zeichenkette in der Regelsprache.
fn quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn matcher(path: &Path) -> String {
    let kind = if path.is_file() { "literal" } else { "subpath" };
    format!("({kind} {})", quote(path))
}

/// Ordner innerhalb einer Freigabe oder des Benutzerordners, in denen etwas
/// Geschütztes liegt. So lässt sich etwa `.git` auch außerhalb von `$HOME`
/// (z. B. unter `/Volumes`) nicht umbenennen.
fn holders(policy: &Policy) -> BTreeSet<&Path> {
    let kept = policy
        .protect
        .iter()
        .chain(&policy.guard)
        .chain(&policy.hide)
        .chain(&policy.veil);
    kept.flat_map(|path| path.ancestors().skip(1))
        .filter(|folder| {
            folder.parent().is_some()
                && (folder.starts_with(&policy.home)
                    || policy.grants.keys().any(|grant| folder.starts_with(grant)))
        })
        .collect()
}

/// `filtered`: Nach draußen geht es nur über den Filter der App auf diesem Rechner.
pub(super) fn profile(policy: &Policy, harness: Option<HarnessKind>, filtered: bool) -> String {
    let mut rules = vec![
        "(version 1)".to_string(),
        "(allow default)".into(),
        "(deny file-write*)".into(),
        "(allow file-write* (subpath \"/dev\") (subpath \"/private/tmp\") \
         (subpath \"/private/var/tmp\") (subpath \"/private/var/folders\"))"
            .into(),
        "(deny file-read* (subpath \"/Users\") (subpath \"/Volumes\"))".into(),
        format!("(deny file-read* (subpath {}))", quote(&policy.home)),
        // Namen auflösen ja, Inhalte nein.
        "(allow file-read-metadata)".into(),
        // Keine fremden Programme steuern oder außerhalb starten.
        "(deny appleevent-send)".into(),
        "(deny mach-lookup (global-name \"com.apple.coreservices.launchservicesd\"))".into(),
        // SSH-Agent, Docker und andere Dienste.
        "(deny network-outbound (remote unix-socket))".into(),
        "(allow network-outbound (subpath \"/private/var/folders\"))".into(),
    ];
    for (path, access) in &policy.grants {
        rules.push(format!("(allow file-read* {})", matcher(path)));
        rules.push(match access {
            Access::Write => format!("(allow file-write* {})", matcher(path)),
            Access::Read => format!("(deny file-write* {})", matcher(path)),
        });
    }
    for path in policy.protect.iter().chain(&policy.guard) {
        rules.push(format!("(deny file-write* {})", matcher(path)));
    }
    for path in policy.hide.iter().chain(&policy.veil) {
        rules.push(format!("(deny file-read* file-write* {})", matcher(path)));
    }
    // Die Regeln hängen am Namen: Ließe sich `.git` umbenennen, wären die Hooks
    // darin unter dem neuen Namen offen.
    for folder in holders(policy) {
        rules.push(format!(
            "(deny file-write-unlink (literal {}))",
            quote(folder)
        ));
    }
    if filtered {
        // Auch keine Namensauflösung: Über Anfragen nach Namen ließe sich
        // ebenfalls etwas verschicken. Der Filter löst sie selbst auf.
        rules.push("(deny network-outbound)".into());
        rules.push("(allow network-outbound (remote ip \"localhost:*\"))".into());
        rules.push("(deny mach-lookup (global-name \"com.apple.dnssd.service\"))".into());
    } else {
        // Nicht oben für alle: Eine Regel mit Pfad gilt auch dann noch, wenn
        // danach eine ohne Pfad alles verbietet.
        rules.push("(allow network-outbound (literal \"/private/var/run/mDNSResponder\"))".into());
    }
    if matches!(
        harness,
        Some(HarnessKind::Claude | HarnessKind::Antigravity)
    ) {
        // Beide legen ihre Anmeldung im Schlüsselbund ab. Einträge
        // anderer Programme schützt macOS weiter mit einer Rückfrage.
        rules.push(format!(
            "(allow file-read* file-write* (subpath {}))",
            quote(&policy.home.join("Library/Keychains"))
        ));
    } else {
        rules.push(
            "(deny mach-lookup (global-name \"com.apple.SecurityServer\") \
             (global-name \"com.apple.securityd.xpc\"))"
                .into(),
        );
    }
    rules.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn sperrt_den_benutzerordner_und_oeffnet_nur_erlaubtes() {
        let policy = Policy {
            home: "/Users/u".into(),
            workdir: "/Users/u/a\"b".into(),
            grants: BTreeMap::from([
                ("/Users/u/.nvm".into(), Access::Read),
                ("/Users/u/a\"b".into(), Access::Write),
            ]),
            protect: vec!["/Users/u/a\"b/.git/hooks".into()],
            guard: vec![],
            hide: vec!["/Users/u/.ssh".into()],
            scratch: vec![],
            veil: None,
        };
        let text = profile(&policy, None, false);
        assert!(!text.contains("(deny network-outbound)"));
        let filtered = profile(&policy, None, true);
        assert!(filtered.contains("(deny network-outbound)"));
        assert!(text.contains("mDNSResponder") && !filtered.contains("mDNSResponder"));
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle}: {text}"))
        };
        assert!(
            at("(deny file-read* (subpath \"/Users/u\"))")
                < at("(allow file-read* (subpath \"/Users/u/.nvm\"))")
        );
        assert!(
            at("(allow file-write* (subpath \"/Users/u/a\\\"b\"))")
                < at("(deny file-write* (subpath \"/Users/u/a\\\"b/.git/hooks\"))")
        );
        at("(deny file-read* file-write* (subpath \"/Users/u/.ssh\"))");
        at("(deny file-write-unlink (literal \"/Users/u/a\\\"b/.git\"))");
        at("com.apple.SecurityServer");
        for harness in [HarnessKind::Claude, HarnessKind::Antigravity] {
            assert!(profile(&policy, Some(harness), false).contains("Library/Keychains"));
        }
    }

    #[test]
    fn schuetzt_elternordner_auch_ausserhalb_des_benutzerordners() {
        let policy = Policy {
            home: "/Users/u".into(),
            workdir: "/Volumes/Arbeit/proj".into(),
            grants: BTreeMap::from([("/Volumes/Arbeit/proj".into(), Access::Write)]),
            protect: vec!["/Volumes/Arbeit/proj/.git/hooks".into()],
            guard: vec!["/Volumes/Arbeit/proj/.git/config".into()],
            hide: vec![],
            scratch: vec![],
            veil: Some("/Volumes/Arbeit/proj/data".into()),
        };
        let text = profile(&policy, None, false);
        assert!(text.contains("(deny file-write* (subpath \"/Volumes/Arbeit/proj/.git/config\"))"));
        assert!(text.contains("(deny file-write-unlink (literal \"/Volumes/Arbeit/proj/.git\"))"));
        assert!(text.contains("(deny file-write-unlink (literal \"/Volumes/Arbeit/proj\"))"));
        assert!(!text.contains("(deny file-write-unlink (literal \"/Volumes/Arbeit\"))"));
        assert!(!text.contains("(deny file-write-unlink (literal \"/Volumes\"))"));
        assert!(!text.contains("(deny file-write-unlink (literal \"/\"))"));
    }
}
