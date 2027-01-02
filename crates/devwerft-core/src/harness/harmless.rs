//! Was Codex tun darf, ohne dass die App jemanden fragt (ADR-0086).
//!
//! Damit Codex vor jedem Befehl nachfragt, fragt es auch vor `ls` und vor jeder
//! Dateiänderung. „Vorsichtig“ heißt aber: Dateien im Projekt ja, Befehle nur
//! mit Erlaubnis. Was darunter fällt, prüft die App selbst am Befehl. Codex'
//! eigene Einordnung taugt dafür nicht: Es nennt `rg x | tee datei` eine Suche.
//! Im Zweifel ist nichts harmlos, dann entscheidet der Mensch.

use std::path::{Component, Path, PathBuf};

/// Ordner, aus denen später Code oder Vorgaben ohne Rückfrage gelten.
/// Angeglichen an `trust::scan` (`AGENT_DIRS` und `.vscode`) sowie `.git` und `.cursor`.
const PROTECTED: [&str; 12] = [
    ".git",
    ".claude",
    ".claude-plugin",
    ".codex",
    ".gemini",
    ".qwen",
    ".kimi",
    ".kimi-code",
    ".opencode",
    ".agents",
    ".vscode",
    ".cursor",
];

/// Einzelne Konfigurationsdateien, die Agenten von selbst laden (`trust::scan`).
const PROTECTED_FILES: [&str; 3] = [".mcp.json", "opencode.json", "opencode.jsonc"];

/// Lange Optionen, deren Wert nach `=` eine Datei ist.
const FILE_OPTIONS: [&str; 5] = [
    "file",
    "files0-from",
    "exclude-from",
    "include-from",
    "ignore-file",
];

/// Schalter für `find`, die nichts starten, schreiben oder löschen.
const FIND: [&str; 13] = [
    "-name",
    "-iname",
    "-path",
    "-ipath",
    "-type",
    "-maxdepth",
    "-mindepth",
    "-size",
    "-mtime",
    "-not",
    "-o",
    "-a",
    "-print",
];

/// Der Befehl, wie ihn der Agent geschrieben hat: `/bin/bash -lc 'ls -la'` wird
/// zu `ls -la`.
pub(super) fn script(command: &str) -> Option<String> {
    let mut words = words(command)?.into_iter();
    let (shell, option, script) = (words.next()?, words.next()?, words.next()?);
    let shell = shell.strip_prefix("/usr").unwrap_or(&shell);
    let known = ["/bin/bash", "/bin/zsh", "/bin/sh", "bash", "zsh", "sh"].contains(&shell);
    (known && ["-lc", "-c"].contains(&option.as_str()) && words.next().is_none()).then_some(script)
}

/// Zerlegt eine Zeile, die Codex aus fertigen Argumenten zusammengesetzt hat.
fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => words.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\' | '$' | '`') => word.push(c),
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => word.get_or_insert_default().push(chars.next()?),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}

/// Ob ein Befehl, der in `cwd` läuft, nur liest, und zwar nur in `roots`.
pub(super) fn only_reads(script: &str, cwd: &Path, roots: &[&Path]) -> bool {
    let Some(commands) = commands(script) else {
        return false;
    };
    let in_roots = |word: &str| {
        let path = cwd.join(word);
        roots.iter().any(|root| lies_in(&path, root))
    };
    let near = |word: &str| {
        // `--file=../x` und `--file=link` sind keine freien Argumente, führen aber zu Dateien.
        if word.starts_with('-') {
            if word.contains('/') || word.contains("..") {
                return false;
            }
            if let Some((name, value)) = word
                .strip_prefix("--")
                .and_then(|long| long.split_once('='))
            {
                let is_file_opt = FILE_OPTIONS
                    .iter()
                    .any(|opt| !name.is_empty() && opt.starts_with(name));
                return !is_file_opt || in_roots(value);
            }
            if let Some((_, rest)) = word
                .strip_prefix('-')
                .filter(|s| !s.starts_with('-'))
                .and_then(|s| s.split_once('f'))
                .filter(|(_, rest)| !rest.is_empty())
            {
                return in_roots(rest);
            }
            return true;
        }
        in_roots(word)
    };
    // Ohne Angabe gilt der Ordner, in dem der Befehl läuft.
    near("")
        && !commands.is_empty()
        && commands.iter().all(|words| {
            words.split_first().is_some_and(|(program, args)| {
                args.iter().all(|arg| near(arg)) && reads_only(program, args)
            })
        })
}

/// Zerlegt eine Befehlszeile an `&&`, `||`, `|` und `;`. Bei allem, was die
/// Shell ersetzt, umleitet oder selbst ausführt, kommt nichts zurück.
fn commands(script: &str) -> Option<Vec<Vec<String>>> {
    let mut commands = vec![Vec::new()];
    let mut word: Option<String> = None;
    let mut chars = script.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' => commands.last_mut()?.extend(word.take()),
            '\'' | '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        end if end == c => break,
                        '$' | '`' | '\\' | '!' if c == '"' => return None,
                        inner if inner.is_control() => return None,
                        inner => word.push(inner),
                    }
                }
            }
            '&' | '|' | ';' => {
                let twice = c != ';' && chars.next_if_eq(&c).is_some();
                if c == '&' && !twice {
                    return None;
                }
                commands.last_mut()?.extend(word.take());
                commands.push(Vec::new());
            }
            // Auch Muster: `*` kann zu einer Datei werden, die wie ein Schalter heißt.
            c if c.is_alphanumeric() || "-_./,:=+@%^".contains(c) => {
                word.get_or_insert_default().push(c);
            }
            _ => return None,
        }
    }
    commands.last_mut()?.extend(word);
    commands.iter().all(|c| !c.is_empty()).then_some(commands)
}

fn reads_only(program: &str, args: &[String]) -> bool {
    let options = || args.iter().filter(|a| a.starts_with('-'));
    match program {
        "cat" | "head" | "tail" | "wc" | "nl" | "pwd" => true,
        // `-L`/`--dereference` folgt symbolischen Verweisen nach draußen.
        "ls" => options().all(|option| match option.strip_prefix("--") {
            Some(long) => {
                let name = long.split('=').next().unwrap_or_default();
                name.is_empty() || !"dereference".starts_with(name)
            }
            None => !option.contains('L'),
        }),
        // `-R`/`--dereference-recursive` (auch GNU-Präfixe wie `--deref`) folgt symbolischen Verweisen.
        "grep" => options().all(|option| match option.strip_prefix("--") {
            Some(long) => {
                let name = long.split('=').next().unwrap_or_default();
                name.is_empty() || !"dereference-recursive".starts_with(name)
            }
            None => !option.contains('R'),
        }),
        "rg" => options().all(|option| {
            // `--pre` startet ein Programm je Datei, `-z` fremde Entpacker,
            // `-L`/`--follow` folgt symbolischen Verweisen nach draußen.
            match option.strip_prefix("--") {
                Some(long) => {
                    let name = long.split('=').next().unwrap_or_default();
                    !["pre", "hostname-bin", "search-zip", "follow"].contains(&name)
                }
                None => !option.contains('z') && !option.contains('L'),
            }
        }),
        "find" => options().all(|option| FIND.contains(&option.as_str())),
        "sed" => match args {
            [quiet, lines, files @ ..] => {
                quiet == "-n"
                    && lines.strip_suffix('p').is_some_and(|lines| {
                        !lines.is_empty() && lines.chars().all(|c| c.is_ascii_digit() || c == ',')
                    })
                    && !files.iter().any(|f| f.starts_with('-'))
            }
            _ => false,
        },
        _ => false,
    }
}

/// Ob der Agent diese Datei in „Vorsichtig“ ändern darf.
pub(super) fn may_edit(path: &Path, workdir: &Path) -> bool {
    let path = workdir.join(path);
    let (Some(real), Some(root)) = (settled(&path), settled(workdir)) else {
        return false;
    };
    real.strip_prefix(&root).is_ok_and(|inner| {
        inner.components().next().is_some()
            && !inner.components().any(|part| {
                let part = part.as_os_str().to_string_lossy().to_ascii_lowercase();
                PROTECTED.contains(&part.as_str())
            })
            && !inner.file_name().is_some_and(|name| {
                let name = name.to_string_lossy().to_ascii_lowercase();
                PROTECTED_FILES.contains(&name.as_str())
            })
    })
}

pub(super) fn lies_in(path: &Path, dir: &Path) -> bool {
    match (settled(path), settled(dir)) {
        (Some(path), Some(dir)) => path.starts_with(dir),
        _ => false,
    }
}

/// Der Pfad ohne Verweise. Was es noch nicht gibt, hängt am nächsten Ordner,
/// den es gibt.
fn settled(path: &Path) -> Option<PathBuf> {
    // `a/../b` meint je nach Verweis etwas anderes.
    if path.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = dunce::canonicalize(at) {
            return Some(
                missing
                    .iter()
                    .rev()
                    .fold(real, |path, part| path.join(part)),
            );
        }
        // Ein Verweis ins Leere: Wer ihn beschreibt, legt das Ziel an.
        if at.is_symlink() {
            return None;
        }
        missing.push(at.file_name()?);
        at = at.parent()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packt_den_befehl_aus_seiner_huelle() {
        for (command, script_) in [
            ("/bin/bash -lc ls", "ls"),
            ("/bin/zsh -lc 'ls -la src'", "ls -la src"),
            (
                r#"/usr/bin/bash -lc "sh -c \"echo x > '/a b/c'\"""#,
                r#"sh -c "echo x > '/a b/c'""#,
            ),
            (r#"bash -lc 'echo '\''a'\'''"#, "echo 'a'"),
        ] {
            assert_eq!(script(command).as_deref(), Some(script_), "{command}");
        }
        for command in [
            "ls -la",
            "/tmp/bash -lc ls",
            "bash -lc ls -a",
            "bash -x ls",
            "bash -lc 'ls",
        ] {
            assert_eq!(script(command), None, "{command}");
        }
    }

    #[test]
    fn lesen_im_projekt_braucht_keine_erlaubnis() {
        let dir = tempfile::tempdir().unwrap();
        for command in [
            "ls",
            "ls -la src",
            "pwd && ls",
            "cat package.json | head -20",
            "rg --files; rg -n 'fn (main|test)' src",
            "grep -rn \"TODO: a\" src || ls",
            "sed -n 1,200p src/main.rs",
            "find src -name '*.rs' -type f",
            "nl -ba src/main.rs | tail -5",
            "rg --pretty x",
        ] {
            assert!(only_reads(command, dir.path(), &[dir.path()]), "{command}");
        }
    }

    #[test]
    fn alles_andere_entscheidet_der_mensch() {
        let dir = tempfile::tempdir().unwrap();
        for command in [
            "",
            "npm test",
            "rm -rf build",
            "ls && touch neu",
            "ls & rm x",
            "ls\nrm x",
            "cat a > b",
            "cat < a",
            "rg foo | tee ziel",
            "rg --pre ./boese foo",
            "rg --pre=./boese foo",
            "rg -zl foo",
            "rg foo *",
            "ls ~",
            "ls $HOME",
            "ls `rm x`",
            "cat \"$(rm x)\"",
            "cat a \\; rm x",
            "find . -name x -delete",
            "find . -exec rm x +",
            "find . -fprint ziel",
            "sed -i s/a/b/ datei",
            "sed -n 1,5w datei",
            "sed -n 1p -i datei",
            "git status",
            "./ls",
            "env ls",
            "X=1 ls",
            "ls &&",
            "ls /etc",
            "cat ../geheim",
            "grep --file=../geheim x",
            "grep -R foo src",
            "grep -Rn foo src",
            "grep -rR foo src",
            "grep --dereference-recursive foo src",
            "rg -L foo src",
            "rg -Ln foo src",
            "rg --follow foo src",
        ] {
            assert!(!only_reads(command, dir.path(), &[dir.path()]), "{command}");
        }
    }

    #[test]
    fn auch_anhaenge_darf_der_agent_lesen() {
        let (dir, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let command = format!("cat {}", files.path().join("plan.md").display());
        // Unter Windows trennt `\` die Ordner, dort fragt die App.
        assert_eq!(
            only_reads(&command, dir.path(), &[dir.path(), files.path()]),
            cfg!(unix)
        );
        assert!(!only_reads(&command, dir.path(), &[dir.path()]));
        assert!(!only_reads("ls", files.path(), &[dir.path()]));
    }

    #[test]
    fn dateien_nur_im_projekt_und_nie_an_geschuetzten_orten() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("src")).unwrap();
        for path in ["src/neu/a.rs", "a.txt", ".gitignore"] {
            assert!(may_edit(&root.join(path), root), "{path}");
            assert!(may_edit(Path::new(path), root), "{path}");
        }
        for path in [
            "",
            ".git/hooks/pre-commit",
            "teil/.GIT/config",
            ".claude/settings.json",
            ".claude-plugin/plugin.json",
            ".codex/config.toml",
            ".gemini/settings.json",
            ".qwen/settings.json",
            ".kimi/config.toml",
            ".kimi-code/mcp.json",
            ".opencode/opencode.json",
            ".agents/skills/x",
            ".vscode/tasks.json",
            ".cursor/rules/a.md",
            ".mcp.json",
            "opencode.json",
            "opencode.jsonc",
            "src/../../neben.txt",
        ] {
            assert!(!may_edit(&root.join(path), root), "{path}");
        }
        let elsewhere = tempfile::tempdir().unwrap();
        assert!(!may_edit(&elsewhere.path().join("a.txt"), root));
    }

    #[cfg(unix)]
    #[test]
    fn verweise_fuehren_nicht_hinaus() {
        use std::os::unix::fs::symlink;
        let (dir, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let root = dir.path();
        std::fs::write(elsewhere.path().join("geheim"), "x").unwrap();
        symlink(elsewhere.path(), root.join("raus")).unwrap();
        symlink(elsewhere.path().join("geheim"), root.join("link")).unwrap();
        symlink(elsewhere.path().join("fehlt"), root.join("leer")).unwrap();
        assert!(!may_edit(&root.join("raus/a.txt"), root));
        assert!(!may_edit(&root.join("leer"), root));
        assert!(!only_reads("cat raus/a.txt", root, &[root]));
        assert!(!only_reads("ls -la raus", root, &[root]));
        assert!(!only_reads("grep --file=link x", root, &[root]));
        assert!(!only_reads("grep --exclude-from=link x", root, &[root]));
        assert!(!only_reads("grep -flink x", root, &[root]));
        assert!(!only_reads("rg --file=link x", root, &[root]));
        assert!(!only_reads("rg --ignore-file=link x", root, &[root]));
        assert!(!only_reads("rg -flink x", root, &[root]));
    }
}
