//! Jede Fassung liest, was veröffentlichte Fassungen geschrieben haben
//! (ADR-0105). Die Vorlagen unter `e2e/altdaten` stammen von ihnen selbst. Hier
//! prüft es jedes System, die ganze App öffnet `e2e/altdaten.test.mjs`.

use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::backup::BackupStore;
use devwerft_core::care::CooldownStore;
use devwerft_core::care::autopilot::AutopilotStore;
use devwerft_core::care::watch::WatchStore;
use devwerft_core::damaged;
use devwerft_core::evals::EvalStore;
use devwerft_core::flow::CheckLimitStore;
use devwerft_core::forge::{Account, ForgeKind};
use devwerft_core::harness::HarnessKind;
use devwerft_core::history::{Archive, BudgetStore, Kind, UsageLedger};
use devwerft_core::ideas::{self, IdeaSettings, IdeaStatus};
use devwerft_core::journey::{JourneyStore, Stage};
use devwerft_core::learn::Dismissed;
use devwerft_core::models::ModelSettings;
use devwerft_core::project::ProjectRegistry;
use devwerft_core::publish::{PublishStore, Target};
use devwerft_core::sandbox::SandboxStore;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn versions() -> Vec<(String, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../e2e/altdaten");
    fs::read_dir(root)
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| (entry.file_name().into_string().unwrap(), entry.path()))
        .collect()
}

#[test]
fn liest_die_daten_aller_veroeffentlichten_fassungen() {
    assert!(!versions().is_empty());
    for (version, source) in versions() {
        let dir = tempfile::tempdir().unwrap();
        let (config, data) = (dir.path().join("config"), dir.path().join("data"));
        copy(&source.join("config"), &config);
        copy(&source.join("data"), &data);
        let projects = format!("/tmp/devwerft-altdaten-{version}/Projekte");
        let project = |name: &str| PathBuf::from(format!("{projects}/{name}"));
        settings(&config, &project);
        work(&config, &data, &project);
        let kept = damaged::list(&[config, data.clone(), data.join("ideas")]);
        assert_eq!(kept, [], "{version}");
    }
}

fn settings(config: &Path, project: &dyn Fn(&str) -> PathBuf) {
    let (list, notes) = (project("Liste"), project("Notizen"));
    let key = |path: &Path| path.to_string_lossy().into_owned();

    let known = ProjectRegistry::new(&config.join("projects.json"))
        .load()
        .unwrap();
    assert_eq!(known.projects.len(), 5);
    assert_eq!(known.projects[0].name, "Einkaufsliste");
    assert_eq!(known.projects[0].path, list);

    let budget = BudgetStore::new(&config.join("budget.json"))
        .load()
        .unwrap();
    assert_eq!(budget.monthly_usd, Some(25.0));
    assert_eq!(budget.per_project_usd[&key(&list)], 5.0);
    assert_eq!(budget.per_project_tokens[&key(&notes)], 90_000);
    let limit = CheckLimitStore::new(config.join("pruefungen.json")).load();
    assert_eq!(limit.minutes, 45);
    let cooldown = CooldownStore::new(config.join("wartefrist.json")).load();
    assert_eq!(cooldown.days, 7);

    let autopilot = AutopilotStore::new(&config.join("autopilot.json"))
        .load()
        .unwrap();
    assert!(autopilot.paused);
    let own = &autopilot.projects[&key(&list)].settings;
    assert!(own.enabled && !own.triage);
    assert_eq!(own.hour, 7);
    let watch = WatchStore::new(&config.join("security-watch.json"));
    assert_eq!(watch.load().unwrap().settings.interval_hours, 12);
    let search: IdeaSettings = damaged::read(&config.join("ideen.json")).unwrap();
    assert_eq!(search.interval_hours, 48);

    let sandbox = SandboxStore::new(config.join("sandbox.json"), "/home/niemand");
    assert!(!sandbox.get(&notes).enabled);
    assert_eq!(sandbox.get(&list).folders[0].path, notes);
    let backup = BackupStore::new(&config.join("backup.json"))
        .load()
        .unwrap();
    assert!(backup.projects[&key(&notes)].excluded);
    let accounts: Vec<Account> = damaged::read(&config.join("accounts.json")).unwrap();
    assert_eq!(accounts[0].kind, ForgeKind::Gitea);
    let models: ModelSettings = damaged::read(&config.join("models.json")).unwrap();
    assert_eq!(
        models.use_for[&HarnessKind::OpenCode],
        models.profiles[0].id
    );
    let dismissed = Dismissed::new(config.join("learning.json"));
    assert_eq!(dismissed.list(&list).unwrap(), ["altes-muster"]);
}

fn work(config: &Path, data: &Path, project: &dyn Fn(&str) -> PathBuf) {
    let archive = Archive::new(data, &data.join("suche.db"), &config.join("verlauf.json"));
    let entries = |name: &str, kind| {
        let found = archive.list(Some(kind), Some(&project(name)), &[]).unwrap();
        found.len()
    };
    assert_eq!(entries("Liste", Kind::Session), 2);
    assert_eq!(entries("Notizen", Kind::Flow), 1);
    let usage = UsageLedger::new(&data.join("usage.jsonl"));
    assert!(usage.totals(None, None).unwrap().runs >= 13);
    assert_eq!(EvalStore::new(&data.join("evals")).list().unwrap().len(), 1);

    let book = ideas::book_path(&data.join("ideas"), &project("Notizen"));
    let book = ideas::load(&book).unwrap();
    assert_eq!(book.ideas.len(), 3);
    assert_eq!(book.ideas[0].status, IdeaStatus::Dismissed);

    let journeys = JourneyStore::new(&data.join("journeys.json"));
    let stage = |name: &str| journeys.get(&project(name)).unwrap().unwrap().stage;
    assert_eq!(stage("Zähler fertig"), Stage::Live);
    assert_eq!(stage("Zähler halb"), Stage::Build);
    assert_eq!(stage("Frage offen"), Stage::Confirm);
    let published = PublishStore::new(&data.join("publications.json"));
    let target = published.get(&project("Zähler fertig")).unwrap().unwrap();
    assert!(matches!(target.target, Target::Netlify { name, .. } if name == "mein-zaehler"));
}
