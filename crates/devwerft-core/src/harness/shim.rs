//! Programme aus npm finden. Unter Windows legt npm dafür `.cmd`-Dateien an, und
//! die laufen über `cmd.exe`: Zeilenumbrüche sind dort nicht möglich, bei 8191
//! Zeichen ist Schluss, und Text aus Aufträgen könnte Befehle auslösen. Deshalb
//! startet DEVwerft, was in der Datei steht, direkt (ADR-0061).

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

/// Ein Programm samt den Argumenten, die vor allen anderen stehen müssen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Program {
    pub name: String,
    lead: Vec<String>,
}

impl Program {
    fn plain(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            lead: Vec::new(),
        }
    }

    /// Die vollständigen Argumente für einen Start mit `args`.
    pub fn args(&self, args: impl IntoIterator<Item = String>) -> Vec<String> {
        self.lead.iter().cloned().chain(args).collect()
    }
}

/// Wie `program` auf diesem System zu starten ist.
pub(crate) fn resolve(program: &str) -> Program {
    match std::env::var_os("PATH") {
        Some(path) if cfg!(windows) => resolve_in(program, &path),
        _ => Program::plain(program),
    }
}

/// Wie [`resolve`], aber nur in diesem Ordner.
pub(crate) fn resolve_at(program: &str, dir: &Path) -> Program {
    if cfg!(windows) {
        let found = resolve_in(program, dir.as_os_str());
        if found.name != program {
            return found;
        }
    }
    Program::plain(dir.join(program).display().to_string())
}

/// Der erste Ordner im Suchpfad entscheidet, wie im Terminal des Nutzers.
fn resolve_in(program: &str, path: &OsStr) -> Program {
    // Relative Einträge hingen vom Ordner ab, in dem die App gerade läuft.
    for dir in std::env::split_paths(path).filter(|dir| dir.is_absolute()) {
        // Ohne dem Verweis zu folgen: Programme aus dem Store sind Verweise,
        // die sich nur starten, aber nicht öffnen lassen.
        if dir
            .join(format!("{program}.exe"))
            .symlink_metadata()
            .is_ok()
        {
            return Program::plain(program);
        }
        // Composer und Ruby legen solche an. Einzeilige Argumente nimmt Rust
        // dafür sicher an, mehrzeilige lehnt es ab.
        let batch = dir.join(format!("{program}.bat"));
        if batch.is_file() {
            return Program::plain(batch.display().to_string());
        }
        let shim = dir.join(format!("{program}.cmd"));
        if let (Ok(raw), Some(dir)) = (std::fs::read(&shim), shim.parent()) {
            return target(&String::from_utf8_lossy(&raw), dir)
                .unwrap_or_else(|| Program::plain(shim.display().to_string()));
        }
    }
    Program::plain(program)
}

/// Macht aus zwei Windows-Fehlern beim Start eines Agenten etwas, das weiterhilft.
/// Rust lehnt Zeilenumbrüche für `.cmd`-Dateien ab, weil `cmd.exe` sie nicht
/// sicher annimmt. Dabei bleibt es.
pub(super) fn explain(err: io::Error, program: &Program) -> io::Error {
    /// `ERROR_FILENAME_EXCED_RANGE`: Die Befehlszeile ist länger als erlaubt.
    const TOO_LONG: i32 = 206;
    let script = [".cmd", ".bat"]
        .iter()
        .any(|end| program.name.to_ascii_lowercase().ends_with(end));
    if script && err.kind() == io::ErrorKind::InvalidInput {
        return io::Error::new(
            err.kind(),
            format!(
                "{} ist ein eigenes Startskript und kann keine mehrzeiligen Aufträge annehmen. \
                 Installiere den Agenten mit npm oder dem Installationsprogramm des Herstellers.",
                program.name
            ),
        );
    }
    if cfg!(windows) && err.raw_os_error() == Some(TOO_LONG) {
        return io::Error::new(
            io::ErrorKind::ArgumentListTooLong,
            "Der Auftrag ist zu lang für Windows. Kürze ihn, oder lege den Text als Datei ins \
             Projekt und verweise darauf.",
        );
    }
    err
}

/// Was eine von npm oder pnpm erzeugte `.cmd`-Datei startet. `None`, wenn sie
/// anders aussieht als erwartet.
fn target(text: &str, dir: &Path) -> Option<Program> {
    let line = text.lines().rfind(|l| l.trim_end().ends_with("%*"))?;
    // npm schreibt den Aufruf hinter `... title %COMSPEC% & `.
    let call = line.rsplit(" & ").next()?;
    let mut words = words(call.trim_end().strip_suffix("%*")?)
        .into_iter()
        .map(|word| place(&word, dir));
    let first = words.next()??;
    let lead: Vec<String> = words.collect::<Option<_>>()?;
    if first.to_ascii_lowercase().ends_with(".exe") {
        return Some(Program { name: first, lead });
    }
    let node = first == "node" || (first == PROG && text.contains("_prog=node\""));
    if !node || lead.is_empty() {
        return None;
    }
    let own: PathBuf = dir.join("node.exe");
    Some(Program {
        name: if own.is_file() {
            own.display().to_string()
        } else {
            "node".into()
        },
        lead,
    })
}

const PROG: &str = "%_prog%";

/// Setzt den Ordner der Datei ein. Andere Variablen kennen wir nicht.
fn place(word: &str, dir: &Path) -> Option<String> {
    if word == PROG {
        return Some(word.into());
    }
    let word = ["%dp0%\\", "%~dp0\\", "%~dp0"]
        .iter()
        .find_map(|start| word.strip_prefix(start))
        .map_or_else(
            || word.to_string(),
            |rest| format!("{}\\{rest}", dir.display()),
        );
    // Das Ersatzzeichen steht für etwas, das kein UTF-8 war.
    (!word.contains(['%', char::REPLACEMENT_CHARACTER])).then_some(word)
}

fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So schreibt npm die Dateien (Paket `cmd-shim`).
    fn npm(call: &str) -> String {
        format!(
            "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\n\
             SETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  \
             SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  \
             SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || \
             title %COMSPEC% & {call} %*\r\n"
        )
    }

    fn found(text: &str) -> Option<(String, Vec<String>)> {
        target(text, Path::new("C:\\npm")).map(|p| (p.name, p.lead))
    }

    #[test]
    fn npm_dateien_fuehren_zum_skript() {
        let text = npm(r#""%_prog%"  "%dp0%\node_modules\@openai\codex\bin\codex.js""#);
        let script = r"C:\npm\node_modules\@openai\codex\bin\codex.js";
        assert_eq!(found(&text), Some(("node".into(), vec![script.into()])));

        let text = npm(r#""%_prog%" --no-warnings=DEP0040 "%dp0%\g\index.js""#);
        assert_eq!(
            found(&text).unwrap().1,
            ["--no-warnings=DEP0040", r"C:\npm\g\index.js"]
        );
    }

    #[test]
    fn programme_ohne_node_starten_direkt() {
        let text = "@ECHO off\r\nCALL :find_dp0\r\n\"%dp0%\\c d\\claude.exe\"   %*\r\n";
        assert_eq!(
            found(text),
            Some((r"C:\npm\c d\claude.exe".into(), Vec::new()))
        );
    }

    #[test]
    fn pnpm_dateien_fuehren_zum_skript() {
        let text = "@SETLOCAL\r\n@IF EXIST \"%~dp0\\node.exe\" (\r\n  \"%~dp0\\node.exe\"  \
                    \"%~dp0\\5\\cli.js\" %*\r\n) ELSE (\r\n  node  \"%~dp0\\5\\cli.js\" %*\r\n)\r\n";
        assert_eq!(
            found(text),
            Some(("node".into(), vec![r"C:\npm\5\cli.js".into()]))
        );
    }

    #[test]
    fn unbekanntes_bleibt_wie_es_ist() {
        for text in [
            "",
            "python \"%~dp0\\x.py\" %*",
            "node %SKRIPT% %*",
            "node %*",
            "\"%_prog%\" \"%dp0%\\x.js\" %*",
            "node \"%~dp0\\M\u{fffd}ller\\x.js\" %*",
        ] {
            assert_eq!(found(text), None, "{text}");
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.cmd"), "echo %*").unwrap();
        let get = |name| resolve_in(name, dir.path().as_os_str());
        let file = dir.path().join("a.cmd");
        assert_eq!(get("a"), Program::plain(file.display().to_string()));
        assert_eq!(get("fehlt"), Program::plain("fehlt"));
        std::fs::write(dir.path().join("a.cmd"), npm(r#""%_prog%" "%dp0%\a.js""#)).unwrap();
        std::fs::write(dir.path().join("node.exe"), "").unwrap();
        let own = get("a");
        assert!(own.name.ends_with("node.exe"), "{own:?}");
        assert_eq!(own.args(["x".to_string()]).len(), 2);
        let batch = dir.path().join("composer.bat");
        std::fs::write(&batch, "@php \"%~dp0composer.phar\" %*").unwrap();
        assert_eq!(get("composer"), Program::plain(batch.display().to_string()));
        std::fs::write(dir.path().join("a.exe"), "").unwrap();
        assert_eq!(get("a"), Program::plain("a"));
    }

    #[test]
    fn relative_ordner_im_suchpfad_zaehlen_nicht() {
        let path = std::env::join_paths(["", ".", "src"]).unwrap();
        assert_eq!(resolve_in("a", &path), Program::plain("a"));
    }

    #[test]
    fn fehler_beim_start_sind_verstaendlich() {
        let refused = || io::Error::new(io::ErrorKind::InvalidInput, "batch file arguments");
        let own = explain(refused(), &Program::plain(r"C:\x\claude.CMD"));
        assert!(own.to_string().contains("eigenes Startskript"), "{own}");
        let other = explain(refused(), &Program::plain("claude"));
        assert_eq!(other.to_string(), "batch file arguments");
        let missing = explain(
            io::Error::from(io::ErrorKind::NotFound),
            &Program::plain("claude.cmd"),
        );
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }
}
