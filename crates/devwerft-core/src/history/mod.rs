//! Sitzungsverlauf und Verbrauch (ADR-0018). Beides liegt nur lokal im
//! App-Ordner: der Verlauf als eine JSON-Datei je Sitzung, der Verbrauch als
//! Zeilen in `usage.jsonl`. Nichts davon verlässt den Rechner.

mod flow;
mod record;
mod store;
mod usage;

pub use flow::{FlowRecord, FlowResult, FlowStore, FlowSummary};
pub use record::{Entry, SessionRecord, SessionStatus, SessionSummary};
pub use store::{HistoryError, HistoryStore, is_valid_id};
pub use usage::{UsageEntry, UsageGroup, UsageLedger, UsageSummary, UsageTotals};
