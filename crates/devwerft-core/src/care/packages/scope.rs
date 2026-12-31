//! Welche Pakete ein Sammel-Update bewegen darf (ADR-0156). So lässt sich ein
//! störrisches weglassen, ohne auf die anderen zu verzichten.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::LockedPackage;

/// Ein Paket, das durch das Update andere Versionen bekam.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Step {
    pub ecosystem: String,
    pub name: String,
    /// Versionen, die es davor gab. Meist ist es eine.
    pub from: Vec<String>,
    /// Versionen, die neu dazukamen.
    pub to: Vec<String>,
}

impl Step {
    pub fn key(&self) -> (&str, &str) {
        (&self.ecosystem, &self.name)
    }
}

/// Was sich bewegen darf. Ohne Angaben alles.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// Nur diese, als Ökosystem und Name.
    pub only: Option<BTreeSet<(String, String)>>,
    /// Diese nicht, solange dabei eine der Versionen aus `to` herauskäme.
    pub without: Vec<Step>,
}

impl Scope {
    pub fn only(steps: &[Step]) -> Self {
        let names = steps
            .iter()
            .map(|s| (s.ecosystem.clone(), s.name.clone()))
            .collect();
        Self {
            only: Some(names),
            without: Vec::new(),
        }
    }

    pub(super) fn allows(&self, step: &Step) -> bool {
        self.only
            .as_ref()
            .is_none_or(|only| only.contains(&(step.ecosystem.clone(), step.name.clone())))
            && !self
                .without
                .iter()
                .any(|w| w.key() == step.key() && w.to.iter().any(|v| step.to.contains(v)))
    }
}

/// Schon vorhandene Pakete, die neue Versionen bekamen. Was erst durch ein
/// anderes Paket dazukam, zählt nicht: Es hängt an dem.
pub fn steps(before: &[LockedPackage], after: &[LockedPackage]) -> Vec<Step> {
    type Versions<'a> = BTreeMap<(&'a str, &'a str), BTreeSet<&'a str>>;
    fn versions(list: &[LockedPackage]) -> Versions<'_> {
        let mut all = Versions::new();
        for p in list {
            all.entry((&p.ecosystem, &p.name))
                .or_default()
                .insert(&p.version);
        }
        all
    }
    let owned = |v: Vec<&&str>| v.into_iter().map(|v| (*v).to_string()).collect();
    let (old, new) = (versions(before), versions(after));
    new.iter()
        .filter_map(|(key, now)| {
            let known = old.get(key)?;
            let to: Vec<&&str> = now.difference(known).collect();
            (!to.is_empty()).then(|| Step {
                ecosystem: key.0.to_string(),
                name: key.1.to_string(),
                from: owned(known.iter().collect()),
                to: owned(to),
            })
        })
        .collect()
}

/// Hält einen zweiten Durchgang im erlaubten Rahmen.
pub(super) struct Guard<'a> {
    pub scope: &'a Scope,
    /// Festgeschrieben vor dem Update.
    pub start: Vec<LockedPackage>,
    /// Was sich bewegen darf und beim ersten Durchgang bewegt hat.
    pub names: Vec<String>,
}

impl Guard<'_> {
    pub(super) fn holds(&self, now: &[LockedPackage]) -> bool {
        steps(&self.start, now).iter().all(|s| self.scope.allows(s))
    }
}
