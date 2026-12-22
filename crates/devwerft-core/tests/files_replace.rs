//! Tests für Suchen & Ersetzen und die sichere Bildvorschau.

use std::fs;

use devwerft_core::files::{MAX_IMAGE_BYTES, ProjectFiles, ReplaceOptions};

#[test]
fn ersetzen_mit_dry_run_und_regex() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(".gitignore"), "ignored.txt\n").unwrap();
    fs::write(dir.path().join("a.txt"), "Hello foo and FOO\n").unwrap();
    fs::write(dir.path().join("ignored.txt"), "foo\n").unwrap();
    fs::create_dir_all(dir.path().join(".git")).unwrap();
    fs::write(dir.path().join(".git/HEAD"), "foo\n").unwrap();

    let files = ProjectFiles::open(dir.path()).unwrap();

    let dry = files
        .replace(&ReplaceOptions {
            query: "foo".into(),
            replacement: "bar".into(),
            case_sensitive: false,
            regex: false,
            path_filter: String::new(),
            files: None,
            dry_run: true,
        })
        .unwrap();
    assert_eq!(dry.total_replacements, 2);
    assert_eq!(dry.files.len(), 1);
    assert_eq!(dry.files[0].path, "a.txt");
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "Hello foo and FOO\n"
    );

    let applied = files
        .replace(&ReplaceOptions {
            query: "foo".into(),
            replacement: "bar".into(),
            case_sensitive: true,
            regex: false,
            path_filter: String::new(),
            files: None,
            dry_run: false,
        })
        .unwrap();
    assert_eq!(applied.total_replacements, 1);
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "Hello bar and FOO\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("ignored.txt")).unwrap(),
        "foo\n"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join(".git/HEAD")).unwrap(),
        "foo\n"
    );

    // Direkter Zugriff auf .git oder Traversal wird abgelehnt.
    assert!(
        files
            .replace(&ReplaceOptions {
                query: "foo".into(),
                replacement: "bar".into(),
                files: Some(vec![".git/HEAD".into()]),
                ..Default::default()
            })
            .is_err()
    );
    assert!(
        files
            .replace(&ReplaceOptions {
                query: "foo".into(),
                replacement: "bar".into(),
                files: Some(vec!["../escape.txt".into()]),
                ..Default::default()
            })
            .is_err()
    );
}

#[test]
fn bildvorschau_allowlist_und_groessengrenze() {
    let dir = tempfile::tempdir().unwrap();
    let png = [0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    fs::write(dir.path().join("icon.png"), png).unwrap();
    fs::write(dir.path().join("logo.svg"), "<svg></svg>").unwrap();
    fs::write(dir.path().join("note.txt"), "text").unwrap();
    fs::write(
        dir.path().join("big.png"),
        vec![0u8; MAX_IMAGE_BYTES as usize + 1],
    )
    .unwrap();

    let files = ProjectFiles::open(dir.path()).unwrap();
    let preview = files.read_image("icon.png").unwrap();
    assert_eq!(preview.mime, "image/png");
    assert_eq!(preview.base64, "iVBORw0KGgo=");

    let svg = files.read_image("logo.svg").unwrap();
    assert_eq!(svg.mime, "image/svg+xml");

    assert!(files.read_image("note.txt").is_err());
    assert!(files.read_image("big.png").is_err());
    assert!(files.read_image("../icon.png").is_err());
}
