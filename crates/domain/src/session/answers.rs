use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::message::StoredMessage;

pub(super) fn key_hash(key: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

#[derive(Debug, Default)]
pub(super) struct AnswerLane {
    messages: Vec<StoredMessage>,
    positions: HashMap<u64, u32>,
}

impl AnswerLane {
    pub(super) fn messages(&self) -> impl Iterator<Item = &StoredMessage> {
        self.messages.iter()
    }

    pub(super) fn put(&mut self, key_hash: u64, message: StoredMessage) {
        match self.positions.get(&key_hash).copied() {
            Some(index) => self.messages[index as usize] = message,
            None => {
                self.positions.insert(key_hash, self.messages.len() as u32);
                self.messages.push(message);
            }
        }
    }

    pub(super) fn get(&self, key_hash: u64) -> Option<&StoredMessage> {
        self.positions
            .get(&key_hash)
            .map(|index| &self.messages[*index as usize])
    }

    pub(super) fn in_order(&self) -> Vec<(u64, StoredMessage)> {
        let mut slots: Vec<(u32, u64)> = self
            .positions
            .iter()
            .map(|(hash, index)| (*index, *hash))
            .collect();
        slots.sort_unstable();
        slots
            .into_iter()
            .map(|(index, hash)| (hash, self.messages[index as usize]))
            .collect()
    }

    pub(super) fn shrink_to_fit(&mut self) {
        self.messages.shrink_to_fit();
        self.positions.shrink_to_fit();
    }

    pub(super) fn spare_slots(&self) -> usize {
        self.messages.capacity() - self.messages.len()
    }

    pub(super) fn forget_before(&mut self, before: i64) {
        let entries = self.in_order();
        self.messages.clear();
        self.positions.clear();
        for (hash, message) in entries {
            if message.at >= before {
                self.put(hash, message);
            }
        }
    }
}
