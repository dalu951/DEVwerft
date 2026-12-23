//! Sitzungsverlauf und Verbrauch (ADR-0018). Beides liegt nur lokal im
//! App-Ordner: der Verlauf als eine JSON-Datei je Sitzung, der Verbrauch als
//! Zeilen in `usage.jsonl`. Nichts davon verlässt den Rechner.

mod budget;
mod flow;
mod meter;
mod queue;
mod record;
mod store;
mod usage;

pub use budget::{BudgetConfig, BudgetLevel, BudgetStatus, BudgetStore, evaluate_budget};
pub use flow::{FlowRecord, FlowResult, FlowStore, FlowSummary};
pub use meter::{Books, BudgetBlock, BudgetRule, BudgetScope, BudgetStop, BudgetUnit, Meter};
pub use queue::{MAX_QUEUED, QueueError, Queued, message_id};
pub use record::{Entry, SessionRecord, SessionStatus, SessionSummary};
pub use store::{HistoryError, HistoryStore, is_valid_id};
pub use usage::{
    DailyUsage, UsageEntry, UsageGroup, UsageLedger, UsageSummary, UsageTotals, export_csv,
};
