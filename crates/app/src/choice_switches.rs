use std::sync::atomic::{AtomicU8, Ordering};

use magic_island_core::settings::{CHOICES, Choice, Settings, Stored, choice_slot};

#[derive(Debug)]
pub struct ChoiceSwitches {
    indices: Vec<AtomicU8>,
}

impl ChoiceSwitches {
    pub fn from_settings(settings: &Settings) -> ChoiceSwitches {
        let mut read = settings.clone();
        ChoiceSwitches {
            indices: CHOICES
                .iter()
                .map(|choice| AtomicU8::new(choice.index_in(&mut read)))
                .collect(),
        }
    }

    pub fn get<C: Choice>(&self, stored: &Stored<C>) -> C {
        C::ALL[usize::from(self.slot(stored.key).load(Ordering::Relaxed))]
    }

    pub fn set<C: Choice>(&self, stored: &Stored<C>, value: C) {
        self.slot(stored.key)
            .store(value.index(), Ordering::Relaxed);
    }

    fn slot(&self, key: &str) -> &AtomicU8 {
        let slot = choice_slot(key).expect("every stored choice is registered in CHOICES");
        &self.indices[slot]
    }
}

impl Default for ChoiceSwitches {
    fn default() -> Self {
        ChoiceSwitches::from_settings(&Settings::default())
    }
}

#[cfg(test)]
mod tests;
