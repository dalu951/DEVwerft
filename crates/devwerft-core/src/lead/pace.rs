//! Bremst, was den Rechner braucht: Zehn Threads dürfen denken, aber nur wenige
//! zugleich prüfen.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use crate::copies::Supply;
use crate::flow::{Check, CheckResult, Checker, FlowError};

/// Eine feste Zahl von Plätzen.
pub struct Slots {
    free: Mutex<usize>,
    freed: Condvar,
}

/// Ein belegter Platz, frei mit dem Ende des Werts.
pub struct Slot<'a>(&'a Slots);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.0.freed.notify_one();
    }
}

impl Slots {
    pub fn new(count: usize) -> Self {
        Self {
            free: Mutex::new(count),
            freed: Condvar::new(),
        }
    }

    /// Wartet auf einen Platz. `None`, wenn vorher angehalten wurde.
    pub fn take(&self, cancel: &AtomicBool) -> Option<Slot<'_>> {
        let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            if *free > 0 {
                *free -= 1;
                return Some(Slot(self));
            }
            let wait = Duration::from_millis(200);
            free = match self.freed.wait_timeout(free, wait) {
                Ok((free, _)) => free,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }
}

/// Prüft nur, solange ein Platz frei ist.
pub struct Paced<'a, C: Checker> {
    pub inner: C,
    pub slots: &'a Slots,
    pub cancel: &'a AtomicBool,
}

impl<C: Checker> Checker for Paced<'_, C> {
    fn checks(&self) -> Vec<Check> {
        self.inner.checks()
    }

    fn run(&self, check: &Check) -> CheckResult {
        // Nach dem Anhalten endet die Prüfung ohnehin sofort.
        let _slot = self.slots.take(self.cancel);
        self.inner.run(check)
    }

    fn gate(&self) -> Result<Option<CheckResult>, FlowError> {
        self.inner.gate()
    }

    fn supply(&self) -> Supply {
        let _slot = self.slots.take(self.cancel);
        self.inner.supply()
    }
}
