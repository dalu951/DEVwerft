//! Geprüfte Updates selbst zusammenführen (ADR-0124): wann es geschieht, wann
//! nie, und was danach mit dem Hauptzweig passiert.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use common::FakeHttp;
use devwerft_core::care::autopilot::{
    AutopilotStore, Event, Hold, Made, Merged, Outcome, OwnProposal, ProjectAutopilot, Service,
    Settings, Size, step_size, tend,
};
use devwerft_core::care::{LockScan, LockedPackage, Unchecked, UncheckedReason};
use devwerft_core::forge::{
    Account, CiCheck, CiState, ForgeError, ForgeKind, Gate, Method, PullState, Standing, client_for,
};

const MINUTE: i64 = 60;
const START: i64 = 1_000_000;
const OWN: &str = "aaaaaaaaaa";
const MAIN: &str = "bbbbbbbbbb";
const LANDED: &str = "cccccccccc";

fn check(state: CiState, skipped: bool) -> CiCheck {
    CiCheck {
        name: "test".into(),
        state,
        url: None,
        log: None,
        skipped,
    }
}

/// Ein Dienst mit einem Vorschlag, bei dem alles stimmt.
struct Host {
    pull: RefCell<Standing>,
    checks: RefCell<HashMap<String, Vec<CiCheck>>>,
    main: RefCell<String>,
    merges: Cell<usize>,
    answer: Cell<Answer>,
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Done,
    /// Zusammengeführt wird erst später.
    Later,
    Refused,
    /// Es klappt, aber die Antwort geht verloren.
    Lost,
}

impl Host {
    fn green() -> Self {
        let green = || vec![check(CiState::Success, false)];
        Self {
            pull: RefCell::new(Standing {
                state: PullState::Open,
                draft: false,
                head: "pflege/abhaengigkeiten-1".into(),
                base: "main".into(),
                sha: OWN.into(),
                gate: Gate::Free,
                landed: None,
            }),
            checks: RefCell::new(HashMap::from([
                (OWN.to_string(), green()),
                (MAIN.to_string(), green()),
            ])),
            main: RefCell::new(MAIN.into()),
            merges: Cell::new(0),
            answer: Cell::new(Answer::Done),
        }
    }

    fn ci(&self, sha: &str, state: CiState) {
        let list = match state {
            CiState::None => Vec::new(),
            state => vec![check(state, false)],
        };
        self.checks.borrow_mut().insert(sha.into(), list);
    }

    fn land(&self) {
        let mut pull = self.pull.borrow_mut();
        pull.state = PullState::Merged;
        pull.landed = Some(LANDED.into());
        *self.main.borrow_mut() = LANDED.into();
    }
}

impl Service for Host {
    fn standing(&self, number: u64) -> Result<Standing, ForgeError> {
        assert_eq!(number, 7);
        Ok(self.pull.borrow().clone())
    }

    fn merge(&self, number: u64, sha: &str) -> Result<(), ForgeError> {
        assert_eq!((number, sha), (7, OWN));
        self.merges.set(self.merges.get() + 1);
        match self.answer.get() {
            Answer::Done => self.land(),
            Answer::Later => {}
            Answer::Refused => {
                return Err(ForgeError::Api {
                    status: 405,
                    message: "nein".into(),
                });
            }
            Answer::Lost => {
                self.land();
                return Err(ForgeError::Network("weg".into()));
            }
        }
        Ok(())
    }

    fn head(&self, branch: &str) -> Result<String, ForgeError> {
        assert_eq!(branch, "main");
        Ok(self.main.borrow().clone())
    }

    fn checks(&self, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        Ok(self.checks.borrow().get(sha).cloned().unwrap_or_default())
    }
}

struct Bench {
    _dir: tempfile::TempDir,
    store: AutopilotStore,
}

fn own() -> OwnProposal {
    OwnProposal {
        number: 7,
        title: "chore(deps): x".into(),
        url: "https://git/7".into(),
        branch: "pflege/abhaengigkeiten-1".into(),
        base: "main".into(),
        sha: OWN.into(),
        size: Size::Small,
        opened: START,
        hold: None,
        asked: None,
        made: Made::default(),
        search: None,
        runs: 0,
        rerun: None,
        stuck: false,
        refreshed: None,
        refreshes: 0,
        rest_until: 0,
        next: None,
    }
}

fn on() -> Settings {
    Settings {
        enabled: true,
        merge_updates: true,
        // Hier geht es nur ums Zusammenführen, der Rest steht in care_mend.rs.
        mend_updates: false,
        ..Settings::default()
    }
}

impl Bench {
    fn new(settings: Settings, own: OwnProposal) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = AutopilotStore::new(&dir.path().join("autopilot.json"));
        store.set_settings("/p", settings, START).unwrap();
        store.proposed("/p", own).unwrap();
        Self { _dir: dir, store }
    }

    fn entry(&self) -> ProjectAutopilot {
        self.store.load().unwrap().projects["/p"].clone()
    }

    fn hold(&self) -> Option<Hold> {
        self.entry().pending.and_then(|p| p.hold)
    }

    /// Minuten nach dem Anlegen. Eine Rücknahme erwartet hier niemand.
    fn look(&self, host: &Host, minutes: i64) -> Result<Option<Event>, String> {
        self.look_back(host, minutes, |_| panic!("keine Rücknahme erwartet"))
    }

    fn look_back(
        &self,
        host: &Host,
        minutes: i64,
        back: impl FnOnce(&Merged) -> Result<String, String>,
    ) -> Result<Option<Event>, String> {
        tend(&self.store, "/p", host, START + minutes * MINUTE, back)
    }
}

/// Ein Vorschlag, der gerade zusammengeführt wurde.
fn merged(host: &Host) -> Bench {
    let bench = Bench::new(on(), own());
    bench.look(host, 10).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Watching);
    bench
}

#[test]
fn gruene_eigene_updates_werden_zusammengefuehrt_und_stehen_im_verlauf() {
    let host = Host::green();
    let bench = Bench::new(on(), own());
    bench.look(&host, 9).unwrap();
    assert_eq!((host.merges.get(), bench.hold()), (0, Some(Hold::Fresh)));

    bench.look(&host, 10).unwrap();
    assert_eq!(host.merges.get(), 1);
    let entry = bench.entry();
    assert!(entry.pending.is_none());
    assert_eq!(entry.merged[0].number, 7);
    assert_eq!(entry.merged[0].commit.as_deref(), Some(LANDED));
    assert!(entry.needs_look());

    host.ci(LANDED, CiState::Success);
    bench.look(&host, 20).unwrap();
    let entry = bench.entry();
    assert_eq!(entry.merged[0].outcome, Outcome::Fine);
    assert!(entry.settings.merge_updates && !entry.needs_look());
}

#[test]
fn im_zweifel_wird_nie_zusammengefuehrt() {
    type Change = fn(&Host);
    let cases: [(Hold, Change); 14] = [
        (Hold::NoCi, |h| h.ci(OWN, CiState::None)),
        (Hold::NoCi, |h| {
            let skipped = vec![check(CiState::Success, true)];
            h.checks.borrow_mut().insert(OWN.into(), skipped);
        }),
        (Hold::CiRed, |h| h.ci(OWN, CiState::Failure)),
        (Hold::CiRunning, |h| h.ci(OWN, CiState::Pending)),
        (Hold::Foreign, |h| h.pull.borrow_mut().sha = MAIN.into()),
        (Hold::Foreign, |h| h.pull.borrow_mut().base = "live".into()),
        (Hold::Foreign, |h| h.pull.borrow_mut().head = "x".into()),
        (Hold::Draft, |h| h.pull.borrow_mut().draft = true),
        (Hold::Blocked, |h| h.pull.borrow_mut().gate = Gate::Blocked),
        (Hold::Behind, |h| h.pull.borrow_mut().gate = Gate::Behind),
        (Hold::Conflict, |h| {
            h.pull.borrow_mut().gate = Gate::Conflict;
        }),
        (Hold::CiRunning, |h| {
            h.pull.borrow_mut().gate = Gate::Waiting;
        }),
        (Hold::BaseRed, |h| h.ci(MAIN, CiState::Failure)),
        (Hold::CiRunning, |h| h.ci(MAIN, CiState::Pending)),
    ];
    for (reason, change) in cases {
        let host = Host::green();
        change(&host);
        let bench = Bench::new(on(), own());
        bench.look(&host, 60).unwrap();
        assert_eq!((host.merges.get(), bench.hold()), (0, Some(reason)));
    }
    let major = Size::Major {
        packages: vec!["svelte".into()],
    };
    for (size, reason) in [(major, Hold::Major), (Size::Unclear, Hold::Unclear)] {
        let host = Host::green();
        let bench = Bench::new(on(), OwnProposal { size, ..own() });
        bench.look(&host, 60).unwrap();
        assert_eq!((host.merges.get(), bench.hold()), (0, Some(reason)));
    }
}

#[test]
fn ohne_erlaubnis_geschieht_nichts() {
    let all = on();
    for settings in [
        Settings {
            merge_updates: false,
            ..all.clone()
        },
        Settings {
            enabled: false,
            ..all.clone()
        },
        Settings {
            propose_updates: false,
            ..all.clone()
        },
        Settings {
            dependencies: false,
            ..all
        },
    ] {
        let host = Host::green();
        let bench = Bench::new(settings, own());
        assert!(!bench.entry().needs_look());
        bench.look(&host, 60).unwrap();
        assert_eq!((host.merges.get(), bench.hold()), (0, None));
    }
}

#[test]
fn was_ein_mensch_erledigt_gilt_nicht_als_eigenes() {
    for state in [PullState::Merged, PullState::Closed] {
        let host = Host::green();
        host.pull.borrow_mut().state = state;
        let bench = Bench::new(on(), own());
        bench.look(&host, 60).unwrap();
        let entry = bench.entry();
        assert!(entry.pending.is_none() && entry.merged.is_empty());
    }
}

#[test]
fn verspaetete_und_verlorene_antworten_zaehlen_trotzdem() {
    // Der Dienst braucht etwas länger. So lange fragt niemand ein zweites Mal.
    let host = Host::green();
    host.answer.set(Answer::Later);
    let bench = Bench::new(on(), own());
    bench.look(&host, 10).unwrap();
    bench.look(&host, 20).unwrap();
    assert_eq!(host.merges.get(), 1);
    host.land();
    bench.look(&host, 30).unwrap();
    assert_eq!(bench.entry().merged.len(), 1);

    // Die Antwort ging verloren.
    let host = Host::green();
    host.answer.set(Answer::Lost);
    let bench = Bench::new(on(), own());
    assert!(bench.look(&host, 10).is_err());
    bench.look(&host, 20).unwrap();
    assert_eq!((host.merges.get(), bench.entry().merged.len()), (1, 1));

    // Eine Ablehnung ist keine offene Anfrage. Danach war es der Mensch.
    let host = Host::green();
    host.answer.set(Answer::Refused);
    let bench = Bench::new(on(), own());
    bench.look(&host, 10).unwrap();
    assert_eq!(bench.hold(), Some(Hold::Refused));
    host.land();
    bench.look(&host, 20).unwrap();
    assert!(bench.entry().merged.is_empty());
}

#[test]
fn nach_dem_ausschalten_steht_auch_verspaetetes_im_verlauf() {
    let off = |bench: &Bench| {
        let settings = Settings {
            merge_updates: false,
            ..on()
        };
        bench.store.set_settings("/p", settings, START).unwrap();
    };
    let host = Host::green();
    host.answer.set(Answer::Later);
    let bench = Bench::new(on(), own());
    bench.look(&host, 10).unwrap();
    off(&bench);
    assert!(bench.entry().needs_look());
    host.land();
    bench.look(&host, 20).unwrap();
    assert_eq!(bench.entry().merged.len(), 1);

    // Geschieht nichts mehr, wird auch nicht noch einmal gefragt.
    let host = Host::green();
    host.answer.set(Answer::Later);
    let bench = Bench::new(on(), own());
    bench.look(&host, 10).unwrap();
    off(&bench);
    bench.look(&host, 60).unwrap();
    assert_eq!(host.merges.get(), 1);
    assert!(!bench.entry().needs_look());
}

#[test]
fn wird_main_rot_kommt_die_ruecknahme_und_es_ist_schluss() {
    let host = Host::green();
    let bench = merged(&host);
    host.ci(LANDED, CiState::Failure);
    // Erst abwarten, ob ein Neustart hilft.
    assert!(bench.look(&host, 20).unwrap().is_none());
    assert!(bench.look(&host, 25).unwrap().is_none());
    let event = bench
        .look_back(&host, 30, |m| {
            assert_eq!(m.commit.as_deref(), Some(LANDED));
            Ok("https://git/8".into())
        })
        .unwrap()
        .unwrap();
    let taken = Outcome::TakenBack {
        url: "https://git/8".into(),
    };
    assert_eq!(event.merged.outcome, taken);
    let entry = bench.entry();
    assert_eq!(entry.merged[0].outcome, taken);
    assert!(
        !entry.settings.merge_updates,
        "erst wieder nach Einschalten"
    );
    assert!(entry.settings.propose_updates && !entry.needs_look());
}

#[test]
fn eine_gescheiterte_ruecknahme_wird_dreimal_versucht() {
    let host = Host::green();
    let bench = merged(&host);
    host.ci(LANDED, CiState::Failure);
    bench.look(&host, 20).unwrap();
    let fail = |_: &Merged| Err("Konflikt".to_string());
    assert!(bench.look_back(&host, 30, fail).unwrap().is_none());
    assert!(bench.look_back(&host, 40, fail).unwrap().is_none());
    let event = bench.look_back(&host, 50, fail).unwrap().unwrap();
    assert_eq!(event.merged.outcome, Outcome::Red);
    assert!(!bench.entry().settings.merge_updates);
}

#[test]
fn rot_zaehlt_nur_wenn_main_rot_bleibt() {
    // Jemand hat es schon behoben.
    let host = Host::green();
    let bench = merged(&host);
    host.ci(LANDED, CiState::Failure);
    *host.main.borrow_mut() = "dddddddddd".into();
    bench.look(&host, 40).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Watching);
    host.ci("dddddddddd", CiState::Success);
    bench.look(&host, 60).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Fine);

    // Ein Neustart macht den Lauf grün. Die Wartezeit beginnt danach neu.
    let host = Host::green();
    let bench = merged(&host);
    host.ci(LANDED, CiState::Failure);
    bench.look(&host, 20).unwrap();
    host.ci(LANDED, CiState::Pending);
    bench.look(&host, 30).unwrap();
    host.ci(LANDED, CiState::Failure);
    bench.look(&host, 40).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Watching);
    host.ci(LANDED, CiState::Success);
    bench.look(&host, 50).unwrap();
    assert!(bench.entry().settings.merge_updates);

    // Auf dem Hauptzweig läuft gar keine CI.
    let host = Host::green();
    let bench = merged(&host);
    bench.look(&host, 60).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Watching);
    bench.look(&host, 25 * 60).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Unwatched);
}

#[test]
fn immer_nur_ein_update_auf_einmal_und_beobachtet_wird_auch_nach_dem_ausschalten() {
    let host = Host::green();
    let bench = merged(&host);
    bench.store.proposed("/p", own()).unwrap();
    host.pull.borrow_mut().state = PullState::Open;
    bench.look(&host, 60).unwrap();
    assert_eq!((host.merges.get(), bench.hold()), (1, Some(Hold::Previous)));

    let off = Settings {
        merge_updates: false,
        ..on()
    };
    bench.store.set_settings("/p", off, START).unwrap();
    assert!(bench.entry().needs_look());
    host.ci(LANDED, CiState::Success);
    bench.look(&host, 70).unwrap();
    assert_eq!(bench.entry().merged[0].outcome, Outcome::Fine);
}

fn locked(list: &[(&str, &str)]) -> LockScan {
    LockScan {
        packages: list
            .iter()
            .map(|(name, version)| LockedPackage {
                ecosystem: "npm".into(),
                name: (*name).into(),
                version: (*version).into(),
                file: "package-lock.json".into(),
            })
            .collect(),
        unchecked: Vec::new(),
    }
}

#[test]
fn hauptversionen_zaehlen_auch_bei_indirekten_paketen() {
    let files = ["package-lock.json".to_string()];
    let size = |a: &[(&str, &str)], b: &[(&str, &str)]| step_size(&locked(a), &locked(b), &files);
    let major = |name: &str| Size::Major {
        packages: vec![name.into()],
    };
    assert_eq!(size(&[("a", "1.2.0")], &[("a", "1.3.0")]), Size::Small);
    assert_eq!(size(&[("a", "1.2.0")], &[("a", "2.0.0")]), major("a"));
    assert_eq!(size(&[("a", "0.2.1")], &[("a", "0.3.0")]), major("a"));
    assert_eq!(size(&[("a", "1.2.0")], &[("a", "1.3.0-rc.1")]), major("a"));
    // Zwei Fassungen nebeneinander, jede geht einen kleinen Schritt.
    assert_eq!(
        size(
            &[("a", "1.0.0"), ("a", "2.0.0")],
            &[("a", "1.0.1"), ("a", "2.1.0")]
        ),
        Size::Small
    );
    // Neu dazu oder weggefallen ist kein Sprung.
    assert_eq!(
        size(
            &[("a", "1.0.0"), ("b", "1.0.0")],
            &[("a", "1.0.1"), ("c", "3.0.0")]
        ),
        Size::Small
    );
    assert_eq!(size(&[("a", "1.0.0")], &[("a", "1.0.0")]), Size::Unclear);
    let mut after = locked(&[("a", "1.0.1")]);
    after.unchecked.push(Unchecked {
        file: files[0].clone(),
        reason: UncheckedReason::Unreadable,
        count: 0,
    });
    let before = locked(&[("a", "1.0.0")]);
    assert_eq!(step_size(&before, &after, &files), Size::Unclear);
}

fn standing(kind: ForgeKind, answers: Vec<(u16, &str)>) -> Standing {
    let http = FakeHttp::with(answers);
    let base = (kind != ForgeKind::GitHub).then(|| "https://git.example.org".to_string());
    let forge = client_for(&Account::new(kind, base, "x"), "t", &http).unwrap();
    forge.standing("a/b", 7).unwrap()
}

#[test]
fn github_fragt_ausdruecklich_nach_freigaben() {
    let pull = |state: &str| {
        format!(
            r#"{{"state":"open","merged":false,"draft":false,"mergeable_state":"{state}","merge_commit_sha":"probe","head":{{"ref":"z","sha":"abc"}},"base":{{"ref":"main"}}}}"#
        )
    };
    let decision = |d: &str| {
        format!(r#"{{"data":{{"repository":{{"pullRequest":{{"reviewDecision":{d}}}}}}}}}"#)
    };
    for (word, gate) in [
        ("blocked", Gate::Blocked),
        ("behind", Gate::Behind),
        ("dirty", Gate::Conflict),
        ("unstable", Gate::Waiting),
        ("unknown", Gate::Waiting),
    ] {
        let at = standing(ForgeKind::GitHub, vec![(200, &pull(word))]);
        assert_eq!((at.gate, at.landed), (gate, None), "{word}");
    }
    for (answer, gate) in [
        ("null", Gate::Free),
        ("\"APPROVED\"", Gate::Free),
        ("\"REVIEW_REQUIRED\"", Gate::Blocked),
        ("\"CHANGES_REQUESTED\"", Gate::Blocked),
    ] {
        let answers = [(200, pull("clean")), (200, decision(answer))];
        let at = standing(
            ForgeKind::GitHub,
            answers.iter().map(|(s, b)| (*s, b.as_str())).collect(),
        );
        assert_eq!(at.gate, gate, "{answer}");
        assert_eq!((at.sha.as_str(), at.base.as_str()), ("abc", "main"));
    }
}

#[test]
fn andere_dienste_nennen_ihre_regeln_anders() {
    let pull =
        r#"{"state":"open","mergeable":true,"head":{"ref":"z","sha":"abc"},"base":{"ref":"main"}}"#;
    for (branch, gate) in [
        (
            r#"{"required_approvals":0,"user_can_merge":true}"#,
            Gate::Free,
        ),
        (
            r#"{"required_approvals":1,"user_can_merge":true}"#,
            Gate::Blocked,
        ),
        (r#"{"user_can_merge":false}"#, Gate::Blocked),
    ] {
        let at = standing(ForgeKind::Gitea, vec![(200, pull), (200, branch)]);
        assert_eq!(at.gate, gate, "{branch}");
    }

    for (word, gate) in [
        ("mergeable", Gate::Free),
        ("not_approved", Gate::Blocked),
        ("checking", Gate::Waiting),
        ("need_rebase", Gate::Behind),
        ("conflict", Gate::Conflict),
        ("was-neues", Gate::Blocked),
    ] {
        let body = format!(
            r#"{{"state":"opened","detailed_merge_status":"{word}","source_branch":"z","target_branch":"main","sha":"abc"}}"#
        );
        assert_eq!(standing(ForgeKind::GitLab, vec![(200, &body)]).gate, gate);
    }

    let pull = r#"{"status":"active","mergeStatus":"succeeded","sourceRefName":"refs/heads/z","targetRefName":"refs/heads/main","lastMergeSourceCommit":{"commitId":"abc"},"repository":{"project":{"id":"p1"}}}"#;
    for (status, blocking, gate) in [
        ("approved", true, Gate::Free),
        ("queued", true, Gate::Blocked),
        ("rejected", false, Gate::Free),
    ] {
        let rules = format!(
            r#"{{"value":[{{"status":"{status}","configuration":{{"isBlocking":{blocking},"isEnabled":true}}}}]}}"#
        );
        let at = standing(ForgeKind::AzureDevOps, vec![(200, pull), (200, &rules)]);
        assert_eq!((at.gate, at.head.as_str()), (gate, "z"), "{status}");
    }
}

#[test]
fn zusammengefuehrt_wird_nur_genau_dieser_stand() {
    let base = |kind| (kind != ForgeKind::GitHub).then(|| "https://git.example.org".to_string());
    let only_merge =
        r#"{"allow_squash_merge":false,"allow_merge_commit":true,"allow_merge_commits":true}"#;
    let cases = [
        (
            ForgeKind::GitHub,
            vec![(200, only_merge), (200, "{}")],
            Method::Put,
            vec![r#""sha":"abcdef1""#, r#""merge_method":"merge""#],
        ),
        (
            ForgeKind::Gitea,
            vec![(200, only_merge), (200, "")],
            Method::Post,
            vec![r#""head_commit_id":"abcdef1""#, r#""Do":"merge""#],
        ),
        (
            ForgeKind::GitLab,
            vec![(200, "{}")],
            Method::Put,
            vec![r#""sha":"abcdef1""#],
        ),
        (
            ForgeKind::AzureDevOps,
            vec![(200, "{}")],
            Method::Patch,
            vec![r#""lastMergeSourceCommit":{"commitId":"abcdef1"}"#],
        ),
    ];
    for (kind, answers, method, parts) in cases {
        let last = answers.len() - 1;
        let http = FakeHttp::with(answers);
        let forge = client_for(&Account::new(kind, base(kind), "x"), "t", &http).unwrap();
        forge.merge_exactly("a/b", 7, "abcdef1").unwrap();
        let sent = http.request(last);
        assert_eq!(sent.method, method);
        let body = sent.body.unwrap();
        for part in parts {
            assert!(body.contains(part), "{body}");
        }
        assert!(!body.contains("force") && !body.contains("bypass"));
    }

    // Bitbucket legt sich nicht auf einen Stand fest.
    let http = FakeHttp::with(vec![]);
    let account = Account::new(ForgeKind::Bitbucket, None, "x").with_username("a@b.de");
    let forge = client_for(&account, "t", &http).unwrap();
    assert!(matches!(
        forge.standing("a/b", 7),
        Err(ForgeError::Unsupported(_))
    ));
    assert!(forge.merge_exactly("a/b", 7, "abcdef1").is_err());
}

#[test]
fn neuester_stand_eines_zweigs_und_der_commit_auf_main() {
    let cases = [
        (ForgeKind::GitHub, r#"{"commit":{"sha":"abc"}}"#),
        (ForgeKind::Gitea, r#"{"commit":{"id":"abc"}}"#),
        (ForgeKind::GitLab, r#"{"commit":{"id":"abc"}}"#),
        (
            ForgeKind::AzureDevOps,
            r#"{"value":[{"name":"refs/heads/main-alt","objectId":"no"},{"name":"refs/heads/main","objectId":"abc"}]}"#,
        ),
    ];
    for (kind, body) in cases {
        let base = (kind != ForgeKind::GitHub).then(|| "https://git.example.org".to_string());
        let http = FakeHttp::with(vec![(200, body)]);
        let forge = client_for(&Account::new(kind, base, "x"), "t", &http).unwrap();
        assert_eq!(forge.branch_head("a/b", "main").unwrap(), "abc");
    }
    let github = r#"{"state":"closed","merged":true,"merge_commit_sha":"m"}"#;
    let gitlab = r#"{"state":"merged","merge_commit_sha":null,"squash_commit_sha":"m"}"#;
    let azure =
        r#"{"status":"completed","mergeStatus":"succeeded","lastMergeCommit":{"commitId":"m"}}"#;
    for (kind, body) in [
        (ForgeKind::GitHub, github),
        (ForgeKind::GitLab, gitlab),
        (ForgeKind::AzureDevOps, azure),
    ] {
        let at = standing(kind, vec![(200, body)]);
        assert_eq!(
            (at.state, at.landed.as_deref()),
            (PullState::Merged, Some("m"))
        );
    }
}
