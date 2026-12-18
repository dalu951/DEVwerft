//! ECC-Manager: erkennt Node.js und ECC und liest den Doctor-Bericht von
//! `ecc-universal`. Devwerft baut ECC nicht nach (ADR-0003), sondern wertet nur
//! die offiziellen Werkzeuge aus.

mod manager;
mod report;
mod runner;

pub use manager::{EccManager, EccState, EccStatus, Health, NodeState, TargetStatus};
pub use report::{DoctorIssue, DoctorReport};
pub use runner::{CommandOutput, CommandRunner, RunError, SystemRunner};
