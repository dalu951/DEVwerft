//! Daten der App als eine JSON-Datei: Projektliste, Einstellungen, Ideen und
//! auf Wunsch der Verlauf. Welche Dateien dazugehören, steht in einer festen
//! Liste. Tokens und Schlüssel liegen im Schlüsselbund und kommen nie hinein,
//! ebenso wenig die Kopplung mit dem Handy und die Spiegel.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{BackupError, Key};
use crate::automation::portable;
use crate::care::scan_secrets;
use crate::forge::{Account, account_host, default_host};
use crate::models::ModelSettings;
use crate::storage::write_atomic;

const FORMAT: &str = "devwerft-app-daten";
const VERSION: u32 = 1;
const ACCOUNTS: &str = "config/accounts.json";
const MODELS: &str = "config/models.json";

/// Bekannt nur ohne Berichte und ausgeschaltet, siehe [`portable`].
const AUTOMATIONS: &str = "data/automationen.json";

const FILES: [&str; 16] = [
    ACCOUNTS,
    MODELS,
    "config/projects.json",
    "config/autopilot.json",
    "config/budget.json",
    "config/ci-waechter.json",
    "config/ideen.json",
    "config/learning.json",
    "config/pruefungen.json",
    "config/security-watch.json",
    "config/verlauf.json",
    "config/wachhalten.json",
    AUTOMATIONS,
    "data/journeys.json",
    "data/usage.jsonl",
    "data/vorlieben.json",
];
const FOLDERS: [&str; 1] = ["data/ideas"];
/// Gespräche und Protokolle: können Vertrauliches enthalten, nur auf Wunsch.
const HISTORY_FOLDERS: [&str; 3] = ["data/evals", "data/flows", "data/history"];

/// Unterordner im Sicherungsordner für die täglichen App-Daten.
pub const DAILY_FOLDER: &str = "app-daten";
const DAILY_KEPT: usize = 14;

/// Konfig- und Datenordner der App. Auf manchen Systemen ist es derselbe.
#[derive(Debug, Clone)]
pub struct AppDirs {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl AppDirs {
    fn locate(&self, name: &str) -> Option<PathBuf> {
        let (area, rest) = name.split_once('/')?;
        match area {
            "config" => Some(self.config.join(rest)),
            "data" => Some(self.data.join(rest)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppData {
    format: String,
    version: u32,
    pub created: i64,
    pub app_version: String,
    files: BTreeMap<String, String>,
    /// Einstellungen der Oberfläche (Sprache, Aussehen …).
    #[serde(default)]
    pub ui: BTreeMap<String, String>,
    /// Weggelassen, weil etwas darin nach Zugangsdaten aussieht.
    #[serde(default)]
    pub left_out: Vec<String>,
}

impl AppData {
    pub fn collect(
        dirs: &AppDirs,
        with_history: bool,
        app_version: &str,
        now: i64,
    ) -> Result<Self, BackupError> {
        let mut names: Vec<String> = FILES.iter().map(|f| f.to_string()).collect();
        let history = HISTORY_FOLDERS.iter().filter(|_| with_history);
        for folder in FOLDERS.iter().chain(history) {
            let Some(path) = dirs.locate(folder) else {
                continue;
            };
            for entry in fs::read_dir(path).into_iter().flatten().flatten() {
                names.push(format!("{folder}/{}", entry.file_name().to_string_lossy()));
            }
        }
        let mut data = Self {
            format: FORMAT.into(),
            version: VERSION,
            created: now,
            app_version: app_version.into(),
            files: BTreeMap::new(),
            ui: BTreeMap::new(),
            left_out: Vec::new(),
        };
        for name in names.into_iter().filter(|n| allowed(n)) {
            let Some(path) = dirs.locate(&name) else {
                continue;
            };
            let text = fs::read_to_string(&path).map(|text| match name.as_str() {
                AUTOMATIONS => portable(&text).unwrap_or_default(),
                _ => text,
            });
            match text {
                Ok(text) if text.is_empty() && name == AUTOMATIONS => data.left_out.push(name),
                // Eine beschädigte Datei machte sonst die ganze Sicherung unbrauchbar.
                Ok(text) if name.ends_with(".json") && !is_json(&text) => data.left_out.push(name),
                Ok(text) if scan_secrets(&name, &text).is_empty() => {
                    data.files.insert(name, text);
                }
                Ok(_) => data.left_out.push(name),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(BackupError::Io(format!("{}: {e}", path.display()))),
            }
        }
        Ok(data)
    }

    pub fn to_text(&self) -> Result<String, BackupError> {
        serde_json::to_string_pretty(self).map_err(|e| BackupError::Io(e.to_string()))
    }

    /// Liest eine Datei und prüft sie vollständig, bevor etwas geschrieben wird.
    pub fn parse(text: &str) -> Result<Self, BackupError> {
        let invalid = |why: String| BackupError::InvalidAppData(why);
        let data: Self = serde_json::from_str(text).map_err(|e| invalid(e.to_string()))?;
        if data.format != FORMAT {
            return Err(invalid("unbekanntes Format".into()));
        }
        if data.version > VERSION {
            return Err(invalid(
                "Sie stammt aus einer neueren Version von DEVwerft.".into(),
            ));
        }
        for (name, content) in &data.files {
            if !allowed(name) {
                return Err(invalid(format!("unerwarteter Eintrag {name}")));
            }
            if name.ends_with(".json") {
                serde_json::from_str::<Value>(content)
                    .map_err(|e| invalid(format!("{name}: {e}")))?;
            }
        }
        Ok(data)
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    /// Ersetzt die enthaltenen Dateien. Andere Dateien der App bleiben.
    pub fn apply(&self, dirs: &AppDirs) -> Result<(), BackupError> {
        let mut ready = Vec::new();
        for (name, content) in &self.files {
            let Some(path) = dirs.locate(name).filter(|_| allowed(name)) else {
                continue;
            };
            let content = match name.as_str() {
                ACCOUNTS => safe_accounts(content, &path)?,
                MODELS => safe_models(content, &path)?,
                AUTOMATIONS => portable(content).ok_or_else(|| {
                    BackupError::InvalidAppData(format!("{AUTOMATIONS}: nicht lesbar"))
                })?,
                _ => content.clone(),
            };
            ready.push((path, content));
        }
        for (path, content) in ready {
            write_atomic(&path, content.as_bytes())?;
        }
        Ok(())
    }
}

fn is_json(text: &str) -> bool {
    serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

fn allowed(name: &str) -> bool {
    FILES.contains(&name)
        || FOLDERS.iter().chain(&HISTORY_FOLDERS).any(|folder| {
            name.strip_prefix(folder)
                .and_then(|rest| rest.strip_prefix('/'))
                .and_then(|file| file.strip_suffix(".json"))
                .is_some_and(|stem| {
                    !stem.is_empty()
                        && stem
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                })
        })
}

/// Tokens hängen im Schlüsselbund an der Kennung des Kontos. Eine veränderte
/// Datei könnte ein bekanntes Konto auf einen fremden Server zeigen lassen.
/// Deshalb muss die Kennung zur Adresse passen, und vorhandene Konten bleiben.
fn safe_accounts(text: &str, current: &Path) -> Result<String, BackupError> {
    let parse = |text: &str| {
        serde_json::from_str::<Vec<Account>>(text)
            .map_err(|e| BackupError::InvalidAppData(format!("{ACCOUNTS}: {e}")))
    };
    let mut accounts: Vec<Account> = crate::damaged::read(current)?;
    for account in parse(text)? {
        let host = account
            .base_url
            .as_deref()
            .map(|b| b.split("://").nth(1).unwrap_or(b))
            .unwrap_or_else(|| default_host(account.kind));
        let genuine = account_host(&account).is_some()
            && account
                .id
                .strip_prefix(host)
                .is_some_and(|rest| rest.starts_with('/'));
        if genuine && accounts.iter().all(|a| a.id != account.id) {
            accounts.push(account);
        }
    }
    serde_json::to_string_pretty(&accounts).map_err(|e| BackupError::Io(e.to_string()))
}

/// Wie bei den Konten: Ein vorhandenes Modell-Backend behält seine Adresse und
/// seine Zuordnungen. Neu importierte Profile müssen eine gültige Adresse haben.
fn safe_models(text: &str, current: &Path) -> Result<String, BackupError> {
    let parse = |text: &str| {
        serde_json::from_str::<ModelSettings>(text)
            .map_err(|e| BackupError::InvalidAppData(format!("{MODELS}: {e}")))
    };
    let known: ModelSettings = crate::damaged::read(current)?;
    let mut settings = parse(text)?;
    settings.profiles.retain(|p| {
        known.profiles.iter().all(|k| k.id != p.id)
            && crate::url::validate_http_url(&p.base_url, true, false).is_ok()
    });
    settings.profiles.extend(known.profiles);
    let mut use_for = known.use_for;
    for (harness, id) in settings.use_for {
        if settings.profiles.iter().any(|p| p.id == id) {
            use_for.entry(harness).or_insert(id);
        }
    }
    settings.use_for = use_for;
    let mut alone = known.alone;
    for (harness, id) in settings.alone {
        if settings.profiles.iter().any(|p| p.id == id) {
            alone.entry(harness).or_insert(id);
        }
    }
    settings.alone = alone;
    serde_json::to_string_pretty(&settings).map_err(|e| BackupError::Io(e.to_string()))
}

/// Erkennt eine verschlüsselte Datei an ihrem Anfang.
const SEALED: &[u8] = b"age-encryption.org/";

/// Text einer Datei mit App-Daten, auch einer geschützten.
pub fn open_text(bytes: &[u8], keys: &[Key]) -> Result<String, BackupError> {
    let plain = if bytes.starts_with(SEALED) {
        keys.iter()
            .find_map(|key| key.open_bytes(bytes).ok())
            .ok_or(BackupError::Locked)?
    } else {
        bytes.to_vec()
    };
    String::from_utf8(plain).map_err(|e| BackupError::InvalidAppData(e.to_string()))
}

fn ending(key: Option<&Key>) -> String {
    match key {
        Some(key) => format!("-{}.json.age", key.id()),
        None => ".json".into(),
    }
}

/// Die Tage im Ordner mit dieser Endung, ältester zuerst.
fn days(dir: &Path, ending: &str) -> Result<Vec<PathBuf>, BackupError> {
    let mut days: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(ending))
        .map(|e| e.path())
        .collect();
    days.sort();
    Ok(days)
}

/// Legt die App-Daten neben die Projekte, je Tag eine Datei, mit `key`
/// verschlüsselt. Alte Tage verschwinden, unveränderte Daten werden nicht noch
/// einmal geschrieben.
pub fn save_daily(
    folder: &Path,
    data: &AppData,
    day: &str,
    key: Option<&Key>,
) -> Result<(), BackupError> {
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing(folder.display().to_string()));
    }
    let dir = folder.join(DAILY_FOLDER);
    fs::create_dir_all(&dir)?;
    let ending = ending(key);
    let mut days = days(&dir, &ending)?;
    let same = days
        .last()
        .and_then(|p| fs::read(p).ok())
        .and_then(|bytes| open_text(&bytes, key.map(std::slice::from_ref).unwrap_or_default()).ok())
        .and_then(|t| AppData::parse(&t).ok())
        .is_some_and(|last| last.files == data.files);
    if same {
        return Ok(());
    }
    let file = dir.join(format!("{day}{ending}"));
    let text = data.to_text()?;
    match key {
        Some(key) => write_atomic(&file, &key.seal_bytes(text.as_bytes())?)?,
        None => write_atomic(&file, text.as_bytes())?,
    }
    days.retain(|p| *p != file);
    let surplus = (days.len() + 1).saturating_sub(DAILY_KEPT);
    for old in days.iter().take(surplus) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

/// Verschlüsselt offene Tage. Eine vorhandene geschützte Datei wird zuerst
/// entschlüsselt und gegen die offene verglichen; fehlt sie, ist sie beschädigt
/// oder weicht ab, wird sie atomar neu geschrieben. Die offene Datei
/// verschwindet erst nach erfolgreicher Rückleseprüfung.
pub(super) fn seal_daily(folder: &Path, key: &Key) -> Result<usize, BackupError> {
    let dir = folder.join(DAILY_FOLDER);
    if !dir.is_dir() {
        return Ok(0);
    }
    let open = days(&dir, ".json")?;
    for file in &open {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let day = name.trim_end_matches(".json");
        let sealed = dir.join(format!("{day}{}", ending(Some(key))));
        let plain = fs::read(file)?;
        let matches = sealed.is_file()
            && fs::read(&sealed)
                .and_then(|b| key.open_bytes(&b))
                .is_ok_and(|opened| opened == plain);
        if !matches {
            let bytes = key.seal_bytes(&plain)?;
            write_atomic(&sealed, &bytes)?;
            let back = fs::read(&sealed)
                .and_then(|b| key.open_bytes(&b))
                .map_err(|_| BackupError::Damaged(name.to_string()))?;
            if back != plain {
                return Err(BackupError::Damaged(name.into_owned()));
            }
        }
        fs::remove_file(file)?;
    }
    Ok(open.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_daily_ersetzt_beschaedigte_oder_abweichende_age_datei_vor_dem_loeschen() {
        let lab = tempfile::tempdir().unwrap();
        let dir = lab.path().join(DAILY_FOLDER);
        fs::create_dir_all(&dir).unwrap();
        let key = Key::generate();

        let plain = br#"{"ok":true}"#;
        let open = dir.join("2026-12-30.json");
        let sealed = dir.join(format!("2026-12-30{}", ending(Some(&key))));

        // Beschädigte Zieldatei darf nicht zum Löschen der offenen Datei führen,
        // sondern wird atomar durch die verschlüsselte Fassung ersetzt.
        fs::write(&open, plain).unwrap();
        fs::write(&sealed, b"kaputt").unwrap();
        assert_eq!(seal_daily(lab.path(), &key).unwrap(), 1);
        assert!(!open.exists());
        assert_eq!(key.open_bytes(&fs::read(&sealed).unwrap()).unwrap(), plain);

        // Abweichende Zieldatei wird ebenfalls neu geschrieben.
        fs::write(&open, plain).unwrap();
        fs::write(&sealed, key.seal_bytes(br#"{"ok":false}"#).unwrap()).unwrap();
        assert_eq!(seal_daily(lab.path(), &key).unwrap(), 1);
        assert!(!open.exists());
        assert_eq!(key.open_bytes(&fs::read(&sealed).unwrap()).unwrap(), plain);
    }
}
