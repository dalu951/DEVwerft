//! Die Shell für nachgestellte Agenten. Unter Windows bringt Git sie mit,
//! meist ohne dass sie im Suchpfad steht.

use std::path::Path;
use std::process::Command;

pub fn sh() -> &'static str {
    if !cfg!(windows) {
        return "sh";
    }
    let out = Command::new("git").arg("--exec-path").output().unwrap();
    let path = String::from_utf8(out.stdout).unwrap();
    // <Git>/mingw64/libexec/git-core
    let root = Path::new(path.trim()).ancestors().nth(3).unwrap();
    let shell = root.join("usr/bin/sh");
    assert!(shell.with_extension("exe").is_file(), "{}", shell.display());
    Box::leak(shell.display().to_string().into_boxed_str())
}
