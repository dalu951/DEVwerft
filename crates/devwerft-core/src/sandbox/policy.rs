//! Was ein abgeschotteter Prozess sehen und ändern darf. Reine Berechnung
//! ohne Betriebssystem-Aufrufe zum Einsperren; die Umsetzung liegt in
//! `bwrap`, `landlock` und `seatbelt`.
//!
//! Grundsatz: Es zählt, was erlaubt ist. Alles andere im Benutzerordner und
//! außerhalb der Systemordner gibt es für den Agenten nicht.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::env::Cloud;
use super::settings::ExtraFolder;
use crate::harness::HarnessKind;
use crate::project::Block;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    pub home: PathBuf,
    pub workdir: PathBuf,
    /// Erlaubte Pfade, übergeordnete zuerst. Tiefere Einträge gelten vor.
    pub grants: BTreeMap<PathBuf, Access>,
    /// Innerhalb erlaubter Ordner nur lesbar, z. B. Git-Hooks: Sie laufen
    /// später außerhalb der Abschottung.
    pub protect: Vec<PathBuf>,
    /// Noch nicht vorhandene geschützte Dateien in beschreibbaren Ordnern,
    /// damit der Agent sie nicht neu anlegen kann.
    pub guard: Vec<PathBuf>,
    /// Nie sichtbar, auch wenn ein erlaubter Ordner sie enthält.
    pub hide: Vec<PathBuf>,
    /// Leer und nur für diesen Lauf beschreibbar. Kann nur bubblewrap.
    pub scratch: Vec<PathBuf>,
    /// Echte Daten eines Produkts im Projekt (ADR-0069). Verborgen, wo das geht,
    /// ohne den Rest des Projekts einzuschränken; Landlock kann es nicht.
    pub veil: Option<PathBuf>,
}

pub struct PolicyInput<'a> {
    pub home: &'a Path,
    pub workdir: &'a Path,
    pub harness: Option<HarnessKind>,
    pub cloud: Option<Cloud>,
    /// Der Agent soll nur lesen (Planung).
    pub read_only: bool,
    /// Eigene Ordner des Agenten nur lesen, siehe [`super::Job::fenced`].
    pub fenced: bool,
    pub folders: &'a [ExtraFolder],
    /// Zusätzlich lesbar, nur für diesen Start.
    pub reads: &'a [PathBuf],
    /// Eigener Zwischenspeicher für Pakete, getrennt von dem des Nutzers.
    pub cache: &'a Path,
    /// Ordner aus `PATH` und Dateien mit eigenen Zertifikaten.
    pub path: &'a [PathBuf],
    /// Das zu startende Programm mit vollem Pfad.
    pub program: &'a Path,
}

/// Zugangsdaten im Benutzerordner.
const SECRETS: [&str; 71] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".netrc",
    ".npmrc",
    ".yarnrc.yml",
    ".pypirc",
    ".pgpass",
    ".my.cnf",
    ".vault-token",
    ".git-credentials",
    ".gem/credentials",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".m2/settings.xml",
    ".m2/settings-security.xml",
    ".gradle/gradle.properties",
    ".terraform.d",
    ".password-store",
    ".config/git/credentials",
    ".config/gh",
    ".config/glab-cli",
    ".config/hub",
    ".config/gcloud",
    ".config/op",
    ".config/Bitwarden",
    ".config/keepassxc",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/dev.devwerft.app",
    // Kopien der Daten eines Produkts (ADR-0069).
    ".local/share/dev.devwerft.app/produktdaten",
    // Stände vor jedem Auftrag einer Sitzung (ADR-0075).
    ".local/share/dev.devwerft.app/sitzungsstaende",
    // Was von selbst weitergeht (ADR-0079): Ein Agent könnte sich sonst
    // Freiheiten und Aufträge selbst hineinschreiben.
    ".local/share/dev.devwerft.app/fortsetzen",
    // Sicherungen und ihre Arbeitskopien.
    ".local/share/dev.devwerft.app/sicherung-arbeit",
    ".local/share/dev.devwerft.app/sicherungen",
    ".local/share/dev.devwerft.app/vor-dem-einspielen.json",
    // Zugang zum Dienst von OpenCode 2: Er läuft außerhalb der Abschottung.
    ".config/opencode/service.json",
    ".local/state/opencode/service.json",
    ".local/share/keyrings",
    ".local/share/kwalletd",
    ".mozilla",
    ".thunderbird",
    ".electrum",
    "Library",
    // Windows
    "_netrc",
    "AppData/Local/1Password",
    "AppData/Local/BraveSoftware",
    "AppData/Local/Chromium",
    "AppData/Local/Google/Chrome",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Local/Microsoft/Edge",
    "AppData/Local/Microsoft/Vault",
    "AppData/Local/dev.devwerft.app",
    "AppData/Roaming/Bitwarden",
    "AppData/Roaming/Composer/auth.json",
    "AppData/Roaming/Docker",
    "AppData/Roaming/GitHub CLI",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Crypto",
    "AppData/Roaming/Microsoft/Protect",
    "AppData/Roaming/Microsoft/UserSecrets",
    "AppData/Roaming/Microsoft/Vault",
    "AppData/Roaming/Mozilla",
    "AppData/Roaming/Thunderbird",
    "AppData/Roaming/dev.devwerft.app",
    "AppData/Roaming/gcloud",
    "AppData/Roaming/glab-cli",
];

/// Werkzeuge im Benutzerordner, nur lesbar.
const TOOLS: [&str; 61] = [
    ".gitconfig",
    ".config/git/config",
    ".config/git/ignore",
    ".config/git/attributes",
    ".editorconfig",
    ".tool-versions",
    ".asdfrc",
    ".nvm",
    ".volta",
    ".fnm",
    ".n",
    ".asdf",
    ".proto",
    ".pyenv",
    ".rbenv",
    ".jenv",
    ".sdkman",
    ".rustup",
    ".cargo",
    ".bun",
    ".deno",
    ".dotnet",
    ".npm-global",
    ".npm-packages",
    ".opencode/bin",
    ".agents",
    ".config/mise",
    ".local/bin",
    ".local/lib",
    ".local/share/claude",
    // Von DEVwerft installiert (ADR-0104), unter Windows in `Programs`.
    ".local/share/devwerft-werkzeuge",
    ".local/share/fnm",
    ".local/share/mise",
    ".local/share/pnpm",
    ".local/share/uv",
    ".local/share/pipx",
    ".cache/ms-playwright",
    ".cache/puppeteer",
    "go",
    "miniconda3",
    "miniforge3",
    "Library/pnpm",
    "Library/Python",
    "Library/Application Support/fnm",
    "Library/Caches/ms-playwright",
    "Library/Developer",
    // Windows
    "AppData/Local/Programs",
    "AppData/Local/Volta",
    "AppData/Local/agy",
    "AppData/Local/fnm",
    "AppData/Local/mise",
    "AppData/Local/ms-playwright",
    "AppData/Local/nvm",
    "AppData/Local/pnpm",
    "AppData/Roaming/fnm",
    "AppData/Roaming/npm",
    "AppData/Roaming/nvm",
    "AppData/Roaming/uv",
    "AppData/Roaming/Python",
    "scoop/apps",
    "scoop/shims",
];

/// Eigene Ordner und Dateien eines Agenten (Anmeldung, Verlauf, Skills).
fn agent_dirs(harness: HarnessKind) -> &'static [&'static str] {
    match harness {
        HarnessKind::Claude => &[
            ".claude",
            ".claude.json",
            ".config/claude",
            ".local/state/claude",
        ],
        HarnessKind::Codex => &[".codex"],
        HarnessKind::Kimi => &[".kimi-code", ".kimi"],
        HarnessKind::OpenCode => &[
            ".config/opencode",
            ".local/share/opencode",
            ".local/state/opencode",
        ],
        HarnessKind::Gemini | HarnessKind::Antigravity => &[".gemini"],
        HarnessKind::Qwen => &[".qwen"],
    }
}

/// Ordner, die es vor dem Start geben muss: Der Agent kann sie im gesperrten
/// Benutzerordner nicht selbst anlegen, und ohne sie ginge sein Stand verloren.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub(super) fn needed_dirs(harness: HarnessKind) -> &'static [&'static str] {
    match harness {
        HarnessKind::Claude => &[".claude"],
        HarnessKind::Kimi => &[".kimi-code"],
        other => agent_dirs(other),
    }
}

/// Dateien, über die ein Agent Befehle für spätere Läufe außerhalb der
/// Abschottung hinterlegen könnte.
pub(super) fn agent_config(harness: HarnessKind) -> &'static [&'static str] {
    match harness {
        HarnessKind::Claude => &[".claude/settings.json", ".claude/settings.local.json"],
        HarnessKind::Codex => &[".codex/config.toml"],
        HarnessKind::Kimi => &[".kimi-code/config.toml", ".kimi-code/mcp.json"],
        HarnessKind::OpenCode => &[
            ".config/opencode/opencode.json",
            ".config/opencode/opencode.jsonc",
        ],
        HarnessKind::Gemini => &[".gemini/settings.json"],
        HarnessKind::Antigravity => &[
            ".gemini/antigravity-cli/settings.json",
            ".gemini/config/hooks.json",
            ".gemini/config/mcp_config.json",
        ],
        HarnessKind::Qwen => &[".qwen/settings.json"],
    }
}

/// Ordner, über die ein Agent ausführbare Hooks für spätere Läufe hinterlegen
/// könnte. Sie werden vor dem Start als Ordner angelegt und nur lesbar gemacht.
pub(super) fn agent_config_dirs(harness: HarnessKind) -> &'static [&'static str] {
    match harness {
        HarnessKind::Claude => &[".claude/hooks"],
        _ => &[],
    }
}

/// Was Claude Code während eines Laufs in seinem Ordner ablegt. Einiges davon
/// (`shell-snapshots`, `session-env`) führt es vor jedem Befehl aus, auch in
/// anderen Sitzungen außerhalb der Abschottung. Deshalb bekommt ein Lauf mit
/// freien Befehlen hier leere Ordner statt der echten.
pub(super) const CLAUDE_SCRATCH: [&str; 14] = [
    ".claude/backups",
    ".claude/debug",
    ".claude/file-history",
    ".claude/metrics",
    ".claude/plan-canvas",
    ".claude/plans",
    ".claude/rm-guard",
    ".claude/session-data",
    ".claude/session-env",
    ".claude/sessions",
    ".claude/shell-snapshots",
    ".claude/tasks",
    ".claude/teams",
    ".claude/todos",
];

/// Wo Claude Code den Verlauf für `workdir` ablegt, damit sich eine Sitzung
/// fortsetzen lässt. `None` bei sehr langen Pfaden: Die kürzt es selbst.
pub(super) fn transcripts(workdir: &Path) -> Option<PathBuf> {
    let name: String = workdir
        .to_str()?
        .encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(b) if b.is_ascii_alphanumeric() => b as char,
            _ => '-',
        })
        .collect();
    (name.len() <= 200).then(|| Path::new(".claude/projects").join(name))
}

/// Ob `path` den ganzen Benutzerordner (oder mehr) umfasst.
pub(crate) fn is_broad(path: &Path, home: &Path) -> bool {
    path.parent().is_none() || home.starts_with(path)
}

/// Ob `path` in einem Ordner mit Zugangsdaten liegt.
pub(crate) fn is_secret_place(path: &Path, home: &Path) -> bool {
    SECRETS.iter().any(|s| path.starts_with(home.join(s)))
}

/// Ob `path` zu den Anhängen der App gehört (ADR-0065). Unter macOS und Windows
/// liegen sie in einem Ordner, der sonst als Ganzes gesperrt ist.
fn is_attachment(path: &Path, home: &Path) -> bool {
    [
        "Library/Application Support/dev.devwerft.app/anhaenge",
        "AppData/Roaming/dev.devwerft.app/anhaenge",
    ]
    .iter()
    .any(|place| path.starts_with(home.join(place)))
}

/// Ordner des Betriebssystems: lesbar, nie beschreibbar.
#[cfg(any(target_os = "linux", test))]
pub(super) const SYSTEM: [&str; 13] = [
    "/bin", "/etc", "/gnu", "/lib", "/lib32", "/lib64", "/libx32", "/nix", "/opt", "/sbin",
    "/snap", "/sys", "/usr",
];

impl Policy {
    /// Baut die Regeln. Alle Eingabepfade müssen aufgelöst (ohne symbolische
    /// Verweise) sein.
    pub fn build(input: &PolicyInput<'_>) -> Policy {
        let home = input.home;
        let mut grants: BTreeMap<PathBuf, Access> = BTreeMap::new();
        let mut allow = |path: PathBuf, access: Access| {
            if path.exists() {
                let entry = grants.entry(path).or_insert(access);
                *entry = (*entry).max(access);
            }
        };

        for tool in TOOLS {
            allow(home.join(tool), Access::Read);
        }
        for dir in tool_dirs(input) {
            allow(dir, Access::Read);
        }
        let mut protect_files = Vec::new();
        let mut protect_dirs = Vec::new();
        let mut scratch = Vec::new();
        if let Some(harness) = input.harness {
            let own = if input.fenced {
                Access::Read
            } else {
                Access::Write
            };
            for dir in agent_dirs(harness) {
                allow(home.join(dir), own);
            }
            if input.fenced && harness == HarnessKind::Claude {
                if let Some(dir) = transcripts(input.workdir) {
                    allow(home.join(dir), Access::Write);
                }
                scratch.extend(CLAUDE_SCRATCH.iter().map(|d| home.join(d)));
            }
            // Lernschleife von ECC (ADR-0021): bei freien Befehlen nicht beschreibbar.
            if !input.fenced {
                allow(home.join(".local/share/ecc-homunculus"), Access::Write);
            }
            protect_files.extend(agent_config(harness).iter().map(|f| home.join(f)));
            protect_dirs.extend(agent_config_dirs(harness).iter().map(|d| home.join(d)));
        }
        match input.cloud {
            Some(Cloud::Aws) => allow(home.join(".aws"), Access::Read),
            Some(Cloud::Google) => allow(home.join(".config/gcloud"), Access::Read),
            None => {}
        }
        for folder in input.folders {
            if !is_broad(&folder.path, home) && !is_secret_place(&folder.path, home) {
                allow(
                    folder.path.clone(),
                    if folder.write {
                        Access::Write
                    } else {
                        Access::Read
                    },
                );
            }
        }
        // Auch hier kann ein fremder Ort stehen: Den der Hooks bestimmt
        // `core.hooksPath`.
        for path in input.reads {
            let secret = is_secret_place(path, home) && !is_attachment(path, home);
            if !is_broad(path, home) && !secret {
                allow(path.clone(), Access::Read);
            }
        }
        allow(input.cache.to_path_buf(), Access::Write);

        let project = if input.read_only {
            Access::Read
        } else {
            Access::Write
        };
        let git = GitPlaces::find(input.workdir);
        if let Some(root) = git.root.filter(|root| !is_broad(root, home)) {
            allow(root, project);
        }
        if let Some(common) = git.common {
            // Eigener Eintrag, damit sich der Ordner nicht umbenennen lässt.
            protect_dirs.push(common.join("hooks"));
            protect_files.push(common.join("config"));
            allow(common, project);
        }
        protect_files.extend(git.link);
        allow(input.workdir.to_path_buf(), project);

        let mut hide: Vec<PathBuf> = SECRETS.iter().map(|s| home.join(s)).collect();
        hide.retain(|secret| {
            secret.symlink_metadata().is_ok()
                && !grants.contains_key(secret)
                && grants.keys().any(|g| secret.starts_with(g))
        });
        if input.fenced && input.harness == Some(HarnessKind::Claude) {
            // Das eigene Modell braucht die Anmeldung bei Anthropic nicht.
            hide.push(home.join(".claude/.credentials.json"));
            hide.retain(|p| p.symlink_metadata().is_ok());
        }
        scratch.retain(|p| p.is_dir());

        // Verweise nie auflösen: Vorhandene echte Ziele kommen in `protect`,
        // fehlende Dateien in beschreibbaren Ordnern in `guard`.
        let mut protect = Vec::new();
        let mut guard = Vec::new();
        for (path, can_guard) in protect_files
            .into_iter()
            .map(|p| (p, true))
            .chain(protect_dirs.into_iter().map(|p| (p, false)))
        {
            let grant = enclosing_grant(&path, &grants);
            if grant
                .as_ref()
                .is_some_and(|(base, _)| !no_symlink_inside(&path, base))
            {
                continue;
            }
            match path.symlink_metadata() {
                Ok(meta) if !meta.is_symlink() => protect.push(path),
                Err(err) if can_guard && err.kind() == std::io::ErrorKind::NotFound => {
                    if let Some((_, Access::Write)) = grant
                        && path
                            .parent()
                            .is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()))
                    {
                        guard.push(path);
                    }
                }
                _ => {}
            }
        }

        let data = input.workdir.join(crate::vault::DATA);
        let real = data.symlink_metadata().is_ok_and(|m| m.is_dir());
        let veil = (real && Block::of(input.workdir).is_some()).then_some(data);

        Policy {
            veil,
            home: home.to_path_buf(),
            workdir: input.workdir.to_path_buf(),
            grants,
            protect,
            guard,
            hide,
            scratch,
        }
    }
}

/// Ordner aus `PATH` und der Ort des Programms, soweit sie nicht ohnehin zum
/// System gehören.
fn tool_dirs(input: &PolicyInput<'_>) -> Vec<PathBuf> {
    let home = input.home;
    let fits = |p: &Path| p.is_absolute() && !is_broad(p, home) && !is_secret_place(p, home);
    let mut dirs = Vec::new();
    for dir in input.path.iter().filter(|d| fits(d)) {
        // `…/node/bin`: Programme verweisen auf `…/node/lib`.
        let parent = dir.parent().filter(|p| {
            dir.file_name() == Some(OsStr::new("bin"))
                && ["node", "python3", "go", "java"]
                    .iter()
                    .any(|tool| dir.join(tool).exists())
                && fits(p)
                && *p != home.join(".local")
        });
        dirs.push(parent.unwrap_or(dir).to_path_buf());
    }
    if let Ok(real) = dunce::canonicalize(input.program) {
        // Paket in `node_modules`: alle Pakete daneben gehören dazu.
        let package = real
            .ancestors()
            .filter(|a| a.file_name() == Some(OsStr::new("node_modules")))
            .last();
        if let Some(dir) = package.or(real.parent()).filter(|d| fits(d)) {
            dirs.push(dir.to_path_buf());
        }
    }
    dirs
}

/// Findet die engste Freigabe, die `path` umfasst.
fn enclosing_grant(path: &Path, grants: &BTreeMap<PathBuf, Access>) -> Option<(PathBuf, Access)> {
    grants
        .iter()
        .filter(|(grant, _)| path.starts_with(grant))
        .max_by_key(|(grant, _)| grant.components().count())
        .map(|(grant, access)| (grant.clone(), *access))
}

/// Ob weder `path` noch ein Ordner zwischen `base` und `path` ein symbolischer
/// Verweis ist.
pub(super) fn no_symlink_inside(path: &Path, base: &Path) -> bool {
    path.ancestors()
        .take_while(|ancestor| ancestor.starts_with(base))
        .all(|ancestor| match ancestor.symlink_metadata() {
            Ok(meta) => !meta.is_symlink(),
            Err(err) => err.kind() == std::io::ErrorKind::NotFound,
        })
}

/// Git-Ordner, die zum Arbeitsordner gehören.
#[derive(Default)]
pub(super) struct GitPlaces {
    pub(super) root: Option<PathBuf>,
    pub(super) common: Option<PathBuf>,
    /// `.git`-Datei einer Arbeitskopie.
    pub(super) link: Option<PathBuf>,
}

impl GitPlaces {
    pub(super) fn find(workdir: &Path) -> Self {
        let Some(root) = workdir
            .ancestors()
            .find(|dir| dir.join(".git").symlink_metadata().is_ok())
        else {
            return Self::default();
        };
        let dot = root.join(".git");
        let Ok(meta) = dot.symlink_metadata() else {
            return Self::default();
        };
        let mut places = Self {
            root: Some(root.to_path_buf()),
            ..Self::default()
        };
        if meta.is_dir() {
            places.common = Some(dot);
        } else if meta.is_file() {
            places.common = worktree_common(&dot);
            places.link = Some(dot);
        }
        places
    }
}

/// Das Projekt, dessen Einstellungen für `workdir` gelten: bei einer
/// Arbeitskopie das Haupt-Repository.
pub(crate) fn project_of(workdir: &Path) -> PathBuf {
    let git = GitPlaces::find(workdir);
    match (git.link, git.common) {
        (Some(_), Some(common)) => common.parent().unwrap_or(workdir).to_path_buf(),
        _ => workdir.to_path_buf(),
    }
}

/// Gemeinsamer Git-Ordner einer Arbeitskopie. Ein Agent könnte die `.git`-Datei
/// auf ein fremdes Repository umbiegen; deshalb muss dieses auf genau diese
/// Arbeitskopie zurückverweisen.
fn worktree_common(link: &Path) -> Option<PathBuf> {
    let read = |file: PathBuf| std::fs::read_to_string(file).ok();
    let text = read(link.to_path_buf())?;
    let target = Path::new(text.strip_prefix("gitdir:")?.trim());
    let gitdir = dunce::canonicalize(link.parent()?.join(target)).ok()?;
    let back = read(gitdir.join("gitdir"))?;
    if dunce::canonicalize(gitdir.join(back.trim())).ok()? != dunce::canonicalize(link).ok()? {
        return None;
    }
    let common = read(gitdir.join("commondir"))?;
    dunce::canonicalize(gitdir.join(common.trim())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Place {
        _dir: tempfile::TempDir,
        home: PathBuf,
        cache: PathBuf,
        workdir: PathBuf,
    }

    fn place(files: &[&str]) -> Place {
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        let home = base.join("home");
        for file in files {
            let path = home.join(file);
            if file.ends_with('/') {
                fs::create_dir_all(path).unwrap();
            } else {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "x").unwrap();
            }
        }
        let cache = base.join("cache");
        fs::create_dir_all(&cache).unwrap();
        Place {
            _dir: dir,
            workdir: home.join("proj"),
            home,
            cache,
        }
    }

    impl Place {
        fn policy<'a>(&'a self, change: impl FnOnce(&mut PolicyInput<'a>)) -> Policy {
            let mut input = PolicyInput {
                home: &self.home,
                workdir: &self.workdir,
                harness: Some(HarnessKind::Claude),
                cloud: None,
                read_only: false,
                fenced: false,
                reads: &[],
                folders: &[],
                cache: &self.cache,
                path: &[],
                program: Path::new("/usr/bin/true"),
            };
            change(&mut input);
            Policy::build(&input)
        }

        fn access(&self, policy: &Policy, path: &str) -> Option<Access> {
            policy.grants.get(&self.home.join(path)).copied()
        }
    }

    #[test]
    fn projekt_und_eigene_anmeldung_ja_fremdes_nein() {
        let p = place(&[
            "proj/.git/hooks/",
            "proj/.git/config",
            ".claude/settings.json",
            ".claude.json",
            ".codex/auth.json",
            ".nvm/x",
            ".ssh/id_rsa",
            "fremd/a",
        ]);
        let policy = p.policy(|_| {});
        assert_eq!(p.access(&policy, "proj"), Some(Access::Write));
        assert_eq!(p.access(&policy, "proj/.git"), Some(Access::Write));
        assert_eq!(p.access(&policy, ".claude"), Some(Access::Write));
        assert_eq!(p.access(&policy, ".nvm"), Some(Access::Read));
        for hidden in [".codex", ".ssh", "fremd", ""] {
            assert_eq!(p.access(&policy, hidden), None, "{hidden}");
        }
        for file in [
            "proj/.git/hooks",
            "proj/.git/config",
            ".claude/settings.json",
        ] {
            assert!(policy.protect.contains(&p.home.join(file)), "{file}");
        }
        assert!(policy.hide.is_empty());
    }

    #[test]
    fn freie_befehle_lassen_vom_ordner_des_agenten_nur_den_verlauf_offen() {
        let p = place(&[
            "proj/",
            ".claude/.credentials.json",
            ".claude/shell-snapshots/",
            ".claude.json",
        ]);
        let own = transcripts(&p.workdir).unwrap();
        fs::create_dir_all(p.home.join(&own)).unwrap();
        let policy = p.policy(|i| i.fenced = true);
        assert_eq!(p.access(&policy, "proj"), Some(Access::Write));
        assert_eq!(p.access(&policy, ".claude"), Some(Access::Read));
        assert_eq!(p.access(&policy, ".claude.json"), Some(Access::Read));
        assert_eq!(
            p.access(&policy, own.to_str().unwrap()),
            Some(Access::Write)
        );
        assert_eq!(policy.scratch, [p.home.join(".claude/shell-snapshots")]);
        assert_eq!(policy.hide, [p.home.join(".claude/.credentials.json")]);
    }

    #[test]
    fn verlauf_heisst_wie_bei_claude_code() {
        let name = |path: &str| transcripts(Path::new(path));
        assert_eq!(
            name("/home/u/prö jekt_1"),
            Some(".claude/projects/-home-u-pr--jekt-1".into())
        );
        assert_eq!(name(&format!("/{}", "x".repeat(200))), None);
    }

    #[test]
    fn nur_lesen_macht_das_projekt_schreibgeschuetzt() {
        let p = place(&["proj/.git/config"]);
        let policy = p.policy(|i| i.read_only = true);
        assert_eq!(p.access(&policy, "proj"), Some(Access::Read));
        assert_eq!(p.access(&policy, "proj/.git"), Some(Access::Read));
    }

    #[test]
    fn zugangsdaten_bleiben_auch_in_erlaubten_ordnern_verborgen() {
        let p = place(&["proj/", ".cargo/credentials.toml", ".ssh/id", "daten/"]);
        let policy = p.policy(|_| {});
        assert_eq!(policy.hide, [p.home.join(".cargo/credentials.toml")]);
        // Projekt ist der Benutzerordner selbst.
        let home = p.home.clone();
        let policy = p.policy(|i| i.workdir = &home);
        assert!(policy.hide.contains(&p.home.join(".ssh")));
        // Ein nachträglich eingetragener geheimer Ordner wird übergangen.
        let folders = [
            ExtraFolder {
                path: p.home.join(".ssh"),
                write: false,
            },
            ExtraFolder {
                path: p.home.join("daten"),
                write: false,
            },
        ];
        let policy = p.policy(|i| i.folders = &folders);
        assert_eq!(p.access(&policy, ".ssh"), None);
        assert_eq!(p.access(&policy, "daten"), Some(Access::Read));
    }

    #[test]
    fn einzelne_leserechte_oeffnen_keine_zugangsdaten() {
        let attached = "Library/Application Support/dev.devwerft.app/anhaenge/a1";
        let p = place(&[
            "proj/",
            ".ssh/hooks/pre-commit",
            "hooks/pre-commit",
            "Library/Application Support/dev.devwerft.app/anhaenge/a1/bild.png",
            "Library/Application Support/dev.devwerft.app/projects.json",
        ]);
        let app = "Library/Application Support/dev.devwerft.app";
        // Den Ordner der Hooks bestimmt `core.hooksPath`, nicht die App.
        let reads = [".ssh/hooks", "hooks", attached, app].map(|dir| p.home.join(dir));
        let policy = p.policy(|i| i.reads = &reads);
        assert_eq!(p.access(&policy, ".ssh/hooks"), None);
        assert_eq!(p.access(&policy, "hooks"), Some(Access::Read));
        assert_eq!(p.access(&policy, attached), Some(Access::Read));
        assert_eq!(p.access(&policy, app), None);
    }

    #[test]
    fn cloud_zugang_nur_bei_bedarf() {
        let p = place(&["proj/", ".aws/credentials"]);
        assert_eq!(p.access(&p.policy(|_| {}), ".aws"), None);
        let policy = p.policy(|i| i.cloud = Some(Cloud::Aws));
        assert_eq!(p.access(&policy, ".aws"), Some(Access::Read));
        assert!(policy.hide.is_empty());
    }

    /// Sonst fände ein Agent weder Git noch Node.js, oder er könnte sie austauschen.
    #[test]
    fn von_devwerft_installiertes_ist_nur_lesbar() {
        let p = place(&["proj/"]);
        let root = crate::toolbox::Places::in_home(&p.home).root;
        fs::create_dir_all(root.join("npm")).unwrap();
        let path = [root.join("npm")];
        let policy = p.policy(|i| i.path = &path);
        let above: Vec<Access> = policy
            .grants
            .iter()
            .filter(|(dir, _)| root.starts_with(dir) || dir.starts_with(&root))
            .map(|(_, access)| *access)
            .collect();
        assert!(!above.is_empty());
        assert!(above.iter().all(|access| *access == Access::Read));
    }

    #[test]
    fn werkzeuge_aus_path_samt_paketordner() {
        let p = place(&["proj/", "node22/bin/node", "skripte/x", ".ssh/x"]);
        let path = [
            p.home.join("node22/bin"),
            p.home.join("skripte"),
            p.home.join(".ssh"),
            p.home.clone(),
            PathBuf::from("bin"),
        ];
        let policy = p.policy(|i| i.path = &path);
        assert_eq!(p.access(&policy, "node22"), Some(Access::Read));
        assert_eq!(p.access(&policy, "skripte"), Some(Access::Read));
        assert_eq!(p.access(&policy, ".ssh"), None);
        assert_eq!(p.access(&policy, ""), None);
    }

    #[test]
    fn unterordner_eines_repos_bekommt_das_ganze_repo() {
        let p = place(&["proj/.git/config", "proj/teil/"]);
        let part = p.home.join("proj/teil");
        let policy = p.policy(|i| i.workdir = &part);
        assert_eq!(p.access(&policy, "proj"), Some(Access::Write));
        // Dotfiles-Repo im Benutzerordner öffnet nicht alles.
        let p = place(&[".git/config", "proj/"]);
        assert_eq!(p.access(&p.policy(|_| {}), ""), None);
    }

    #[test]
    fn arbeitskopie_nur_mit_gueltigem_rueckverweis() {
        let p = place(&["haupt/.git/config", "haupt/.git/worktrees/w/", "proj/"]);
        let gitdir = p.home.join("haupt/.git/worktrees/w");
        fs::write(gitdir.join("commondir"), "../..\n").unwrap();
        let link = p.home.join("proj/.git");
        fs::write(&link, format!("gitdir: {}\n", gitdir.display())).unwrap();
        fs::write(gitdir.join("gitdir"), format!("{}\n", link.display())).unwrap();
        let policy = p.policy(|_| {});
        assert_eq!(p.access(&policy, "haupt/.git"), Some(Access::Write));
        assert_eq!(p.access(&policy, "haupt"), None);
        assert!(policy.protect.contains(&link));
        assert_eq!(project_of(&p.home.join("proj")), p.home.join("haupt"));

        fs::write(gitdir.join("gitdir"), "/anderswo/.git\n").unwrap();
        assert_eq!(p.access(&p.policy(|_| {}), "haupt/.git"), None);
        assert_eq!(project_of(&p.home.join("proj")), p.home.join("proj"));
    }

    #[cfg(unix)]
    #[test]
    fn verweise_an_geschuetzter_stelle_werden_nicht_aufgeloest() {
        let p = place(&["proj/", ".claude/", ".ssh/id_rsa"]);
        std::os::unix::fs::symlink(
            p.home.join(".ssh/id_rsa"),
            p.home.join(".claude/settings.json"),
        )
        .unwrap();
        assert!(p.policy(|_| {}).protect.is_empty());
    }

    #[test]
    fn fehlende_schutzdateien_landen_nur_bei_schreibrecht_in_guard() {
        let p = place(&["proj/.git/", ".claude/"]);
        let rw = p.policy(|_| {});
        assert!(rw.guard.contains(&p.home.join("proj/.git/config")));
        assert!(rw.guard.contains(&p.home.join(".claude/settings.json")));
        assert!(
            rw.guard
                .contains(&p.home.join(".claude/settings.local.json"))
        );
        assert!(!rw.guard.contains(&p.home.join(".claude/hooks")));
        assert!(!rw.guard.contains(&p.home.join("proj/.git/hooks")));

        let ro = p.policy(|i| {
            i.read_only = true;
            i.fenced = true;
        });
        assert!(ro.guard.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn verweis_als_elternordner_oder_toter_verweis_wird_nie_geschuetzt() {
        let p = place(&["proj/.git/", "ziel/", ".ssh/"]);
        std::os::unix::fs::symlink(p.home.join("ziel"), p.home.join(".claude")).unwrap();
        std::os::unix::fs::symlink(p.home.join("nicht-da"), p.home.join("proj/.git/config"))
            .unwrap();
        let policy = p.policy(|_| {});
        assert!(!policy.protect.contains(&p.home.join("proj/.git/config")));
        assert!(!policy.guard.contains(&p.home.join("proj/.git/config")));
        assert!(!policy.guard.contains(&p.home.join(".claude/settings.json")));
        assert!(
            !policy
                .guard
                .contains(&p.home.join(".claude/settings.local.json"))
        );
    }

    #[test]
    fn schuetzt_konfigurationsdateien_aller_agenten() {
        let cases: &[(HarnessKind, &[&str])] = &[
            (
                HarnessKind::Claude,
                &[
                    ".claude/settings.json",
                    ".claude/settings.local.json",
                    ".claude/hooks/",
                ],
            ),
            (HarnessKind::Codex, &[".codex/config.toml"]),
            (
                HarnessKind::OpenCode,
                &[
                    ".config/opencode/opencode.json",
                    ".config/opencode/opencode.jsonc",
                ],
            ),
            (HarnessKind::Gemini, &[".gemini/settings.json"]),
            (
                HarnessKind::Antigravity,
                &[
                    ".gemini/antigravity-cli/settings.json",
                    ".gemini/config/hooks.json",
                    ".gemini/config/mcp_config.json",
                ],
            ),
            (HarnessKind::Qwen, &[".qwen/settings.json"]),
            (
                HarnessKind::Kimi,
                &[".kimi-code/config.toml", ".kimi-code/mcp.json"],
            ),
        ];
        for (harness, entries) in cases {
            let mut files = vec!["proj/"];
            files.extend_from_slice(entries);
            let p = place(&files);
            let policy = p.policy(|i| i.harness = Some(*harness));
            for entry in *entries {
                let target = p.home.join(entry.trim_end_matches('/'));
                assert!(
                    policy.protect.contains(&target),
                    "{harness:?}: fehlt {entry}"
                );
            }
        }
    }

    #[test]
    fn ecc_homunculus_ist_bei_freien_befehlen_nicht_beschreibbar() {
        let p = place(&["proj/", ".local/share/ecc-homunculus/"]);
        assert_eq!(
            p.access(&p.policy(|_| {}), ".local/share/ecc-homunculus"),
            Some(Access::Write)
        );
        assert_eq!(
            p.access(
                &p.policy(|i| i.fenced = true),
                ".local/share/ecc-homunculus"
            ),
            None
        );
    }

    #[test]
    fn sicherungspfade_unter_linux_sind_verborgen() {
        let p = place(&[
            "proj/",
            ".local/share/dev.devwerft.app/sicherung-arbeit/",
            ".local/share/dev.devwerft.app/sicherungen/",
            ".local/share/dev.devwerft.app/vor-dem-einspielen.json",
        ]);
        let home = p.home.clone();
        let policy = p.policy(|i| i.workdir = &home);
        for rel in [
            ".local/share/dev.devwerft.app/sicherung-arbeit",
            ".local/share/dev.devwerft.app/sicherungen",
            ".local/share/dev.devwerft.app/vor-dem-einspielen.json",
        ] {
            let full = p.home.join(rel);
            assert!(is_secret_place(&full, &p.home), "{rel}");
            assert!(policy.hide.contains(&full), "{rel}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn toter_verweis_an_geheimem_ort_bleibt_in_hide() {
        let p = place(&["proj/"]);
        std::os::unix::fs::symlink(p.home.join("fehlt"), p.home.join(".ssh")).unwrap();
        let home = p.home.clone();
        let policy = p.policy(|i| i.workdir = &home);
        assert!(policy.hide.contains(&p.home.join(".ssh")));
    }
}
