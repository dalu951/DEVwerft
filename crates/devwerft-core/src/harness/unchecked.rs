//! Claude Code prüft in „Selbstständig“ jeden Befehl vorher auf dem Server von
//! Anthropic. Mit einem fremden Modell gibt es diese Prüfung nicht: Tests,
//! Installationen und Commits fielen weg, und der Lauf galt als gescheitert.
//! Hier fängt stattdessen die Abschottung der App die Befehle auf, aber nur, wo
//! sie alle Grenzen hält. Sonst gilt „Vorsichtig“ (ADR-0067).

use std::path::Path;

use serde::Serialize;

use super::command::{Autonomy, HarnessCommand, HarnessKind};
use crate::models::HarnessEnv;
use crate::sandbox::{Fence, fence};

/// Ob „Selbstständig“ in einem Projekt auch Befehle umfasst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandAccess {
    Open,
    /// Es fehlt der volle Schutz auf diesem System.
    NeedsProtection,
    /// Der Schutz ist für dieses Projekt ausgeschaltet.
    ProtectionOff,
}

pub fn command_access(harness: HarnessKind, env: &HarnessEnv, workdir: &Path) -> CommandAccess {
    if !unchecked(harness, env) {
        return CommandAccess::Open;
    }
    match fence(workdir) {
        Fence::Full => CommandAccess::Open,
        Fence::Partial => CommandAccess::NeedsProtection,
        Fence::Off => CommandAccess::ProtectionOff,
    }
}

/// Die Stufe, die wirklich gilt. Wer Aufträge für eine Stufe formuliert, fragt
/// hier nach, sonst verspricht er dem Agenten Befehle, die abgelehnt werden.
pub fn effective_autonomy(
    harness: HarnessKind,
    wanted: Autonomy,
    env: &HarnessEnv,
    workdir: &Path,
) -> Autonomy {
    if wanted == Autonomy::Autonomous
        && command_access(harness, env, workdir) != CommandAccess::Open
    {
        Autonomy::Careful
    } else {
        wanted
    }
}

/// Fehlt Claude Code mit diesem Modell seine Prüfung? Claude-Modelle hinter
/// einem fremden Zugang behalten sie, dort kann der Zugang sie durchreichen.
fn unchecked(harness: HarnessKind, env: &HarnessEnv) -> bool {
    harness == HarnessKind::Claude
        && env.guesses_cost()
        && !env
            .get("ANTHROPIC_MODEL")
            .is_some_and(|model| model.to_ascii_lowercase().contains("claude"))
}

/// Was sich am Start ändert, wenn die Prüfung fehlt.
pub(super) struct Replacement {
    pub args: Vec<String>,
    /// Befehle sind frei, die Abschottung muss sie auffangen.
    pub fenced: bool,
    /// Claude Code fragt vor jedem Befehl nach (ADR-0026).
    pub asks: bool,
}

pub(super) fn replacement(command: &HarnessCommand) -> Option<Replacement> {
    if !unchecked(command.harness, &command.env) {
        return None;
    }
    let mut args = command.args.clone();
    // Nur die Option hinter `-p <aufgabe>`, nie Text aus der Aufgabe selbst.
    let at = 2 + args
        .get(2..)?
        .iter()
        .position(|a| a == "--permission-mode")?;
    let mode = args.get_mut(at + 1).filter(|mode| *mode == "auto")?;
    // Dateien prüft Claude Code in diesem Modus selbst: nur im Projekt und nie
    // Einstellungen, aus denen später Befehle werden.
    *mode = "acceptEdits".into();
    let fenced = fence(&command.workdir) == Fence::Full;
    if fenced {
        args.insert(at + 2, "--allowedTools=Bash,WebFetch".into());
    }
    let asks = args[2..].iter().any(|a| a == "--permission-prompt-tool");
    Some(Replacement { args, fenced, asks })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(url: &str, model: &str) -> HarnessEnv {
        let mut env = HarnessEnv::default();
        env.put("ANTHROPIC_BASE_URL", url);
        env.put("ANTHROPIC_MODEL", model);
        env
    }

    /// Wie `build_command_with` ihn baut, in Kurzform.
    fn command(task: &str, mode: &str, env: &HarnessEnv) -> HarnessCommand {
        let args = ["-p", task, "--verbose", "--permission-mode", mode];
        HarnessCommand {
            harness: HarnessKind::Claude,
            program: "claude",
            args: args.map(String::from).to_vec(),
            workdir: std::env::temp_dir(),
            env: env.clone(),
            stdin: None,
            acp: None,
            codex: None,
            fallback: None,
            read_only: false,
            reads: Vec::new(),
        }
    }

    #[test]
    fn nur_fremde_modelle_in_claude_code_sind_ungeprueft() {
        let own = env("http://10.0.0.2:8000", "qwen3-coder");
        assert!(unchecked(HarnessKind::Claude, &own));
        assert!(!unchecked(HarnessKind::Qwen, &own));
        assert!(!unchecked(HarnessKind::Claude, &HarnessEnv::default()));
        for (url, model) in [
            ("https://api.anthropic.com", "qwen3-coder"),
            ("https://gateway.example", "anthropic/Claude-Sonnet-5"),
        ] {
            assert!(!unchecked(HarnessKind::Claude, &env(url, model)), "{url}");
        }
    }

    #[test]
    fn nur_rueckfragen_zaehlen_nicht_die_eingabe_ueber_stdin() {
        let own = env("http://10.0.0.2:8000", "qwen3-coder");
        // Bilder kommen auch ohne Rückfragen über stdin (ADR-0065).
        let mut images = command("--permission-prompt-tool", "auto", &own);
        images.stdin = Some("{}".into());
        assert!(!replacement(&images).unwrap().asks);
        images
            .args
            .extend(["--permission-prompt-tool".into(), "stdio".into()]);
        assert!(replacement(&images).unwrap().asks);
    }

    #[test]
    fn ohne_abschottung_bleiben_befehle_gesperrt() {
        let own = env("http://10.0.0.2:8000", "qwen3-coder");
        let out = replacement(&command("Los", "auto", &own)).unwrap();
        assert!(!out.fenced);
        let args = out.args.join(" ");
        assert!(args.contains("--permission-mode acceptEdits"), "{args}");
        assert!(!args.contains("--allowedTools"), "{args}");
        let dir = std::env::temp_dir();
        assert_eq!(
            effective_autonomy(HarnessKind::Claude, Autonomy::Autonomous, &own, &dir),
            Autonomy::Careful
        );
        assert_eq!(
            effective_autonomy(HarnessKind::Claude, Autonomy::ReadOnly, &own, &dir),
            Autonomy::ReadOnly
        );
    }

    #[test]
    fn andere_stufen_und_der_auftrag_bleiben_unveraendert() {
        let own = env("http://10.0.0.2:8000", "qwen3-coder");
        for mode in ["acceptEdits", "default"] {
            assert!(replacement(&command("Los", mode, &own)).is_none());
        }
        let task = "--permission-mode";
        let out = replacement(&command(task, "auto", &own)).unwrap();
        assert_eq!(out.args[1], task);
        assert_eq!(out.args[2], "--verbose");
    }
}
