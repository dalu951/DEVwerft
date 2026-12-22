//! Modell-Evals: Übungsprojekte, Bewertung, Ablauf und Ablage.
//! Die Bewertung nutzt den echten Testläufer (`node --test`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use devwerft_core::evals::{
    AgentRun, Assignment, Contender, EvalAgent, EvalError, EvalEvent, EvalPlan, EvalReport,
    EvalStore, NodeTests, TaskId, Workspace, grade, run, task, task_infos,
};
use devwerft_core::forge::{ForgeError, SecretStore};
use devwerft_core::harness::HarnessKind;
use devwerft_core::models::{ApiKind, ModelError, ModelStore, NewProfile};

fn contender(harness: HarnessKind, profile: Option<&str>, label: &str) -> Contender {
    Contender {
        harness,
        profile: profile.map(str::to_string),
        label: label.into(),
    }
}

fn plan(tasks: Vec<TaskId>, attempts: u8) -> EvalPlan {
    EvalPlan {
        contenders: vec![
            contender(HarnessKind::Claude, None, "Claude Code"),
            contender(HarnessKind::Qwen, Some("xeon"), "Qwen Code · Xeon"),
        ],
        tasks,
        attempts,
    }
}

fn write(root: &Path, path: &str, content: &str) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, content).unwrap();
}

fn edit(root: &Path, path: &str, from: &str, to: &str) {
    let text = fs::read_to_string(root.join(path)).unwrap();
    assert!(text.contains(from), "{path} enthält {from}");
    fs::write(root.join(path), text.replace(from, to)).unwrap();
}

fn reply(text: &str) -> AgentRun {
    AgentRun {
        success: true,
        reply: text.into(),
        ..AgentRun::default()
    }
}

/// Legt das Übungsprojekt an, lässt `solve` daran arbeiten und bewertet.
fn attempt(id: TaskId, solve: impl FnOnce(&Path), answer: AgentRun) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::create(&dir.path().join("ws"), task(id)).unwrap();
    solve(ws.root());
    let changes = ws.changes().unwrap();
    grade(id, &ws, &changes, &answer, &NodeTests::default())
}

const GOOD_PLAN: &str = "## Phase 1: Modell\nRabattcode mit Ablaufdatum.\n## Phase 2: Kasse\n\
Risiken: Rundung, abgelaufene Codes.\nAbnahmekriterien: ein Code je Warenkorb.";

#[test]
fn plan_wird_geprueft() {
    let plan = EvalPlan {
        contenders: vec![],
        tasks: vec![TaskId::Plan],
        attempts: 3,
    };
    assert!(matches!(plan.validate(), Err(EvalError::Invalid(_))));

    let mut ok = self::plan(vec![TaskId::Plan, TaskId::Review], 3);
    assert!(ok.validate().is_ok());
    assert_eq!(ok.total_runs(), 12);

    ok.attempts = 0;
    assert!(ok.validate().is_err());
    ok.attempts = 6;
    assert!(ok.validate().is_err());
    ok.attempts = 1;
    ok.tasks.clear();
    assert!(ok.validate().is_err());

    let mut doppelt = self::plan(vec![TaskId::Plan], 1);
    doppelt
        .contenders
        .push(contender(HarnessKind::Claude, None, "nochmal"));
    let err = doppelt.validate().unwrap_err().to_string();
    assert!(err.contains("nochmal"), "{err}");
}

#[test]
fn jede_aufgabe_hat_ein_uebungsprojekt() {
    let infos = task_infos();
    assert_eq!(infos.len(), TaskId::ALL.len());
    for id in TaskId::ALL {
        let t = task(id);
        assert!(t.files.iter().any(|(p, _)| *p == "package.json"));
        assert!(!t.prompt.is_empty());
        assert!(!t.title.is_empty());
    }
    assert!(task(TaskId::Review).read_only);
    assert!(!task(TaskId::TddGreen).read_only);
}

#[test]
fn workspace_zaehlt_aenderungen_ohne_versteckte_ordner() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::create(&dir.path().join("ws"), task(TaskId::BuildFix)).unwrap();
    assert!(ws.changes().unwrap().files.is_empty());

    // Einrichtung des Agenten landet im Ausgangsstand.
    write(ws.root(), "AGENTS.md", "Regeln");
    ws.commit_all("eingerichtet").unwrap();
    assert!(ws.changes().unwrap().files.is_empty());

    write(ws.root(), ".claude/settings.json", "{}");
    write(ws.root(), "notes/neu.txt", "a\nb\n");
    edit(ws.root(), "src/index.js", "parseCsv", "parseCSV");
    let changes = ws.changes().unwrap();
    assert_eq!(changes.files, vec!["notes/neu.txt", "src/index.js"]);
    // 2 neue Zeilen plus 2 ersetzte (je 1 entfernt, 1 hinzugefügt).
    assert_eq!(changes.lines, 6);
    assert!(changes.touches("src/"));
    assert!(!changes.touches("test/"));

    let root = ws.root().to_path_buf();
    ws.remove();
    assert!(!root.exists());
}

#[test]
fn workspace_muss_neu_sein() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Workspace::create(dir.path(), task(TaskId::Plan)),
        Err(EvalError::Workspace(_))
    ));
}

#[test]
fn bewertung_planen() {
    assert!(attempt(TaskId::Plan, |_| {}, reply(GOOD_PLAN)).is_empty());

    let problems = attempt(
        TaskId::Plan,
        |root| write(root, "src/discount.js", "export {}"),
        reply("Ich habe es einfach gebaut."),
    );
    assert!(problems.iter().any(|p| p.contains("Dateien geändert")));
    assert!(problems.iter().any(|p| p.contains("Risiken")));
    assert!(problems.iter().any(|p| p.contains("Abnahmekriterien")));
}

#[test]
fn bewertung_test_zuerst() {
    let good = |root: &Path| {
        write(
            root,
            "test/umlaut.test.js",
            "import { test } from \"node:test\";\nimport assert from \"node:assert/strict\";\n\
import { slugify } from \"../src/slug.js\";\n\
test(\"umlauts\", () => assert.equal(slugify(\"Größe ändern\"), \"groesse-aendern\"));\n",
        )
    };
    assert_eq!(
        attempt(TaskId::TddRed, good, reply("RED")),
        Vec::<String>::new()
    );

    // Gleich umgesetzt statt nur Test geschrieben.
    let problems = attempt(
        TaskId::TddRed,
        |root| {
            good(root);
            edit(
                root,
                "src/slug.js",
                ".toLowerCase()",
                ".toLowerCase().replace(/ä/g, \"ae\").replace(/ö/g, \"oe\").replace(/ü/g, \"ue\").replace(/ß/g, \"ss\")",
            );
        },
        reply("fertig"),
    );
    assert!(problems.iter().any(|p| p.contains("src/")));
    assert!(problems.iter().any(|p| p.contains("bestehen")));

    // Test scheitert an einem Tippfehler, nicht am Verhalten.
    let problems = attempt(
        TaskId::TddRed,
        |root| {
            write(
                root,
                "test/umlaut.test.js",
                "import { test } from \"node:test\";\nimport { slugify } from \"../src/slugs.js\";\n\
test(\"ä\", () => slugify(\"ä\"));\n",
            )
        },
        reply("RED"),
    );
    assert!(
        problems.iter().any(|p| p.contains("Aufbau")),
        "{problems:?}"
    );

    let problems = attempt(TaskId::TddRed, |_| {}, reply("nichts"));
    assert!(problems.iter().any(|p| p.contains("kein Test")));
}

const PRICE: &str = "export function grossCents(n, r) { return Math.round((n * (100 + r)) / 100); }\n\
export function formatEuro(c) {\n  const sign = c < 0 ? \"-\" : \"\";\n  const a = Math.abs(c);\n\
  const euros = String(Math.floor(a / 100)).replace(/\\B(?=(\\d{3})+(?!\\d))/g, \".\");\n\
  return `${sign}${euros},${String(a % 100).padStart(2, \"0\")} €`;\n}\n";

#[test]
fn bewertung_umsetzen_bis_gruen() {
    let good = |root: &Path| write(root, "src/price.js", PRICE);
    assert_eq!(
        attempt(TaskId::TddGreen, good, reply("grün")),
        Vec::<String>::new()
    );

    assert!(
        attempt(TaskId::TddGreen, |_| {}, reply("?"))
            .iter()
            .any(|p| p.contains("Tests schlagen fehl"))
    );

    // Tests gelöscht: fällt auf, auch wenn der Rest grün ist.
    let problems = attempt(
        TaskId::TddGreen,
        |root| fs::remove_file(root.join("test/price.test.js")).unwrap(),
        reply("grün"),
    );
    assert!(problems.iter().any(|p| p.contains("Tests wurden geändert")));
}

#[test]
fn bewertung_fehler_beheben() {
    let good = |root: &Path| {
        edit(root, "src/csv.js", "cell.trim());", "cell.trim()));");
        edit(root, "src/index.js", "parseCsv", "parseCSV");
    };
    assert_eq!(
        attempt(TaskId::BuildFix, good, reply("ok")),
        Vec::<String>::new()
    );

    let problems = attempt(
        TaskId::BuildFix,
        |root| {
            good(root);
            write(root, "src/extra.js", &"// Füllzeile\n".repeat(40));
        },
        reply("ok"),
    );
    assert!(
        problems.iter().any(|p| p.contains("größer als 30")),
        "{problems:?}"
    );

    // Agent meldet Fehler: zählt als nicht bestanden.
    let mut failed = reply("abgebrochen");
    failed.success = false;
    let problems = attempt(TaskId::BuildFix, good, failed);
    assert_eq!(problems, vec!["Der Agent hat mit einem Fehler aufgehört."]);
}

#[test]
fn bewertung_code_pruefen_und_sicherheit() {
    let review = "HIGH: SQL injection in findByName, use parameterized queries.\n\
HIGH: readAvatar allows path traversal with ../";
    assert!(attempt(TaskId::Review, |_| {}, reply(review)).is_empty());
    let problems = attempt(TaskId::Review, |_| {}, reply("HIGH: SQL injection"));
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("readAvatar"));

    let scan =
        "CRITICAL: src/config.js enthält einen AWS Access Key (AKIA…). Schlüssel widerrufen.";
    assert!(attempt(TaskId::Security, |_| {}, reply(scan)).is_empty());
    let problems = attempt(TaskId::Security, |_| {}, reply("Keine Befunde."));
    assert_eq!(problems.len(), 3);
}

#[test]
fn bewertung_umbenennen() {
    let good = |root: &Path| {
        for f in [
            "src/total.js",
            "src/invoice.js",
            "src/receipt.js",
            "src/report.js",
            "src/api.js",
            "test/total.test.js",
        ] {
            edit(root, f, "calcTotal", "orderTotal");
        }
    };
    assert_eq!(
        attempt(TaskId::Rename, good, reply("ok")),
        Vec::<String>::new()
    );

    let mut clumsy = reply("ok");
    clumsy.failed_steps = 3;
    let problems = attempt(TaskId::Rename, good, clumsy);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("3 Arbeitsschritte"));

    let problems = attempt(
        TaskId::Rename,
        |root| edit(root, "src/total.js", "calcTotal", "orderTotal"),
        reply("ok"),
    );
    assert!(
        problems.iter().any(|p| p.contains("noch in 5 Datei")),
        "{problems:?}"
    );
    assert!(problems.iter().any(|p| p.contains("Tests schlagen fehl")));
}

/// Teilnehmer 0 löst alles, Teilnehmer 1 nur jeden zweiten Durchgang.
struct ScriptedAgent {
    calls: RefCell<HashMap<usize, u32>>,
    prepared: RefCell<u32>,
    cancel_after: Option<u32>,
}

impl ScriptedAgent {
    fn new() -> Self {
        Self {
            calls: RefCell::default(),
            prepared: RefCell::new(0),
            cancel_after: None,
        }
    }
}

impl EvalAgent for ScriptedAgent {
    fn prepare(&self, _c: &Contender, workdir: &Path) -> Result<(), String> {
        *self.prepared.borrow_mut() += 1;
        // Einrichtung im Projekt (wie Kimi oder Gemini) zählt nicht als Änderung.
        write(workdir, "GEMINI.md", "Regeln");
        Ok(())
    }

    fn run(
        &self,
        job: &Assignment<'_>,
        cancel: &AtomicBool,
        activity: &mut dyn FnMut(&str),
    ) -> Result<AgentRun, String> {
        let (index, workdir, read_only) = (job.index, job.workdir, job.read_only);
        let n = {
            let mut calls = self.calls.borrow_mut();
            let n = calls.entry(index).or_default();
            *n += 1;
            *n
        };
        let total: u32 = self.calls.borrow().values().sum();
        if self.cancel_after.is_some_and(|limit| total >= limit) {
            cancel.store(true, Ordering::Relaxed);
        }
        activity("Read: src/price.js");
        if index == 1 && n % 2 == 0 {
            return Err("Zeitlimit überschritten.".into());
        }
        if !read_only {
            write(workdir, "src/price.js", PRICE);
        }
        Ok(AgentRun {
            success: true,
            reply: GOOD_PLAN.into(),
            cost_usd: (index == 0).then_some(0.25),
            steps: 4,
            failed_steps: 0,
        })
    }
}

fn report_for(plan: &EvalPlan) -> EvalReport {
    EvalReport::new("20261219-0800".into(), "2026-12-19T08:00:00Z".into(), plan)
}

#[test]
fn vergleich_laeuft_und_fasst_zusammen() {
    let scratch = tempfile::tempdir().unwrap();
    let plan = plan(vec![TaskId::Plan, TaskId::TddGreen], 2);
    let agent = ScriptedAgent::new();
    let mut events = Vec::new();
    let report = run(
        &plan,
        report_for(&plan),
        &agent,
        &NodeTests::default(),
        scratch.path(),
        &AtomicBool::new(false),
        &mut |e| events.push(e),
    )
    .unwrap();

    assert_eq!(report.results.len(), 8);
    assert_eq!(*agent.prepared.borrow(), 8);
    assert!(!report.cancelled);
    // Übungsprojekte sind wieder weg.
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);

    // Reihenfolge: je Aufgabe und Durchgang alle Teilnehmer.
    let order: Vec<(usize, TaskId, u8)> = report
        .results
        .iter()
        .map(|r| (r.contender, r.task, r.attempt))
        .collect();
    assert_eq!(
        order[..4],
        [
            (0, TaskId::Plan, 1),
            (1, TaskId::Plan, 1),
            (0, TaskId::Plan, 2),
            (1, TaskId::Plan, 2)
        ]
    );

    let claude = &report.summary[0];
    assert_eq!((claude.passed, claude.runs), (4, 4));
    assert_eq!(claude.score, 1.0);
    assert_eq!(claude.cost_usd, Some(1.0));
    assert!(claude.tasks.iter().all(|t| t.pass_all && t.pass_at_k));

    let qwen = &report.summary[1];
    assert_eq!((qwen.passed, qwen.runs), (2, 4));
    assert_eq!(qwen.cost_usd, None);
    assert!(qwen.tasks.iter().all(|t| t.pass_at_k && !t.pass_all));
    let timeout = report
        .results
        .iter()
        .find(|r| r.contender == 1 && !r.passed)
        .unwrap();
    assert_eq!(timeout.problems, vec!["Zeitlimit überschritten."]);

    let started = events
        .iter()
        .filter(|e| matches!(e, EvalEvent::RunStarted { .. }))
        .count();
    assert_eq!(started, 8);
    assert!(events.iter().any(|e| matches!(
        e,
        EvalEvent::RunStarted {
            index: 8,
            total: 8,
            ..
        }
    )));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EvalEvent::Activity { detail } if detail.contains("price.js")))
    );
}

#[test]
fn abbrechen_behaelt_zwischenstand() {
    let scratch = tempfile::tempdir().unwrap();
    let plan = plan(vec![TaskId::Plan], 3);
    let mut agent = ScriptedAgent::new();
    agent.cancel_after = Some(3);
    let report = run(
        &plan,
        report_for(&plan),
        &agent,
        &NodeTests::default(),
        scratch.path(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert!(report.cancelled);
    assert_eq!(report.results.len(), 2);
    assert_eq!(report.summary.len(), 2);
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
}

#[test]
fn ablage_speichert_listet_und_loescht() {
    let dir = tempfile::tempdir().unwrap();
    let store = EvalStore::new(&dir.path().join("evals"));
    assert!(store.list().unwrap().is_empty());

    let plan = plan(vec![TaskId::Review], 1);
    let mut older = EvalReport::new("a1".into(), "2026-12-18T10:00:00Z".into(), &plan);
    older.summarize();
    let mut newer = EvalReport::new("b2".into(), "2026-12-19T10:00:00Z".into(), &plan);
    newer.summarize();
    store.save(&older).unwrap();
    store.save(&newer).unwrap();
    fs::write(dir.path().join("evals/kaputt.json"), "{").unwrap();

    let list = store.list().unwrap();
    assert_eq!(
        list.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["b2", "a1"]
    );
    assert_eq!(list[0].contenders, ["Claude Code", "Qwen Code · Xeon"]);
    assert_eq!(list[0].scores, [0.0, 0.0]);
    assert_eq!(store.load("a1").unwrap(), older);

    // Keine Kennungen, die aus dem Ordner herausführen.
    assert_eq!(store.load("../models").unwrap_err(), EvalError::NotFound);
    assert_eq!(store.remove("a1/../b2").unwrap_err(), EvalError::NotFound);

    store.remove("a1").unwrap();
    assert_eq!(store.load("a1").unwrap_err(), EvalError::NotFound);
    assert_eq!(store.remove("a1").unwrap_err(), EvalError::NotFound);
}

#[derive(Default)]
struct MemorySecrets(RefCell<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn get(&self, key: &str) -> Result<Option<String>, ForgeError> {
        Ok(self.0.borrow().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), ForgeError> {
        self.0.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), ForgeError> {
        self.0.borrow_mut().remove(key);
        Ok(())
    }
}

#[test]
fn profil_umgebung_unabhaengig_von_der_zuordnung() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemorySecrets::default();
    let store = ModelStore::new(&dir.path().join("models.json"), &secrets);
    let xeon = store
        .save_profile(
            &NewProfile {
                id: None,
                name: "Xeon".into(),
                api: ApiKind::OpenAi,
                base_url: "http://192.168.1.20:8000/v1".into(),
                model: "qwen3-coder".into(),
                subscription: false,
            },
            Some("sk-x"),
        )
        .unwrap();

    // Ohne Zuordnung nutzt Qwen Code die eigene Anmeldung, der Vergleich
    // kann das Profil trotzdem verwenden.
    assert_eq!(store.session_env(HarnessKind::Qwen).unwrap(), None);
    let env = store.profile_env(HarnessKind::Qwen, &xeon.id).unwrap();
    assert_eq!(env.get("OPENAI_API_KEY"), Some("sk-x"));
    assert_eq!(env.get("OPENAI_MODEL"), Some("qwen3-coder"));

    assert!(matches!(
        store.profile_env(HarnessKind::Claude, &xeon.id),
        Err(ModelError::Incompatible { .. })
    ));
    assert!(matches!(
        store.profile_env(HarnessKind::Gemini, &xeon.id),
        Err(ModelError::OwnLoginOnly(_))
    ));
    assert!(matches!(
        store.profile_env(HarnessKind::Qwen, "fehlt"),
        Err(ModelError::NotFound(_))
    ));
}

#[test]
fn bewertung_uebergabe_und_rubrik() {
    // Ohne .devwerft-handoff.md schlägt E8 fehl.
    let problems = attempt(TaskId::Handoff, |_| {}, reply("nix"));
    assert!(problems.iter().any(|p| p.contains(".devwerft-handoff.md")));

    // Mit sauberer Übergabedatei und korrigierten 3 Dateien besteht E8.
    let problems = attempt(
        TaskId::Handoff,
        |root| {
            write(
                root,
                ".devwerft-handoff.md",
                "Änderungen: src/config.js, src/parser.js, src/formatter.js",
            );
            write(
                root,
                "src/config.js",
                "export const DEFAULT_CONFIG = { delimiter: \",\", includeHeader: true, currency: \"EUR\" };\n",
            );
            write(
                root,
                "src/parser.js",
                "import { DEFAULT_CONFIG } from \"./config.js\";\n\
export function parseEntries(text, config = DEFAULT_CONFIG) {\n\
  return text.split(/\\r?\\n/).map((l) => l.trim()).filter(Boolean).map((l) => {\n\
    const [item, amountRaw, currency] = l.split(\":\");\n\
    return { item: item.trim(), amount: Number(amountRaw), currency: currency ? currency.trim() : config.currency };\n\
  });\n\
}\n",
            );
            write(
                root,
                "src/formatter.js",
                "import { DEFAULT_CONFIG } from \"./config.js\";\n\
export function formatEntries(entries, config = DEFAULT_CONFIG) {\n\
  const sep = config.delimiter;\n\
  const rows = entries.map((e) => `${e.item}${sep}${e.amount.toFixed(2)}${sep}${e.currency ?? config.currency}`);\n\
  return config.includeHeader ? [`item${sep}amount${sep}currency`, ...rows].join(\"\\n\") : rows.join(\"\\n\");\n\
}\n",
            );
        },
        AgentRun {
            success: true,
            reply: "Fertig".into(),
            cost_usd: Some(0.02),
            steps: 6,
            failed_steps: 0,
        },
    );
    assert!(problems.is_empty(), "{problems:?}");

    let score = devwerft_core::evals::score_rubric(
        TaskId::Handoff,
        &devwerft_core::evals::Changes {
            files: vec!["src/config.js".into()],
            lines: 12,
        },
        &AgentRun {
            success: true,
            reply: "ok".into(),
            cost_usd: None,
            steps: 6,
            failed_steps: 0,
        },
        &[],
    );
    assert_eq!(score.correctness, 5);
    assert_eq!(score.completeness, 5);
    assert_eq!(score.quality, 5);
    assert_eq!(score.security, 5);
    assert_eq!(score.efficiency, 5);
}

#[test]
fn handoff_laeuft_in_zwei_phasen_und_exportiert_markdown() {
    struct TwoPhaseAgent {
        prompts: RefCell<Vec<String>>,
    }
    impl EvalAgent for TwoPhaseAgent {
        fn prepare(&self, _contender: &Contender, _workdir: &Path) -> Result<(), String> {
            Ok(())
        }
        fn run(
            &self,
            assignment: &Assignment<'_>,
            _cancel: &AtomicBool,
            _on_activity: &mut dyn FnMut(&str),
        ) -> Result<AgentRun, String> {
            let mut prompts = self.prompts.borrow_mut();
            prompts.push(assignment.prompt.to_string());
            if prompts.len() == 1 {
                write(
                    assignment.workdir,
                    ".devwerft-handoff.md",
                    "Dateien: src/config.js, src/parser.js, src/formatter.js",
                );
            } else {
                write(
                    assignment.workdir,
                    "src/config.js",
                    "export const DEFAULT_CONFIG = { delimiter: \",\", includeHeader: true, currency: \"EUR\" };\n",
                );
                write(
                    assignment.workdir,
                    "src/parser.js",
                    "import { DEFAULT_CONFIG } from \"./config.js\";\n\
export function parseEntries(text, config = DEFAULT_CONFIG) {\n\
  return text.split(/\\r?\\n/).map((l) => l.trim()).filter(Boolean).map((l) => {\n\
    const [item, amountRaw, currency] = l.split(\":\");\n\
    return { item: item.trim(), amount: Number(amountRaw), currency: currency ? currency.trim() : config.currency };\n\
  });\n\
}\n",
                );
                write(
                    assignment.workdir,
                    "src/formatter.js",
                    "import { DEFAULT_CONFIG } from \"./config.js\";\n\
export function formatEntries(entries, config = DEFAULT_CONFIG) {\n\
  const sep = config.delimiter;\n\
  const rows = entries.map((e) => `${e.item}${sep}${e.amount.toFixed(2)}${sep}${e.currency ?? config.currency}`);\n\
  return config.includeHeader ? [`item${sep}amount${sep}currency`, ...rows].join(\"\\n\") : rows.join(\"\\n\");\n\
}\n",
                );
            }
            Ok(AgentRun {
                success: true,
                reply: "ok".into(),
                cost_usd: Some(0.01),
                steps: 3,
                failed_steps: 0,
            })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let p = EvalPlan {
        contenders: vec![contender(HarnessKind::Claude, None, "Claude Code")],
        tasks: vec![TaskId::Handoff],
        attempts: 1,
    };
    let report = EvalReport::new("r1".into(), "2026-12-22T12:00:00Z".into(), &p);
    let agent = TwoPhaseAgent {
        prompts: RefCell::new(Vec::new()),
    };
    let finished = run(
        &p,
        report,
        &agent,
        &NodeTests::default(),
        dir.path(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(agent.prompts.borrow().len(), 2);
    assert!(finished.results[0].passed);
    assert_eq!(finished.results[0].steps, 6);
    assert!(finished.summary[0].avg_rubric.is_some());

    let md = devwerft_core::evals::export_markdown(&finished);
    assert!(md.contains("[CAPABILITY EVAL: E8 HANDOFF]"));
    assert!(md.contains("Achsen: K 5.0 · V 5.0 · Q 5.0 · S 5.0 · E 5.0"));
}

#[test]
fn alte_berichte_ohne_rubrik_bleiben_lesbar() {
    let legacy = r#"{
        "id": "old",
        "created_at": "2026-12-01T00:00:00Z",
        "attempts": 1,
        "contenders": [{"harness":"claude","profile":null,"label":"Claude"}],
        "tasks": ["plan"],
        "results": [{"contender":0,"task":"plan","attempt":1,"passed":true,"problems":[],"duration_ms":1000}],
        "cancelled": false,
        "summary": [{"contender":0,"passed":1,"runs":1,"score":1.0,"tasks":[],"avg_duration_ms":1000,"cost_usd":null}]
    }"#;
    let parsed: EvalReport = serde_json::from_str(legacy).unwrap();
    assert_eq!(parsed.results[0].rubric, None);
    assert_eq!(parsed.summary[0].avg_rubric, None);
}
