use std::collections::BTreeMap;

use magic_island_protocol::{MachineCopy, ViewSettings};
use magic_island_settings::SharedNews;

#[derive(Default)]
pub(super) struct Copies {
    own: MachineCopy,
    machines: BTreeMap<String, MachineCopy>,
    has_news: bool,
}

impl Copies {
    pub(super) fn own_viewed(&mut self, view: &ViewSettings) {
        self.own.prices = Some(view.prices.clone());
    }

    pub(super) fn share(&mut self, news: SharedNews) {
        self.own.shared = news;
    }

    pub(super) fn own_shared(&self) -> Option<SharedNews> {
        let shared = &self.own.shared;
        (!shared.parts.is_empty()).then(|| shared.clone())
    }

    pub(super) fn viewed(&mut self, name: &str, view: &ViewSettings) {
        self.machine(name).prices = Some(view.prices.clone());
    }

    pub(super) fn shared(&mut self, name: &str, news: SharedNews) {
        self.machine(name).shared = news;
        self.has_news = true;
    }

    pub(super) fn forget(&mut self, name: &str) {
        self.machines.remove(name);
    }

    pub(super) fn forget_machines(&mut self) {
        self.machines.clear();
    }

    pub(super) fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.has_news)
    }

    pub(super) fn all(&self) -> Vec<MachineCopy> {
        let machines = self.machines.values().map(|machine| MachineCopy {
            differing_prices: self.differing_prices(machine),
            ..machine.clone()
        });
        machines.collect()
    }

    fn differing_prices(&self, machine: &MachineCopy) -> usize {
        match (&self.own.prices, &machine.prices) {
            (Some(own), Some(theirs)) => own.count_differences(theirs),
            _ => 0,
        }
    }

    fn machine(&mut self, name: &str) -> &mut MachineCopy {
        self.machines
            .entry(name.to_string())
            .or_insert_with(|| MachineCopy {
                name: name.to_string(),
                ..MachineCopy::default()
            })
    }
}
