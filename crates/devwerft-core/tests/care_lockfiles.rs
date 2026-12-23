//! Sperrdateien aller Paketmanager (ADR-0047). Die Dateien unter
//! `fixtures/lockfiles` haben die echten Werkzeuge geschrieben. Sie heißen
//! `.txt`, damit Scanner sie nicht für Abhängigkeiten von DEVwerft halten.

use std::fs;
use std::path::Path;

use devwerft_core::care::{Unchecked, UncheckedReason, find_vulnerabilities, scan_packages};
use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse};
use tempfile::TempDir;

/// Antwortet wie api.osv.dev für einige Pakete mit bekannten Schwachstellen.
struct Osv;

/// Ökosystem, Paket, betroffene Version, behoben in, Kennung bei OSV.
const KNOWN: &[(&str, &str, &str, &str, &str)] = &[
    ("npm", "lodash", "4.17.15", "4.17.21", "GHSA-35jh-r3h4-6jhm"),
    ("npm", "@hapi/hoek", "8.5.0", "8.5.1", "GHSA-c429-5p7v-vgjp"),
    ("npm", "minimist", "1.2.0", "1.2.6", "GHSA-xvch-5gv4-984h"),
    ("PyPI", "jinja2", "2.11.2", "2.11.3", "GHSA-g3rq-g295-4j3m"),
    (
        "Packagist",
        "twig/twig",
        "2.14.0",
        "2.14.11",
        "GHSA-5mv2-rx3q-4w2v",
    ),
    ("RubyGems", "rack", "2.2.2", "2.2.3", "GHSA-j6w9-fv6q-3q52"),
    (
        "RubyGems",
        "nokogiri",
        "1.13.0",
        "1.13.2",
        "GHSA-fq42-c5rg-92c2",
    ),
];

impl HttpClient for Osv {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let body = if request.url.ends_with("/querybatch") {
            let sent: serde_json::Value =
                serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
            let results: Vec<_> = sent["queries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|q| {
                    let hits: Vec<_> = KNOWN
                        .iter()
                        .filter(|(eco, name, version, ..)| {
                            q["package"]["ecosystem"] == *eco
                                && q["package"]["name"] == *name
                                && q["version"] == *version
                        })
                        .map(|(.., id)| serde_json::json!({ "id": id }))
                        .collect();
                    serde_json::json!({ "vulns": hits })
                })
                .collect();
            serde_json::json!({ "results": results })
        } else {
            let id = request.url.rsplit('/').next().unwrap();
            let (eco, name, _, fixed, _) = KNOWN.iter().find(|k| k.4 == id).unwrap();
            serde_json::json!({"id": id, "summary": "bekannt", "affected": [{
                "package": {"name": name, "ecosystem": eco},
                "ranges": [{"events": [{"introduced": "0"}, {"fixed": fixed}]}]}]})
        };
        Ok(HttpResponse {
            status: 200,
            body: body.to_string(),
        })
    }
}

fn project(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (name, text) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn fixture(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lockfiles");
    fs::read_to_string(dir.join(name)).unwrap()
}

/// `datei: grund anzahl` für jeden offenen Punkt.
fn open(dir: &TempDir) -> Vec<String> {
    scan_packages(dir.path())
        .unchecked
        .into_iter()
        .map(
            |Unchecked {
                 file,
                 reason,
                 count,
             }| { format!("{file}: {reason:?} {count}") },
        )
        .collect()
}

#[test]
fn jedes_format_findet_seine_bekannte_schwachstelle() {
    const NODE: &str = r#"{"name":"shop","dependencies":{"lodash":"4.17.15","@hapi/hoek":"8.5.0","alt":"npm:minimist@1.2.0"}}"#;
    const NODE_HITS: &[&str] = &["@hapi/hoek 8.5.1", "lodash 4.17.21", "minimist 1.2.6"];
    const PY: &str = "[project]\nname = \"shop\"\ndependencies = [\"Jinja2==2.11.2\"]\n";
    let cases: &[(&str, &str, &str, &str, &[&str])] = &[
        (
            "npm-3.txt",
            "package-lock.json",
            "package.json",
            NODE,
            NODE_HITS,
        ),
        (
            "npm-1.txt",
            "package-lock.json",
            "package.json",
            NODE,
            NODE_HITS,
        ),
        (
            "npm-3.txt",
            "npm-shrinkwrap.json",
            "package.json",
            NODE,
            NODE_HITS,
        ),
        (
            "pnpm-7.txt",
            "pnpm-lock.yaml",
            "package.json",
            NODE,
            NODE_HITS,
        ),
        (
            "pnpm-8.txt",
            "pnpm-lock.yaml",
            "package.json",
            NODE,
            NODE_HITS,
        ),
        (
            "pnpm-9.txt",
            "pnpm-lock.yaml",
            "package.json",
            NODE,
            NODE_HITS,
        ),
        ("yarn-1.txt", "yarn.lock", "package.json", NODE, NODE_HITS),
        ("yarn-4.txt", "yarn.lock", "package.json", NODE, NODE_HITS),
        ("bun.txt", "bun.lock", "package.json", NODE, NODE_HITS),
        (
            "uv.txt",
            "uv.lock",
            "pyproject.toml",
            PY,
            &["jinja2 2.11.3"],
        ),
        (
            "poetry.txt",
            "poetry.lock",
            "pyproject.toml",
            PY,
            &["jinja2 2.11.3"],
        ),
        (
            "composer.txt",
            "composer.lock",
            "composer.json",
            r#"{"require":{"twig/twig":"2.14.0"}}"#,
            &["twig/twig 2.14.11"],
        ),
        (
            "bundler.txt",
            "Gemfile.lock",
            "Gemfile",
            "gem \"rack\"\n",
            &["nokogiri 1.13.2", "rack 2.2.3"],
        ),
    ];
    for (source, lock, manifest, text, hits) in cases {
        let dir = project(&[(*lock, &fixture(source)), (*manifest, *text)]);
        let scan = scan_packages(dir.path());
        assert_eq!(scan.unchecked, [], "{source}");
        let found = find_vulnerabilities(&scan.packages, &Osv).unwrap();
        let mut names: Vec<String> = found
            .iter()
            .map(|v| format!("{} {}", v.package, v.fixed.as_deref().unwrap_or("-")))
            .collect();
        names.sort();
        assert_eq!(names, *hits, "{source}");
        assert!(found.iter().all(|v| v.file == *lock), "{source}");
    }
}

#[test]
fn unbekanntes_beschaedigtes_und_fehlendes_wird_genannt() {
    let dir = project(&[
        ("a/mix.lock", "%{}"),
        ("b/kuenftig.lock", "neues Format"),
        ("c/Pipfile", "[packages]\nflask = \"*\"\n"),
        ("c/Pipfile.lock", "{}x"),
        ("d/pom.xml", "<project><dependency></dependency></project>"),
        ("e/App.csproj", "<PackageReference Include=\"X\" />"),
        ("f/package.json", r#"{"dependencies":{"x":"^1"}}"#),
        ("g/package.json", r#"{"dependencies":{"x":"^1"}}"#),
        ("g/pnpm-lock.yaml", "<<<<<<< HEAD\nlockfileVersion: '9.0'\n"),
        ("h/requirements.txt", "flask\nrequests==2.0.0\n"),
        ("i/Gemfile", "gem \"rack\"\n"),
        ("j/composer.json", r#"{"require":{"php":">=8","a/b":"^1"}}"#),
        ("k/bun.lockb", "\u{1}"),
        ("k/package.json", r#"{"dependencies":{"x":"^1"}}"#),
        // Nichts davon braucht einen Abgleich.
        ("ok/package.json", r#"{"name":"leer"}"#),
        ("ok/composer.json", r#"{"require":{"php":">=8"}}"#),
        ("ok/lauf.lock", ""),
        ("node_modules/x/yarn.lock", "kaputt"),
    ]);
    assert_eq!(
        open(&dir),
        [
            "a/mix.lock: UnknownFormat 0",
            "b/kuenftig.lock: UnknownFormat 0",
            "c/Pipfile.lock: UnknownFormat 0",
            "d/pom.xml: UnknownFormat 0",
            "e/App.csproj: UnknownFormat 0",
            "f/package.json: NoLockfile 0",
            "g/pnpm-lock.yaml: Unreadable 0",
            "h/requirements.txt: Unpinned 1",
            "i/Gemfile: NoLockfile 0",
            "j/composer.json: NoLockfile 0",
            "k/bun.lockb: UnknownFormat 0",
        ]
    );
    assert_eq!(scan_packages(dir.path()).packages.len(), 1);
}

#[test]
fn mitglieder_eines_arbeitsbereichs_sind_durch_die_wurzel_abgedeckt() {
    let lock = r#"{"lockfileVersion": 3, "packages": {"": {"name": "w"},
        "node_modules/x": {"version": "1.0.0"}}}"#;
    let dir = project(&[
        ("package.json", r#"{"name":"w","workspaces":["pakete/*"]}"#),
        ("package-lock.json", lock),
        (
            "pakete/tief/unten/app/package.json",
            r#"{"name":"app","dependencies":{"x":"^1","ui":"*"}}"#,
        ),
        (
            "pakete/ui/package.json",
            r#"{"name":"ui","dependencies":{"x":"^1"}}"#,
        ),
        // Gehört nicht dazu: `y` steht in keiner Sperrdatei.
        ("werkzeug/package.json", r#"{"dependencies":{"y":"^1"}}"#),
        ("Cargo.toml", "[workspace]\nmembers = [\"kern\"]\n"),
        (
            "Cargo.lock",
            "version = 4\n[[package]]\nname = \"kern\"\nversion = \"0.1.0\"\n",
        ),
        (
            "kern/Cargo.toml",
            "[package]\nname = \"kern\"\n[dependencies]\na = \"1\"\n",
        ),
        (
            "fremd/Cargo.toml",
            "[package]\nname = \"fremd\"\n[dependencies]\na = \"1\"\n",
        ),
    ]);
    assert_eq!(
        open(&dir),
        [
            "fremd/Cargo.toml: NoLockfile 0",
            "werkzeug/package.json: NoLockfile 0"
        ]
    );
}

#[test]
fn ohne_sperrdatei_steht_der_arbeitsbereich_nur_einmal_da() {
    let dir = project(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n"),
        (
            "a/Cargo.toml",
            "[package]\nname = \"a\"\n[dependencies]\nx = \"1\"\n",
        ),
        (
            "b/Cargo.toml",
            "[package]\nname = \"b\"\n[dependencies]\nx = \"1\"\n",
        ),
    ]);
    assert_eq!(open(&dir), ["Cargo.toml: NoLockfile 0"]);
}

#[test]
fn requirements_mit_verweisen_und_neben_pyproject() {
    let dir = project(&[
        ("requirements.txt", "-r requirements/basis.txt\nflask\n"),
        ("requirements/basis.txt", "-c ../grenzen.txt\njinja2\n"),
        ("grenzen.txt", "jinja2==2.11.2\nflask==3.0.0\n"),
        (
            "pyproject.toml",
            "[project]\nname = \"x\"\ndependencies = [\"Flask>=2\", \"Jinja2\"]\n",
        ),
        ("setup.cfg", "[metadata]\nname = x\n"),
    ]);
    let scan = scan_packages(dir.path());
    assert!(scan.packages.iter().any(|p| p.name == "jinja2"));
    // Der Ordner `requirements` steht für sich und kennt die Grenze ebenfalls.
    assert_eq!(scan.unchecked, []);

    let dir = project(&[
        ("requirements.txt", "flask==3.0.0\n-r ../../aussen.txt\n"),
        (
            "pyproject.toml",
            "[project]\ndependencies = [\"flask\", \"numpy\"]\n",
        ),
    ]);
    assert_eq!(
        open(&dir),
        [
            "pyproject.toml: NoLockfile 0",
            "requirements.txt: ForeignSource 1"
        ]
    );
}

#[test]
fn poetry_gruppen_brauchen_eine_sperrdatei() {
    let dir = project(&[(
        "pyproject.toml",
        "[tool.poetry.dependencies]\npython = \"^3.10\"\n[tool.poetry.group.dev.dependencies]\npytest = \"^8\"\n",
    )]);
    assert_eq!(open(&dir), ["pyproject.toml: NoLockfile 0"]);
    let dir = project(&[(
        "pyproject.toml",
        "[tool.poetry.dependencies]\npython = \"^3.10\"\n[tool.ruff]\nline-length = 100\n",
    )]);
    assert_eq!(open(&dir), [] as [&str; 0]);
}

#[test]
fn von_git_ignorierte_sperrdatei_zaehlt_ignorierte_ordner_nicht() {
    let dir = project(&[
        (".gitignore", "package-lock.json\nablage/\n"),
        ("package.json", r#"{"dependencies":{"lodash":"4.17.15"}}"#),
        ("package-lock.json", &fixture("npm-3.txt")),
        ("ablage/mix.lock", "%{}"),
    ]);
    fs::create_dir(dir.path().join(".git")).unwrap();
    let scan = scan_packages(dir.path());
    assert_eq!(scan.unchecked, []);
    assert_eq!(scan.packages.len(), 3);
}

#[test]
fn gruende_haben_feste_namen_fuer_die_oberflaeche() {
    let name = |reason: UncheckedReason| serde_json::to_string(&reason).unwrap();
    assert_eq!(name(UncheckedReason::NoLockfile), "\"no-lockfile\"");
    assert_eq!(name(UncheckedReason::ForeignSource), "\"foreign-source\"");
}
