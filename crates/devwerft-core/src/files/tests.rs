use std::fs;

use super::*;

fn project() -> (tempfile::TempDir, ProjectFiles) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("target")).unwrap();
    fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
    fs::write(root.join("README.md"), "# Demo\nHallo Welt\n").unwrap();
    fs::write(
        root.join("src/main.rs"),
        "fn main() {\n    println!(\"Hallo\");\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("src/deep/lib.rs"),
        "pub fn hallo_welt() {}\n// hallo\n",
    )
    .unwrap();
    fs::write(root.join("target/out.rs"), "Hallo aus dem Build\n").unwrap();
    fs::write(root.join("debug.log"), "Hallo im Log\n").unwrap();
    fs::write(root.join(".git/config"), "[core]\n").unwrap();
    fs::write(root.join("bild.png"), [0x89, b'P', b'N', b'G', 0, 0, 1]).unwrap();
    let files = ProjectFiles::open(root).unwrap();
    (dir, files)
}

#[test]
fn list_sorts_dirs_first_marks_ignored_and_hides_git() {
    let (_dir, files) = project();
    let entries = files.list("").unwrap();
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "src",
            "target",
            ".gitignore",
            "bild.png",
            "debug.log",
            "README.md"
        ]
    );
    let target = entries.iter().find(|e| e.name == "target").unwrap();
    assert!(target.dir && target.ignored);
    assert!(
        entries
            .iter()
            .find(|e| e.name == "debug.log")
            .unwrap()
            .ignored
    );
    assert!(
        !entries
            .iter()
            .find(|e| e.name == "README.md")
            .unwrap()
            .ignored
    );

    let nested = files.list("src").unwrap();
    assert_eq!(nested[0].path, "src/deep");
    assert_eq!(nested[1].path, "src/main.rs");
}

#[test]
fn all_files_skips_ignored_and_git() {
    let (_dir, files) = project();
    let all = files.all_files(100);
    assert_eq!(
        all,
        [
            ".gitignore",
            "README.md",
            "bild.png",
            "src/deep/lib.rs",
            "src/main.rs"
        ]
    );
    assert_eq!(files.all_files(2).len(), 2);
}

#[test]
fn paths_outside_the_project_are_rejected() {
    let (_dir, files) = project();
    assert!(matches!(
        files.read("../etc/passwd"),
        Err(FilesError::InvalidPath(_))
    ));
    assert!(matches!(
        files.read("/etc/passwd"),
        Err(FilesError::InvalidPath(_))
    ));
    assert!(matches!(
        files.write(".git/config", "x", None),
        Err(FilesError::InvalidPath(_))
    ));
    assert!(matches!(files.delete(""), Err(FilesError::InvalidPath(_))));
}

#[cfg(unix)]
#[test]
fn links_leaving_the_project_are_rejected() {
    let (dir, files) = project();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("geheim.txt"), "geheim").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    assert!(matches!(
        files.read("link/geheim.txt"),
        Err(FilesError::OutsideProject(_))
    ));
    assert!(matches!(
        files.create_file("link/neu.txt"),
        Err(FilesError::OutsideProject(_))
    ));
}

#[test]
fn read_detects_binary_and_reports_version() {
    let (_dir, files) = project();
    let readme = files.read("README.md").unwrap();
    assert_eq!(readme.text, "# Demo\nHallo Welt\n");
    assert!(!readme.binary);
    assert_eq!(
        files.version("README.md").unwrap(),
        Some(readme.version.clone())
    );
    assert!(files.read("bild.png").unwrap().binary);
    assert!(matches!(
        files.read("fehlt.txt"),
        Err(FilesError::NotFound(_))
    ));
    assert_eq!(files.version("fehlt.txt").unwrap(), None);
}

#[test]
fn large_files_are_not_loaded() {
    let (dir, files) = project();
    let big = vec![b'a'; (MAX_EDIT_BYTES + 1) as usize];
    fs::write(dir.path().join("gross.txt"), big).unwrap();
    let content = files.read("gross.txt").unwrap();
    assert!(content.too_large);
    assert!(content.text.is_empty());
    assert!(files.version("gross.txt").unwrap().is_some());
}

#[test]
fn write_refuses_to_overwrite_foreign_changes() {
    let (dir, files) = project();
    let first = files.read("README.md").unwrap();
    let saved = files
        .write("README.md", "neu\n", Some(&first.version))
        .unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        "neu\n"
    );
    assert_eq!(files.version("README.md").unwrap(), Some(saved.clone()));

    // Ein Agent ändert die Datei, der Editor kennt noch den alten Stand.
    fs::write(dir.path().join("README.md"), "vom Agenten\n").unwrap();
    assert!(matches!(
        files.write("README.md", "mein Text\n", Some(&saved)),
        Err(FilesError::ChangedOnDisk(_))
    ));
    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        "vom Agenten\n"
    );

    // Bewusst überschreiben geht ohne erwarteten Stand.
    files.write("README.md", "mein Text\n", None).unwrap();
    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        "mein Text\n"
    );
}

#[cfg(unix)]
#[test]
fn write_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, files) = project();
    let script = dir.path().join("run.sh");
    fs::write(&script, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    files.write("run.sh", "#!/bin/sh\necho hi\n", None).unwrap();
    assert_eq!(
        fs::metadata(&script).unwrap().permissions().mode() & 0o777,
        0o755
    );
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains("devwerft-"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn create_rename_delete() {
    let (dir, files) = project();
    files.create_file("docs/neu.md").unwrap();
    assert!(dir.path().join("docs/neu.md").is_file());
    assert!(matches!(
        files.create_file("docs/neu.md"),
        Err(FilesError::AlreadyExists(_))
    ));
    files.create_dir("leer/ordner").unwrap();
    assert!(dir.path().join("leer/ordner").is_dir());

    files.rename("docs/neu.md", "docs/umbenannt.md").unwrap();
    assert!(dir.path().join("docs/umbenannt.md").is_file());
    assert!(matches!(
        files.rename("docs/fehlt.md", "x.md"),
        Err(FilesError::NotFound(_))
    ));
    assert!(matches!(
        files.rename("src", "src/innen"),
        Err(FilesError::InvalidPath(_))
    ));
    assert!(matches!(
        files.rename("README.md", "src/main.rs"),
        Err(FilesError::AlreadyExists(_))
    ));

    files.delete("docs").unwrap();
    assert!(!dir.path().join("docs").exists());
    files.delete("src/main.rs").unwrap();
    assert!(!dir.path().join("src/main.rs").exists());
    assert!(matches!(
        files.delete("fehlt"),
        Err(FilesError::NotFound(_))
    ));
}

fn query(text: &str) -> SearchOptions {
    SearchOptions {
        query: text.to_string(),
        ..Default::default()
    }
}

#[test]
fn search_finds_text_case_insensitive_and_skips_ignored() {
    let (_dir, files) = project();
    let result = files.search(&query("hallo")).unwrap();
    let paths: Vec<_> = result.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["README.md", "src/deep/lib.rs", "src/main.rs"]);
    assert_eq!(result.total, 4);
    assert!(!result.truncated);
    let main = &result.files[2].hits[0];
    assert_eq!((main.line, main.column, main.length), (2, 15, 5));
    assert_eq!(&main.text[main.start..main.end], "Hallo");
}

#[test]
fn search_options() {
    let (_dir, files) = project();
    let sensitive = SearchOptions {
        case_sensitive: true,
        ..query("hallo")
    };
    assert_eq!(files.search(&sensitive).unwrap().total, 2);

    let word = SearchOptions {
        whole_word: true,
        ..query("hallo")
    };
    // `hallo_welt` zählt nicht als ganzes Wort.
    assert_eq!(files.search(&word).unwrap().total, 3);

    let regex = SearchOptions {
        regex: true,
        ..query(r"fn \w+")
    };
    assert_eq!(files.search(&regex).unwrap().total, 2);

    let filtered = SearchOptions {
        path_filter: "SRC/".into(),
        ..query("hallo")
    };
    assert_eq!(files.search(&filtered).unwrap().files.len(), 2);

    assert_eq!(files.search(&query("")).unwrap(), SearchResult::default());
    let broken = SearchOptions {
        regex: true,
        ..query("(")
    };
    assert!(matches!(
        files.search(&broken),
        Err(FilesError::InvalidPattern(_))
    ));
}

#[test]
fn search_stops_at_the_limit_and_shortens_long_lines() {
    let (dir, files) = project();
    fs::write(
        dir.path().join("viel.txt"),
        "treffer\n".repeat(search::MAX_HITS + 10),
    )
    .unwrap();
    let result = files.search(&query("treffer")).unwrap();
    assert!(result.truncated);
    assert_eq!(result.total, search::MAX_HITS);

    let long = format!("{}ziel{}", "ä".repeat(500), "b".repeat(500));
    fs::write(dir.path().join("lang.txt"), long).unwrap();
    let hit = files.search(&query("ziel")).unwrap().files[0].hits[0].clone();
    assert_eq!(hit.column, 501);
    let chars: Vec<char> = hit.text.chars().collect();
    assert!(chars.len() <= 240);
    assert_eq!(chars[hit.start..hit.end].iter().collect::<String>(), "ziel");
}

#[test]
fn blockiert_grossgeschriebenes_git_verzeichnis() {
    let (dir, files) = project();
    fs::create_dir_all(dir.path().join(".GIT")).unwrap();
    fs::write(dir.path().join(".GIT/config"), "x").unwrap();
    assert!(matches!(
        files.delete(".GIT/config"),
        Err(FilesError::InvalidPath(_))
    ));
    assert!(matches!(
        files.write(".GIT/config", "evil", None),
        Err(FilesError::InvalidPath(_))
    ));
}

#[cfg(unix)]
#[test]
fn delete_loescht_internen_symlink_ohne_ziel_zu_loeschen() {
    let (dir, files) = project();
    let target = dir.path().join("src/main.rs");
    let link = dir.path().join("link-to-main.rs");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    files.delete("link-to-main.rs").unwrap();
    assert!(!link.exists() && fs::symlink_metadata(&link).is_err());
    assert!(
        target.exists(),
        "Ziel des Symlinks darf nicht gelöscht werden"
    );
}
