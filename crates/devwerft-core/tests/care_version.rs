//! Neue Versionen vorbereiten (ADR-0160), mit echtem Git und einem
//! nachgebauten Dienst: wann, was hineinkommt und was nie geschieht.

#[path = "common/registry.rs"]
mod registry;

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::care::autopilot::{
    AutopilotStore, Counter, OwnVersion, Service, Settings, Shop, Text, VERSION_PREFIX, Versions,
    Why, prepare_version,
};
use devwerft_core::care::{create_release, plan_release};
use devwerft_core::forge::{
    CiCheck, CiState, ForgeError, Gate, NewPullRequest, PullRequest, PullState, Standing,
};
use devwerft_core::git::Repo;
use devwerft_core::project::{HintArea, overview};
use registry::Registry;

const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;
const DATE: &str = "2026-12-31";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {said}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Dienst, eine Entwicklerin mit eigenem Klon und der Rechner mit DEVwerft.
struct World {
    dir: tempfile::TempDir,
    store: AutopilotStore,
    osv: Registry,
    clock: Cell<i64>,
    main: Cell<CiState>,
    state: Cell<PullState>,
    draft: Cell<bool>,
    gate: Cell<Gate>,
    pull: RefCell<Option<NewPullRequest>>,
    opened: Cell<u64>,
    said: RefCell<Vec<String>>,
    mute: Cell<bool>,
}

impl World {
    fn new() -> Self {
        let world = Self::untagged();
        world.commit("package.json", PACKAGE, "chore: Start");
        world.tag("v1.0.0");
        world
    }

    fn untagged() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dunce::canonicalize(dir.path()).unwrap();
        git(&home, &["init", "-q", "--bare", "-b", "main", "dienst"]);
        for who in ["ada", "rechner"] {
            git(&home, &["init", "-q", "-b", "main", who]);
            let place = home.join(who);
            git(&place, &["config", "user.name", who]);
            git(&place, &["config", "user.email", "a@example.org"]);
            git(&place, &["config", "core.autocrlf", "false"]);
            git(&place, &["remote", "add", "origin", "../dienst"]);
        }
        let store = AutopilotStore::new(&home.join("autopilot.json"));
        let world = Self {
            dir,
            store,
            osv: Registry::default(),
            clock: Cell::new(chrono::Utc::now().timestamp()),
            main: Cell::new(CiState::Success),
            state: Cell::new(PullState::Open),
            draft: Cell::new(false),
            gate: Cell::new(Gate::Free),
            pull: RefCell::default(),
            opened: Cell::new(0),
            said: RefCell::default(),
            mute: Cell::new(false),
        };
        world.switch(true);
        world.commit("a.txt", "a", "chore: Anfang");
        git(&world.at("rechner"), &["fetch", "-q"]);
        git(
            &world.at("rechner"),
            &["reset", "-q", "--hard", "origin/main"],
        );
        world
    }

    fn switch(&self, on: bool) {
        let settings = Settings {
            enabled: true,
            prepare_versions: on,
            ..Settings::default()
        };
        self.store.set_settings("/p", settings, 0).unwrap();
    }

    fn at(&self, who: &str) -> PathBuf {
        dunce::canonicalize(self.dir.path()).unwrap().join(who)
    }

    fn commit(&self, file: &str, text: &str, message: &str) {
        let ada = self.at("ada");
        fs::write(ada.join(file), text).unwrap();
        git(&ada, &["add", "."]);
        git(&ada, &["commit", "-q", "-m", message]);
        git(&ada, &["push", "-q", "origin", "HEAD:main"]);
    }

    fn change(&self, message: &str) {
        self.commit("a.txt", message, message);
    }

    fn tag(&self, name: &str) {
        git(&self.at("ada"), &["tag", name]);
        git(&self.at("ada"), &["push", "-q", "origin", name]);
        // Der Lauf nach Zeitplan holt auch die Tags.
        git(&self.at("rechner"), &["fetch", "-q", "--tags"]);
    }

    fn try_look(&self, later: i64) -> Result<Option<OwnVersion>, String> {
        self.clock.set(self.clock.get() + later);
        let root = self.at("rechner");
        let shop = Shop {
            root: &root,
            base: "main",
            fetch: None,
            push: None,
            http: &self.osv,
            scratch: self.at("probe"),
            date: DATE.into(),
        };
        let done = prepare_version(&self.store, "/p", self, &shop, self.clock.get());
        // Was auch geschieht: kein Tag, kein Rest, der Ordner bleibt in Ruhe.
        let tags = git(&self.at("dienst"), &["tag"]);
        assert!(tags.is_empty() || tags == "v1.0.0", "{tags}");
        assert_eq!(git(&root, &["status", "--porcelain"]), "");
        assert_eq!(git(&root, &["branch", "--format=%(refname:short)"]), "main");
        assert_eq!(git(&root, &["worktree", "list"]).lines().count(), 1);
        done
    }

    fn look(&self, later: i64) -> Option<OwnVersion> {
        self.try_look(later).unwrap()
    }

    fn versions(&self) -> Versions {
        self.store.load().unwrap().projects["/p"].versions.clone()
    }

    fn own(&self) -> OwnVersion {
        self.versions().own.unwrap()
    }

    fn branch(&self) -> String {
        self.pull.borrow().as_ref().unwrap().head.clone()
    }

    /// Eine Datei auf dem Zweig des Vorschlags.
    fn shown(&self, file: &str) -> String {
        let place = format!("{}:{file}", self.branch());
        git(&self.at("dienst"), &["show", &place]) + "\n"
    }

    /// Ein Mensch ändert den Vorschlag selbst.
    fn edit(&self, work: impl FnOnce(&Path)) {
        let ada = self.at("ada");
        git(&ada, &["fetch", "-q"]);
        git(
            &ada,
            &[
                "switch",
                "-q",
                "--detach",
                &format!("origin/{}", self.branch()),
            ],
        );
        work(&ada);
        git(&ada, &["commit", "-qam", "Text von Ada"]);
        let target = format!("HEAD:{}", self.branch());
        git(&ada, &["push", "-q", "origin", &target]);
        git(&ada, &["switch", "-q", "main"]);
    }

    fn merge(&self, how: &[&str]) {
        let ada = self.at("ada");
        git(&ada, &["fetch", "-q"]);
        let source = format!("origin/{}", self.branch());
        let mut args = vec!["merge", "-q"];
        args.extend_from_slice(how);
        args.push(&source);
        git(&ada, &args);
        if how.contains(&"--squash") {
            git(&ada, &["commit", "-qm", "Neue Version (#1)"]);
        }
        git(&ada, &["push", "-q", "origin", "main"]);
        self.state.set(PullState::Merged);
    }
}

const PACKAGE: &str = "{\n  \"name\": \"shop\",\n  \"version\": \"1.0.0\"\n}\n";

impl Service for World {
    fn standing(&self, _: u64) -> Result<Standing, ForgeError> {
        let branch = self.branch();
        Ok(Standing {
            state: self.state.get(),
            draft: self.draft.get(),
            sha: git(&self.at("dienst"), &["rev-parse", &branch]),
            head: branch,
            base: "main".into(),
            gate: self.gate.get(),
            landed: None,
        })
    }
    fn merge(&self, _: u64, _: &str) -> Result<(), ForgeError> {
        panic!("eine Version führt nur ein Mensch zusammen")
    }
    fn head(&self, branch: &str) -> Result<String, ForgeError> {
        Ok(git(&self.at("dienst"), &["rev-parse", branch]))
    }
    fn checks(&self, _: &str) -> Result<Vec<CiCheck>, ForgeError> {
        if self.main.get() == CiState::None {
            return Ok(Vec::new());
        }
        Ok(vec![CiCheck {
            name: "test".into(),
            state: self.main.get(),
            url: None,
            log: None,
            skipped: false,
        }])
    }
}

impl Counter for World {
    fn open_pulls(&self) -> Result<Vec<PullRequest>, ForgeError> {
        Ok(Vec::new())
    }
    fn propose(&self, pull: &NewPullRequest) -> Result<PullRequest, ForgeError> {
        self.opened.set(self.opened.get() + 1);
        self.state.set(PullState::Open);
        assert!(pull.head.starts_with(VERSION_PREFIX));
        *self.pull.borrow_mut() = Some(pull.clone());
        Ok(PullRequest {
            number: self.opened.get(),
            title: pull.title.clone(),
            state: "open".into(),
            draft: false,
            author: String::new(),
            head: pull.head.clone(),
            base: pull.base.clone(),
            html_url: format!("https://git/{}", self.opened.get()),
            sha: None,
        })
    }
    fn text(&self, _: u64) -> Result<Text, ForgeError> {
        let pull = self.pull.borrow().clone().unwrap();
        Ok(Text {
            title: pull.title,
            body: pull.body.replace('\n', "\r\n"),
        })
    }
    fn rewrite(&self, _: u64, text: &Text) -> Result<(), ForgeError> {
        if self.mute.get() {
            return Err(ForgeError::Network("weg".into()));
        }
        let mut pull = self.pull.borrow_mut();
        let pull = pull.as_mut().unwrap();
        pull.title = text.title.clone();
        pull.body = text.body.replace("\r\n", "\n");
        Ok(())
    }
    fn say(&self, _: u64, text: &str) -> Result<(), ForgeError> {
        self.said.borrow_mut().push(text.into());
        Ok(())
    }
}

/// Zehn Commits, die sich zusammen lohnen.
fn enough(world: &World) {
    world.change("fix: Absturz beim Start");
    for n in 0..9 {
        world.change(&format!("chore: Kleinkram {n}"));
    }
}

#[test]
fn schlaegt_vor_sobald_es_sich_lohnt() {
    let world = World::new();
    world.change("fix: Absturz beim Start");
    assert!(world.look(0).is_none(), "ein Commit genügt nicht");
    for n in 0..9 {
        world.change(&format!("chore: Kleinkram {n}"));
    }
    for state in [CiState::Failure, CiState::Pending, CiState::None] {
        world.main.set(state);
        assert!(world.look(0).is_none(), "{state:?}");
    }
    world.main.set(CiState::Success);
    world.switch(false);
    assert!(world.look(0).is_none());
    world.switch(true);

    let own = world.look(0).unwrap();
    assert_eq!(
        (own.tag.as_str(), own.why),
        ("v1.0.1", Why::Many { count: 10 })
    );
    let pull = world.pull.borrow().clone().unwrap();
    assert_eq!(
        (pull.title.as_str(), pull.base.as_str()),
        ("chore(release): v1.0.1", "main")
    );
    assert!(
        pull.body
            .contains("Seit v1.0.0 sind 10 Änderungen zusammengekommen.")
    );
    assert!(pull.body.contains("- Absturz beim Start"));
    assert!(world.shown("package.json").contains("\"1.0.1\""));
    let log = world.shown("CHANGELOG.md");
    assert!(
        log.contains("## [1.0.1] – 2026-12-31\n\n### Fehlerbehebungen\n\n- Absturz beim Start")
    );
    assert!(!log.contains("Kleinkram"));

    // Ohne Neues geschieht nichts mehr.
    assert!(world.look(DAY).is_none());
    assert_eq!(world.opened.get(), 1);
    assert_eq!(world.own().sha, own.sha);
}

#[test]
fn ohne_sichtbares_ohne_tag_oder_mit_eigenem_werkzeug_bleibt_es_still() {
    let world = World::new();
    for n in 0..12 {
        world.change(&format!("chore: Kleinkram {n}"));
    }
    assert!(world.look(0).is_none());

    let world = World::untagged();
    enough(&world);
    assert!(world.look(0).is_none(), "nicht jedes Projekt hat Versionen");

    let world = World::new();
    enough(&world);
    world.commit("release-plz.toml", "", "feat: eigenes Werkzeug");
    assert!(world.look(0).is_none());
}

#[test]
fn eine_verbesserung_bleibt_nicht_wochenlang_liegen() {
    let world = World::new();
    world.change("feat: Suche");
    assert!(world.look(0).is_none());
    assert!(world.look(13 * DAY).is_none());
    let own = world.look(DAY + HOUR).unwrap();
    assert_eq!(
        (own.tag.as_str(), own.why),
        ("v1.1.0", Why::Waiting { days: 14 })
    );
}

#[test]
fn sicherheitskorrekturen_warten_nicht() {
    let world = World::new();
    world.change("fix(security): Eingaben prüfen");
    let own = world.look(0).unwrap();
    assert_eq!(own.why, Why::Security);
    assert!(
        world
            .shown("CHANGELOG.md")
            .contains("### Sicherheit\n\n- Eingaben")
    );

    // Auch wenn es kein Commit sagt: Das Paket hatte eine bekannte Lücke.
    let mut world = World::untagged();
    let lock = |ms: &str, qs: &str| {
        format!(
            "{{\"lockfileVersion\": 3, \"packages\": {{\"\": {{}}, \
             \"node_modules/ms\": {{\"version\": \"{ms}\"}}, \
             \"node_modules/qs\": {{\"version\": \"{qs}\"}}}}}}"
        )
    };
    world.osv = Registry::default()
        .hole("GHSA-ms", "ms", &["2.0.0"], Some("2.0.1"))
        .hole("GHSA-qs", "qs", &["6.0.0", "6.0.1"], None);
    world.commit("package.json", PACKAGE, "chore: Start");
    world.commit(
        "package-lock.json",
        &lock("2.0.0", "6.0.0"),
        "chore: Pakete",
    );
    world.tag("v1.0.0");
    world.commit(
        "package-lock.json",
        &lock("2.0.0", "6.0.1"),
        "chore(deps): qs",
    );
    assert!(world.look(0).is_none(), "die Lücke in qs ist noch offen");
    world.commit(
        "package-lock.json",
        &lock("2.0.1", "6.0.1"),
        "chore(deps): ms",
    );
    assert_eq!(world.look(0).unwrap().why, Why::Security);
    let log = world.shown("CHANGELOG.md");
    assert!(
        log.contains("- Sicherheitslücke in `ms` geschlossen (GHSA-ms)\n"),
        "{log}"
    );
    assert!(!log.contains("GHSA-qs"));
}

#[test]
fn derselbe_vorschlag_waechst_mit() {
    let world = World::new();
    enough(&world);
    world.look(0).unwrap();
    world.change("feat: Suche");
    world.look(HOUR);
    assert!(
        !world.shown("CHANGELOG.md").contains("Suche"),
        "nicht nach jedem Commit"
    );
    world.look(6 * HOUR);
    let log = world.shown("CHANGELOG.md");
    assert!(log.contains("## [1.1.0]") && log.contains("- Suche") && log.contains("- Absturz"));
    assert!(!log.contains("1.0.1"));
    assert!(world.shown("package.json").contains("\"1.1.0\""));
    let pull = world.pull.borrow().clone().unwrap();
    assert_eq!(pull.title, "chore(release): v1.1.0");
    assert!(pull.body.contains("- Suche"));

    // Eine Sicherheitskorrektur kommt sofort dazu, Kleinkram gar nicht.
    world.change("fix: schließt CVE-2026-1");
    world.look(HOUR);
    assert!(world.shown("CHANGELOG.md").contains("### Sicherheit"));
    assert_eq!(world.own().why, Why::Security);
    let sha = world.own().sha;
    world.change("chore: Kleinkram");
    world.look(DAY);
    assert_eq!(world.own().sha, sha);
    assert_eq!(world.opened.get(), 1);
    assert!(world.said.borrow().is_empty());
}

#[test]
fn texte_von_menschen_bleiben_stehen() {
    let world = World::new();
    enough(&world);
    world.look(0).unwrap();
    world.edit(|ada| {
        let path = ada.join("CHANGELOG.md");
        let log = fs::read_to_string(&path).unwrap();
        let start = log.find("- Absturz").unwrap();
        let end = start + log[start..].find('\n').unwrap();
        let log = format!(
            "{}- Startet jetzt immer. Danke, Jonas!{}",
            &log[..start],
            &log[end..]
        );
        fs::write(&path, log).unwrap();
    });
    let theirs = git(&world.at("dienst"), &["rev-parse", &world.branch()]);
    world.pull.borrow_mut().as_mut().unwrap().body = "Mein eigener Text".into();
    world.change("feat: Suche");
    world.look(DAY);

    let log = world.shown("CHANGELOG.md");
    assert!(log.contains("## [1.1.0]") && log.contains("### Neue Funktionen\n\n- Suche ("));
    assert!(log.contains("- Startet jetzt immer. Danke, Jonas!\n"));
    assert!(!log.contains("- Absturz beim Start"));
    assert!(world.shown("package.json").contains("\"1.1.0\""));
    assert!(
        world.shown("a.txt").contains("Suche"),
        "der Hauptzweig ist dabei"
    );
    git(
        &world.at("dienst"),
        &["merge-base", "--is-ancestor", &theirs, &world.branch()],
    );
    let pull = world.pull.borrow().clone().unwrap();
    assert_eq!(pull.title, "chore(release): v1.1.0");
    assert_eq!(pull.body, "Mein eigener Text");
    let said = world.said.borrow().clone();
    assert_eq!(said.len(), 1);
    assert!(said[0].contains("- Suche") && !said[0].contains("Absturz"));

    // Auch beim nächsten Mal kommt nur das Neue dazu.
    world.change("feat: Druck");
    world.look(DAY);
    let log = world.shown("CHANGELOG.md");
    assert_eq!(log.matches("- Suche").count(), 1);
    assert!(log.contains("- Druck") && log.contains("Danke, Jonas!"));
    assert!(world.own().touched);
}

#[test]
fn die_nummer_eines_menschen_gilt() {
    let world = World::new();
    enough(&world);
    world.look(0).unwrap();
    world.edit(|ada| {
        for file in ["CHANGELOG.md", "package.json"] {
            let text = fs::read_to_string(ada.join(file)).unwrap();
            fs::write(ada.join(file), text.replace("1.0.1", "2.0.0")).unwrap();
        }
    });
    world.change("feat: Suche");
    world.look(DAY);
    assert_eq!(world.own().tag, "v2.0.0");
    let log = world.shown("CHANGELOG.md");
    assert!(log.contains("## [2.0.0]") && log.contains("- Suche") && !log.contains("1.1.0"));
    assert!(world.shown("package.json").contains("\"2.0.0\""));
}

#[test]
fn bei_widerspruch_oder_entwurf_bleibt_der_vorschlag_wie_er_ist() {
    let world = World::new();
    enough(&world);
    world.look(0).unwrap();
    world.draft.set(true);
    world.change("feat: Suche");
    world.look(DAY);
    assert!(!world.own().touched);
    assert!(!world.shown("CHANGELOG.md").contains("Suche"));
    world.draft.set(false);

    world.edit(|ada| fs::write(ada.join("a.txt"), "Adas Fassung").unwrap());
    let theirs = git(&world.at("dienst"), &["rev-parse", &world.branch()]);
    world.look(DAY);
    assert!(world.own().conflict);
    assert_eq!(world.own().sha, theirs);
    assert_eq!(world.shown("a.txt"), "Adas Fassung\n");
}

#[test]
fn abgelehntes_kommt_erst_mit_genug_neuem_wieder() {
    let world = World::new();
    enough(&world);
    world.look(0).unwrap();
    world.state.set(PullState::Closed);
    assert!(world.look(HOUR).is_none());
    assert!(world.versions().own.is_none());
    world.change("feat: Suche");
    assert!(world.look(DAY).is_none());
    assert_eq!(world.opened.get(), 1);
    world.change("security: Anmeldung");
    let own = world.look(DAY).unwrap();
    // Im Text steht trotzdem alles seit dem letzten Release.
    assert_eq!(own.tag, "v1.1.0");
    assert!(world.shown("CHANGELOG.md").contains("- Absturz beim Start"));
}

#[test]
fn ein_mensch_veroeffentlicht_genau_was_im_text_steht() {
    for how in [&["--no-ff"][..], &["--squash"]] {
        let world = World::new();
        enough(&world);
        world.look(0).unwrap();
        world.merge(how);
        let landed = git(&world.at("ada"), &["rev-parse", "HEAD"]);
        world.look(HOUR);
        assert!(world.own().landed);
        world.change("feat: Suche");
        assert!(world.look(DAY).is_none(), "erst kommt die vorbereitete");
        assert_eq!(world.opened.get(), 1);

        let ada = world.at("ada");
        let repo = Repo::open(&ada).unwrap();
        let plan = plan_release(&repo, DATE).unwrap();
        let ready = plan.prepared.clone().unwrap();
        assert_eq!((plan.tag.as_str(), plan.files.len()), ("v1.0.1", 0));
        assert_eq!(
            (ready.commit.as_str(), ready.later),
            (landed.as_str(), 1),
            "{how:?}"
        );
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let hints = overview(&ada, day, world.clock.get()).hints;
        assert!(hints.iter().any(|h| {
            h.area == HintArea::Releases
                && h.text == "v1.0.1 ist vorbereitet, aber noch nicht veröffentlicht."
        }));

        let before = git(&ada, &["rev-parse", "HEAD"]);
        create_release(&repo, "v1.0.1", DATE).unwrap();
        assert_eq!(git(&ada, &["rev-parse", "v1.0.1^{commit}"]), landed);
        assert_eq!(
            git(&ada, &["rev-parse", "HEAD"]),
            before,
            "kein weiterer Commit"
        );
        let next = plan_release(&repo, DATE).unwrap();
        assert_eq!((next.tag.as_str(), next.entries.len()), ("v1.1.0", 1));
        assert!(next.prepared.is_none());
    }
}

#[test]
fn eine_stoerung_holt_die_beschreibung_spaeter_nach() {
    let world = World::new();
    enough(&world);
    world.look(0).unwrap();
    world.change("feat: Suche");
    world.mute.set(true);
    assert!(world.try_look(DAY).is_err());
    assert!(world.shown("CHANGELOG.md").contains("- Suche"));
    world.mute.set(false);
    world.look(HOUR / 2);
    assert!(
        world
            .pull
            .borrow()
            .as_ref()
            .unwrap()
            .title
            .ends_with("v1.0.1")
    );
    world.look(HOUR);
    assert!(
        world
            .pull
            .borrow()
            .as_ref()
            .unwrap()
            .title
            .ends_with("v1.1.0")
    );
    assert!(!world.own().touched);
}
