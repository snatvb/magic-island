use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Default)]
pub struct BackfillUrgency {
    urgent: Arc<AtomicBool>,
}

impl BackfillUrgency {
    pub fn set(&self, urgent: bool) {
        self.urgent.store(urgent, Ordering::Relaxed);
    }

    pub fn urgent(&self) -> bool {
        self.urgent.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests;
