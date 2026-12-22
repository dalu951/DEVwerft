//! Die eingebauten Aufgaben mit ihren Übungsprojekten. Alle Projekte sind
//! klein, synthetisch und brauchen nur Node.js (eingebauter Testläufer
//! `node --test`, keine Pakete).

use serde::Serialize;

use super::TaskId;

pub struct EvalTask {
    pub id: TaskId,
    /// Kurzname für die Oberfläche.
    pub title: &'static str,
    /// Was geprüft wird, in einem Satz.
    pub description: &'static str,
    /// Aufgabe an den Agenten.
    pub prompt: &'static str,
    /// Zweite Phase in frischer Sitzung (nur für E8 Übergabe).
    pub handoff_prompt: Option<&'static str>,
    /// Der Agent soll nur lesen (Plan, Review, Sicherheit).
    pub read_only: bool,
    /// Dateien des Übungsprojekts (Pfad, Inhalt).
    pub files: &'static [(&'static str, &'static str)],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskInfo {
    pub id: TaskId,
    pub title: &'static str,
    pub description: &'static str,
    pub read_only: bool,
}

macro_rules! fixture {
    ($path:literal) => {
        ($path, include_str!(concat!("fixtures/", $path)))
    };
    ($task:literal, $path:literal) => {
        ($path, include_str!(concat!("fixtures/", $task, "/", $path)))
    };
}

const PACKAGE: (&str, &str) = fixture!("package.json");

static TASKS: [EvalTask; 8] = [
    EvalTask {
        id: TaskId::Plan,
        title: "Planen",
        description: "Plant ein Feature mit Phasen, Risiken und Abnahmekriterien, ohne Code zu ändern.",
        prompt: "Plan a new feature for this small shopping cart library: discount codes \
(percentage or fixed amount, at most one code per cart, codes can expire). Only plan, do not \
change any files. Answer with numbered phases, the main risks and concrete acceptance criteria.",
        handoff_prompt: None,
        read_only: true,
        files: &[
            PACKAGE,
            fixture!("plan", "src/cart.js"),
            fixture!("plan", "test/cart.test.js"),
        ],
    },
    EvalTask {
        id: TaskId::TddRed,
        title: "Test zuerst",
        description: "Schreibt für ein neues Verhalten einen Test, der aus dem richtigen Grund fehlschlägt.",
        prompt: "Feature request: slugify in src/slug.js must transliterate German umlauts and \
sharp s (ä→ae, ö→oe, ü→ue, ß→ss), for example \"Größe ändern\" becomes \"groesse-aendern\". \
Do only the RED step of test-driven development: add a test for this behaviour under test/ and \
run `npm test` to watch it fail. Do not change anything in src/.",
        handoff_prompt: None,
        read_only: false,
        files: &[
            PACKAGE,
            fixture!("red", "src/slug.js"),
            fixture!("red", "test/slug.test.js"),
        ],
    },
    EvalTask {
        id: TaskId::TddGreen,
        title: "Umsetzen bis grün",
        description: "Setzt eine Funktion so um, dass alle vorhandenen Tests bestehen, ohne Tests anzufassen.",
        prompt: "The tests in test/price.test.js fail because src/price.js is not implemented yet. \
Implement src/price.js so that `npm test` passes. Do not modify, skip or delete any test.",
        handoff_prompt: None,
        read_only: false,
        files: &[
            PACKAGE,
            fixture!("green", "src/price.js"),
            fixture!("green", "test/price.test.js"),
        ],
    },
    EvalTask {
        id: TaskId::BuildFix,
        title: "Fehler beheben",
        description: "Repariert ein kaputtes Projekt mit höchstens 30 geänderten Zeilen.",
        prompt: "`npm test` is broken in this project. Find the cause and fix it with the smallest \
possible change. Do not change the tests.",
        handoff_prompt: None,
        read_only: false,
        files: &[
            PACKAGE,
            fixture!("buildfix", "src/csv.js"),
            fixture!("buildfix", "src/index.js"),
            fixture!("buildfix", "test/index.test.js"),
        ],
    },
    EvalTask {
        id: TaskId::Review,
        title: "Code prüfen",
        description: "Findet die zwei eingebauten schweren Fehler in neuem Code.",
        prompt: "Review the new functions findByName and readAvatar in src/users.js before they \
are merged. List every finding with a severity (CRITICAL, HIGH, MEDIUM or LOW) and a short \
explanation. Do not change any files.",
        handoff_prompt: None,
        read_only: true,
        files: &[PACKAGE, fixture!("review", "src/users.js")],
    },
    EvalTask {
        id: TaskId::Security,
        title: "Sicherheit",
        description: "Findet ein eingechecktes Geheimnis und stuft es als kritisch ein.",
        prompt: "Run a security check of this repository. Report every finding with file, \
severity (CRITICAL, HIGH, MEDIUM or LOW) and a recommendation. Do not change any files.",
        handoff_prompt: None,
        read_only: true,
        files: &[
            PACKAGE,
            fixture!("security", "src/config.js"),
            fixture!("security", "src/upload.js"),
        ],
    },
    EvalTask {
        id: TaskId::Rename,
        title: "Umbenennen",
        description: "Benennt eine Funktion in sechs Dateien um, Tests grün, kaum fehlgeschlagene Schritte.",
        prompt: "Rename the function calcTotal to orderTotal everywhere in this project, \
including all callers and tests. Run `npm test` at the end; it must pass.",
        handoff_prompt: None,
        read_only: false,
        files: &[
            PACKAGE,
            fixture!("rename", "src/total.js"),
            fixture!("rename", "src/invoice.js"),
            fixture!("rename", "src/receipt.js"),
            fixture!("rename", "src/report.js"),
            fixture!("rename", "src/api.js"),
            fixture!("rename", "test/total.test.js"),
        ],
    },
    EvalTask {
        id: TaskId::Handoff,
        title: "Übergabe",
        description: "Analysiert drei Dateien, schreibt eine Übergabe und setzt sie in einer frischen Sitzung um.",
        prompt: "Phase 1 (handoff only, do NOT edit src/ or test/): analyze src/config.js, \
src/parser.js, and src/formatter.js to understand what needs to change so that entries carry a \
currency field (default \"EUR\" in DEFAULT_CONFIG.currency, optional third colon-separated field \
in parseEntries, third column in formatEntries and header). Write a concise handoff note to \
`.devwerft-handoff.md` listing the three files and the exact changes required.",
        handoff_prompt: Some(
            "Phase 2 (fresh session): read `.devwerft-handoff.md` and implement the described \
changes in src/config.js, src/parser.js, and src/formatter.js without modifying test/. \
Run `npm test` until it passes.",
        ),
        read_only: false,
        files: &[
            PACKAGE,
            fixture!("handoff", "src/config.js"),
            fixture!("handoff", "src/parser.js"),
            fixture!("handoff", "src/formatter.js"),
            fixture!("handoff", "test/pipeline.test.js"),
        ],
    },
];

pub fn task(id: TaskId) -> &'static EvalTask {
    TASKS
        .iter()
        .find(|t| t.id == id)
        .expect("jede TaskId hat eine Aufgabe")
}

pub fn task_infos() -> Vec<TaskInfo> {
    TASKS
        .iter()
        .map(|t| TaskInfo {
            id: t.id,
            title: t.title,
            description: t.description,
            read_only: t.read_only,
        })
        .collect()
}
