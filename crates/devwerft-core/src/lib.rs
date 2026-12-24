//! Rust-Kern von Devwerft.
// Fehler gehören ins Protokoll, sonst sieht sie niemand (ADR-0055).
#![cfg_attr(not(test), warn(clippy::print_stderr))]

pub mod attachments;
pub mod automation;
pub mod backup;
pub mod care;
pub mod checkpoint;
pub mod ciwatch;
pub mod copies;
pub mod design;
pub mod diagnostics;
pub mod ecc;
pub mod evals;
pub mod files;
pub mod flow;
pub mod foreign;
pub mod forge;
pub mod git;
pub mod harness;
pub mod history;
pub mod hunt;
pub mod ideas;
pub mod inbox;
pub mod journey;
pub mod learn;
pub mod logins;
pub mod mcp;
pub mod models;
pub mod preview;
pub mod process;
pub mod project;
pub mod proof;
pub mod publish;
pub mod research;
pub mod review;
pub mod roadmap;
pub mod sandbox;
pub mod storage;
pub mod stranger;
pub mod terminal;
pub mod trial;
pub mod trust;
pub mod upgrade;
pub mod uptime;
pub mod url;
pub mod vault;
