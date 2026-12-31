//! Autonomer Weg von der Idee zum gepflegten Produkt (ADR-0039).
//!
//! Der Mensch beschreibt in eigenen Worten, was er haben möchte, und bestätigt
//! einmal das Bild, das Devwerft daraus macht. Danach läuft alles von selbst:
//! planen, Aufgabe für Aufgabe bauen, prüfen, zusammenführen, Endkontrolle und
//! später die laufende Pflege. Dieses Modul erfindet dafür nichts neu, es
//! verbindet Forschung (ADR-0030), Roadmap (ADR-0013), geführten Ablauf
//! (ADR-0012), Reparatur (ADR-0025) und Repo-Pflege (ADR-0009) zu einem Weg.
//!
//! - [`Journey`] ist der gespeicherte Stand und übersteht jeden Neustart.
//! - [`drive`] entscheidet, was als Nächstes passiert, und kennt die Arbeit nur
//!   über [`Crew`].
//! - [`Struggle`] bestimmt, wie ein Schritt weitergeht, der hakt (ADR-0112).
//! - [`Away`] sagt, wer gerade nicht arbeiten kann und wann eine Vertretung
//!   einspringt (ADR-0120).
//! - [`Hours`] sagt, wann von selbst gebaut wird (ADR-0149).
//! - [`Tally`] hält Schätzung, Verbrauch und Grenze der ersten Fassung (ADR-0111).
//! - [`CareReport`] sagt nach jeder Prüfung, was getan und was offen ist (ADR-0128).
//! - [`remember`] benennt Stände und hält sie samt Daten fest (ADR-0130).
//! - [`Copying`] macht aus einem fertigen Produkt ein zweites (ADR-0145).
//! - [`Mending`] behebt Fehler, die im Betrieb auftraten (ADR-0150).
//! - [`KeyStore`] verwahrt Zugangsschlüssel für das laufende Produkt (ADR-0129).
//! - [`Thrift`] teilt Schritte zwischen starkem und kleinerem Modell (ADR-0137).
//! - [`Overhaul`] schlägt große Umstellungen vor, [`Annex`] ist der Platz neben dem
//!   Produkt, an dem sie laufen (ADR-0141).
//! - [`TasteStore`] merkt sich Vorlieben für neue Produkte (ADR-0146).
//! - [`Workshop`] ist die echte Mannschaft: Agent, Git, Prüfungen.

mod afar;
mod annex;
mod copy;
mod cover;
mod demonstrate;
mod draft;
mod drive;
mod effort;
mod hours;
mod keys;
mod marks;
mod mending;
mod model;
mod naming;
mod outset;
mod overhaul;
mod picture;
mod rehearse;
mod report;
mod rescue;
mod retouch;
mod runner;
mod store;
mod struggle;
mod taste;
mod thrift;
mod travel;
mod trouble;
mod workshop;

pub(crate) use afar::tidy;
pub use afar::{Piece, picture_piece};
pub use annex::Annex;
pub use copy::{CopyError, Copying};
pub use cover::Away;
pub use draft::draft_file;
pub use drive::{
    CARE_EVERY, Crew, Inspection, MAX_ATTEMPTS, Problem, care_due, drive, open_for_ideas,
    should_run,
};
pub use effort::{
    Billing, Builder, Effort, Estimate, Forecast, Job, Limit, Outcome, Span, Tally, forecast,
    forecasts,
};
pub use hours::{Hours, LATE, TimeOfDay};
pub use keys::{Cost, KEYS_FILE, KeyError, KeyStore, Keys, ProductEnv, ProductKey};
pub(crate) use keys::{pack, telling};
pub use marks::{Mark, published, remember};
pub use mending::{Alarm, MAX_TRIES, MendReport, MendState, Mending};
pub(crate) use model::MAX_LOG;
pub use model::{
    Journey, LogEntry, LogKind, Need, NewJourney, Savepoint, Stage, Status, StuckTask, TaskRef,
    WaitReason,
};
pub use outset::{Begun, Idea, IncomingPhotos, MAX_PHOTOS, Outset, PhotoPiece};
pub use overhaul::{Failure, Guess, LATER, OFFER_EVERY, Overhaul, Suggestion, Wanted};
pub use picture::{Feature, ProductPicture, Question, Storage, parse_picture};
pub(crate) use report::gaps;
pub use report::{CareReport, Facts, Gap, Renewal, Renewed, Round};
pub use retouch::{Retouch, retouch};
pub(crate) use runner::has_dependencies;
pub use runner::{PatientRunner, ReadyChecker};
pub use store::{JourneyStore, StoreError};
pub use struggle::{Move, Struggle, Way};
pub use taste::{Habit, Liking, TasteError, TasteStore, Topic, dress, wished};
pub use thrift::{FindLight, LightWork, Tandem, Thrift};
pub use travel::{DataChoice, Offer, Outlook, Trip, outlook, travel};
pub use trouble::{Trouble, classify};
pub use workshop::{
    Built, CrewEvent, PackageRules, Supplies, Workshop, available_tools, drop_task, is_work_branch,
    keep_local, prepare, steady_branch, unpark,
};
pub(crate) use workshop::{commit_all, exclude};

/// Hängt an eine Idee oder einen Wunsch, welche Dateien dazugehören. So weiß der
/// Agent auch später, was wozu kam.
pub fn mention(text: &str, files: &[String], english: bool) -> String {
    let label = if english { "Attached" } else { "Anhang" };
    format!("{text}\n\n{label}: {}", files.join(", "))
}
