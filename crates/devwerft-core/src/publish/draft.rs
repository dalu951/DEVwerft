//! Eine Fassung erst zeigen, dann übernehmen (ADR-0151). Ein Entwurf liegt unter
//! einer eigenen Adresse beim selben Ziel. Seine Dateien bleiben auf diesem Rechner,
//! damit später genau sie online gehen und kein neuer Bau.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tempfile::TempDir;

use super::exchange::{Stage, main_route, stores_elsewhere};
use super::homescreen;
use super::host::{Host, PublishError};
use super::live::{Eyes, Flaw, Sight, Wanted, settle};
use super::model::{Publication, Target, WebspaceTarget};
use super::offline::{Offline, WORKER};
use super::prepare::{Site, SiteFile, digests, routes_at};
use crate::care::Licenses;
use crate::stranger::{Report, Survey};

/// So oft wird ein neuer Entwurf höchstens angesehen, und so oft, ob ein verworfener weg ist.
const ROUNDS: u32 = 3;
/// Steht auf jeder Seite eines Entwurfs: nichts für Suchmaschinen, und daran lässt
/// er sich von der Fassung für alle unterscheiden.
const MARK: &str = r#"<meta name="robots" content="noindex, nofollow" data-devwerft="entwurf">"#;
const PREFIX: &str = "entwurf-";
const NOTE: &str = "entwurf.json";
const FILES: &str = "dateien";

/// Wessen Einträge jemand ändert, der den Entwurf ausprobiert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Entries {
    /// Der Entwurf fängt für jeden leer an.
    Own,
    /// Im selben Browser liegen dieselben Einträge wie auf der Seite für alle.
    Browser,
    /// Der Entwurf spricht mit demselben Server oder derselben Datenbank.
    Everyone,
}

/// Eine Fassung, die nur sieht, wer den Link hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub at: i64,
    pub commit: String,
    /// Nummer bei Netlify oder Name des Ordners auf dem Webspace.
    pub place: String,
    pub url: Option<String>,
    /// Alles ist übertragen. Sonst brach es ab, und Reste liegen vielleicht noch dort.
    pub ready: bool,
    /// Beim Nachsehen lief er.
    pub checked: bool,
    /// Beim Nachsehen klappte das nicht.
    #[serde(default)]
    pub flaw: Option<Flaw>,
    pub entries: Entries,
}

impl Draft {
    pub(super) fn new(commit: &str, place: String, url: Option<String>) -> Self {
        Self {
            at: 0,
            commit: commit.to_string(),
            place,
            url,
            ready: false,
            checked: false,
            flaw: None,
            entries: Entries::Own,
        }
    }
}

fn local(err: impl std::fmt::Display) -> PublishError {
    PublishError::Local(err.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 128 Bit Zufall: Wer den Link nicht hat, findet den Ordner nicht.
pub(super) fn draft_name() -> Result<String, PublishError> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(local)?;
    Ok(format!("{PREFIX}{}", hex(&random)))
}

/// Nur solche Ordner legt DEVwerft für Entwürfe an, und nur solche löscht es ganz.
pub(super) fn is_draft_name(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub(super) fn draft_url(space: &WebspaceTarget, name: &str) -> String {
    format!("{}/{name}", space.url.trim_end_matches('/'))
}

static ROOTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:\b(?:src|href)\s*=\s*["']?|\burl\(\s*["']?|\bimport\s*["']|\bfrom\s*["'])/([^/"'\s>)?#][^"'\s>)?#]*|)(?:["'\s>)?#])"#,
    )
    .expect("Muster")
});
static WHOLE_PAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<(?:!doctype|html|head|title)\b").expect("Muster"));

fn is_page(path: &str) -> bool {
    let path = path.to_lowercase();
    path.ends_with(".html") || path.ends_with(".htm")
}

impl Site {
    /// Holt sich die Seite eigene Dateien von der Hauptadresse (`/app.js`)? In einem
    /// Unterordner träfe sie dort auf die Fassung für alle oder auf nichts.
    pub fn rooted(&self) -> bool {
        self.files
            .iter()
            .filter(|f| is_page(&f.path) || f.path.ends_with(".css"))
            .filter_map(|f| self.read_text(&f.path))
            .any(|text| {
                ROOTED
                    .captures_iter(&text)
                    .any(|c| self.file(&format!("/{}", &c[1])).is_some())
            })
    }

    /// Dieselbe Seite als Entwurf: nicht für Suchmaschinen und ohne den Vorrat für
    /// unterwegs, sonst ließe sie sich nach dem Verwerfen noch öffnen.
    fn as_draft(&self) -> Result<Site, PublishError> {
        let (work, root) = copy_files(&self.root, &self.files)?;
        for file in &self.files {
            if self.offline.is_some() && file.path == WORKER {
                fs::write(root.join(WORKER), "// Entwurf\n").map_err(local)?;
            }
            let Some(html) = is_page(&file.path)
                .then(|| self.read_text(&file.path))
                .flatten()
            else {
                continue;
            };
            // Bruchstücke, die ein Skript nachlädt, bleiben, wie sie sind.
            if file.path == "index.html" || WHOLE_PAGE.is_match(&html) {
                let at = homescreen::place(&html);
                let marked = format!("{}{MARK}{}", &html[..at], &html[at..]);
                fs::write(root.join(&file.path), marked).map_err(local)?;
            }
        }
        let paths = self.files.iter().map(|f| f.path.clone()).collect();
        Ok(Site {
            _work: work,
            files: digests(&root, paths)?,
            root,
            server: self.server,
            commit: self.commit.clone(),
            needs_server: self.needs_server,
            app: self.app,
            offline: None,
            no_legal: self.no_legal,
            survey: self.survey.clone(),
            licenses: self.licenses.clone(),
        })
    }
}

fn copy_into(from: &Path, files: &[SiteFile], to: &Path) -> Result<(), PublishError> {
    for file in files {
        let target = to.join(&file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(local)?;
        }
        fs::copy(from.join(&file.path), target)
            .map_err(|e| local(format!("{}: {e}", file.path)))?;
    }
    Ok(())
}

fn copy_files(from: &Path, files: &[SiteFile]) -> Result<(TempDir, PathBuf), PublishError> {
    let work = tempfile::Builder::new()
        .prefix("devwerft-entwurf-")
        .tempdir()
        .map_err(local)?;
    let root = work.path().join("seite");
    fs::create_dir(&root).map_err(local)?;
    copy_into(from, files, &root)?;
    Ok((work, root))
}

/// Was neben den Dateien aufgehoben wird, um sie später ohne neuen Bau zu übernehmen.
#[derive(Serialize, Deserialize)]
struct Note {
    commit: String,
    files: Vec<SiteFile>,
    needs_server: bool,
    app: bool,
    offline: Option<Offline>,
    no_legal: bool,
    licenses: Licenses,
    /// Aus dem Stand gelesen.
    survey: Report,
    /// Was der Mensch vor dem Zeigen gesehen hat.
    stranger: Report,
}

/// Die Dateien der Entwürfe, je Projekt höchstens einer.
pub struct DraftShelf {
    dir: PathBuf,
}

impl DraftShelf {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn place(&self, project: &Path) -> PathBuf {
        let name = Sha1::digest(project.to_string_lossy().as_bytes());
        self.dir.join(hex(&name))
    }

    fn keep(&self, project: &Path, site: &Site, stranger: &Report) -> Result<(), PublishError> {
        self.clear(project)?;
        let place = self.place(project);
        let files = place.join(FILES);
        fs::create_dir_all(&files).map_err(local)?;
        copy_into(&site.root, &site.files, &files)?;
        let note = Note {
            commit: site.commit.clone(),
            files: site.files.clone(),
            needs_server: site.needs_server,
            app: site.app,
            offline: site.offline,
            no_legal: site.no_legal,
            licenses: site.licenses.clone(),
            survey: site.survey.report.clone(),
            stranger: stranger.clone(),
        };
        let text = serde_json::to_string(&note).map_err(local)?;
        crate::storage::write_atomic(&place.join(NOTE), text.as_bytes()).map_err(local)
    }

    /// Genau die Dateien, aus denen der Entwurf entstand, und was damals über sie
    /// bekannt war. Fehlt eine oder ist sie verändert, gibt es nichts.
    pub fn take(&self, project: &Path, draft: &Draft) -> Result<(Site, Report), PublishError> {
        let lost = |_| PublishError::DraftLost;
        let place = self.place(project);
        let text = fs::read_to_string(place.join(NOTE)).map_err(|_| PublishError::DraftLost)?;
        let note: Note = serde_json::from_str(&text).map_err(|_| PublishError::DraftLost)?;
        let (work, root) = copy_files(&place.join(FILES), &note.files).map_err(lost)?;
        let paths = note.files.iter().map(|f| f.path.clone()).collect();
        if note.commit != draft.commit || digests(&root, paths).map_err(lost)? != note.files {
            return Err(PublishError::DraftLost);
        }
        let site = Site {
            _work: work,
            root,
            server: false,
            commit: note.commit,
            files: note.files,
            needs_server: note.needs_server,
            app: note.app,
            offline: note.offline,
            no_legal: note.no_legal,
            survey: Survey::known(note.survey),
            licenses: note.licenses,
        };
        Ok((site, note.stranger))
    }

    fn clear(&self, project: &Path) -> Result<(), PublishError> {
        match fs::remove_dir_all(self.place(project)) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(local(err)),
            _ => Ok(()),
        }
    }
}

/// Zeigt `site` unter einer eigenen Adresse. Ein früherer Entwurf verschwindet vorher.
#[allow(clippy::too_many_arguments)]
pub fn show_draft(
    host: &dyn Host,
    eyes: &dyn Eyes,
    shelf: &DraftShelf,
    (site, stranger): (&Site, &Report),
    entry: &mut Publication,
    at: i64,
    stage: &mut dyn FnMut(Stage),
    saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
) -> Result<(), PublishError> {
    if !entry.can_draft() {
        return Err(PublishError::DraftOffline);
    }
    let folder = matches!(entry.target, Target::Webspace(_));
    if site.server || (folder && site.rooted()) {
        return Err(local("Dieses Produkt lässt sich nicht als Entwurf zeigen."));
    }
    withdraw_draft(host, eyes, shelf, entry, saved)?;
    let copy = site.as_draft()?;
    shelf.keep(&entry.project, site, stranger)?;
    let mut progress = |done, total| stage(Stage::Uploading { done, total });
    if let Err(err) = host.show(&copy, entry, &mut progress, saved) {
        // Bleibt etwas liegen, muss es der Mensch noch verwerfen können.
        let cleared = match &entry.draft {
            Some(draft) => host.withdraw(draft, entry).is_ok(),
            None => true,
        };
        if cleared {
            entry.draft = None;
            shelf.clear(&entry.project)?;
        }
        saved(entry)?;
        return Err(err);
    }
    let elsewhere = stores_elsewhere(site);
    let Some(draft) = &mut entry.draft else {
        return Err(local("Falsches Ziel."));
    };
    draft.at = at;
    draft.ready = true;
    draft.entries = match (elsewhere, folder) {
        (true, _) => Entries::Everyone,
        (false, true) => Entries::Browser,
        (false, false) => Entries::Own,
    };
    let url = draft.url.clone().unwrap_or_default();
    saved(entry)?;

    stage(Stage::CheckingNew);
    let route = main_route(routes_at(&entry.project, &site.commit), elsewhere);
    let wanted = Wanted {
        site: Some(&copy),
        route: route.as_ref(),
        old: None,
    };
    let sight = settle(eyes, &url, &wanted, ROUNDS);
    if let Some(draft) = &mut entry.draft {
        match sight {
            Sight::Works { gaps, .. } => draft.checked = !gaps,
            Sight::Broken(flaw) => draft.flaw = Some(flaw),
            Sight::Unclear(_) => {}
        }
    }
    saved(entry)
}

/// Verwirft den Entwurf, falls es einen gibt, und sieht nach, ob er wirklich weg ist.
pub fn withdraw_draft(
    host: &dyn Host,
    eyes: &dyn Eyes,
    shelf: &DraftShelf,
    entry: &mut Publication,
    saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
) -> Result<(), PublishError> {
    let Some(draft) = entry.draft.clone() else {
        return Ok(());
    };
    host.withdraw(&draft, entry)?;
    if let Some(url) = &draft.url {
        let mut round = 0;
        while eyes.page(url).is_some_and(|page| page.contains(MARK)) {
            round += 1;
            if round == ROUNDS || !eyes.rest(round - 1) {
                return Err(PublishError::DraftVisible);
            }
        }
    }
    entry.draft = None;
    saved(entry)?;
    shelf.clear(&entry.project)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordner_sind_nicht_zu_erraten_und_eindeutig_erkennbar() {
        let name = draft_name().unwrap();
        assert!(is_draft_name(&name) && name != draft_name().unwrap());
        for other in ["", "entwurf-", "entwurf-../../x", "entwurf-1234", "htdocs"] {
            assert!(!is_draft_name(other), "{other}");
        }
    }

    #[test]
    fn verweise_auf_die_hauptadresse() {
        let found = |text: &str| ROOTED.captures(text).map(|c| c[1].to_string());
        for (text, path) in [
            (r#"<script src="/a/b.js">"#, Some("a/b.js")),
            (r#"<script src=/a.js>"#, Some("a.js")),
            (r#"<a href="/">"#, Some("")),
            (r#"<a href='/x.html?y=1'>"#, Some("x.html")),
            ("url(/bild.png)", Some("bild.png")),
            (r#"<script src="a/b.js">"#, None),
            (r#"<script src="//cdn.de/b.js">"#, None),
            (r#"<a href="https://a.de/">"#, None),
        ] {
            assert_eq!(found(text).as_deref(), path, "{text}");
        }
    }
}
