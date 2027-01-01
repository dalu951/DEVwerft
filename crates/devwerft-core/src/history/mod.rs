//! Sitzungsverlauf und Verbrauch (ADR-0018). Beides liegt nur lokal im
//! App-Ordner: der Verlauf als eine JSON-Datei je Sitzung, der Verbrauch als
//! Zeilen in `usage.jsonl`. Nichts davon verlässt den Rechner. [`Archive`]
//! findet, räumt auf und holt zurück (ADR-0066).

pub mod adopt;
mod archive;
mod budget;
mod excerpt;
mod flow;
pub mod handoff;
mod index;
mod meter;
mod paused;
mod planned;
mod queue;
mod record;
mod recover;
mod reset;
mod store;
mod usage;

pub use archive::{Amount, Amounts, Archive, Item, ItemRef, Kind, Summary, TidyRule};
pub use budget::{BudgetConfig, BudgetLevel, BudgetStatus, BudgetStore, evaluate_budget};
pub use excerpt::{Excerpt, Window};
pub use flow::{FlowRecord, FlowResult, FlowStore, FlowSummary, PRODUCT_RUN};
pub use index::SnippetPart;
pub use meter::{Books, BudgetBlock, BudgetRule, BudgetScope, BudgetStop, BudgetUnit, Meter};
pub use paused::{Halted, Paused, paused};
pub(crate) use planned::too_late;
pub use planned::{Due, Planned, PlannedStore, Work, restart_at};
pub use queue::{MAX_QUEUED, QueueError, Queued, message_id};
pub use record::{Entry, SessionRecord, SessionStatus, SessionSummary};
pub use recover::{CutOff, LEFT_OPEN};
pub use store::{HistoryError, HistoryStore, is_valid_id};
pub use usage::{
    DailyUsage, PhaseUse, Share, UsageEntry, UsageGroup, UsageLedger, UsageSummary, UsageTotals,
    export_csv,
};
