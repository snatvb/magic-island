use super::*;

impl SettingsPanel {
    pub(super) fn based_chosen(&self, row: i32, index: i32) {
        let (Ok(row), Ok(index)) = (usize::try_from(row), usize::try_from(index)) else {
            return;
        };
        let picked = {
            let rows = self.rows.borrow();
            let Some(row) = rows.get(row) else {
                return;
            };
            if index == 0 {
                None
            } else {
                row.based_options.get(index).cloned()
            }
        };
        if let Some(row) = self.rows.borrow_mut().get_mut(row) {
            row.added = false;
            match picked {
                None => {
                    row.based_on = None;
                    row.linked = false;
                }
                Some(x) => {
                    let built_from = self.built_from.borrow().clone();
                    let mut resolving = PriceTable::embedded();
                    resolving.set_overrides(built_from);
                    apply_link(row, &x, &resolving);
                }
            }
        }
        self.refresh_row(row);
        self.pending.stop();
        self.autosave();
    }

    pub(super) fn relink(&self, row: i32) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        let target = self
            .rows
            .borrow()
            .get(index)
            .and_then(|row| row.based_on.clone());
        let Some(target) = target else {
            return;
        };
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            let built_from = self.built_from.borrow().clone();
            let mut resolving = PriceTable::embedded();
            resolving.set_overrides(built_from);
            apply_link(row, &target, &resolving);
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    pub(super) fn refresh_options(&self) {
        let table = PriceTable::embedded();
        let built_from = self.built_from.borrow().clone();
        let mut resolving = table.clone();
        resolving.set_overrides(built_from);
        let mut rows = self.rows.borrow_mut();
        refresh_based_options(&mut rows, &table, &resolving);
    }

    pub(super) fn relabel(&self) {
        let table = PriceTable::embedded();
        let built_from = self.built_from.borrow().clone();
        let mut resolving = table.clone();
        resolving.set_overrides(built_from.clone());
        let seen = self.latest_models(|snapshot| &snapshot.models_seen);
        let unpriced = self.latest_models(|snapshot| &snapshot.unpriced_models);
        let reported = self.latest_models(|snapshot| &snapshot.reported_models);
        let mut refreshed = Vec::new();
        {
            let mut rows = self.rows.borrow_mut();
            for (index, row) in rows.iter_mut().enumerate() {
                match built_from.get(&row.model) {
                    Some(PriceOverride::Linked { model: target }) => {
                        apply_link(row, target, &resolving);
                    }
                    Some(PriceOverride::Custom { price, based_on }) => {
                        row.builtin = own_price_text(price);
                        row.based_on = based_on.clone();
                        row.linked = false;
                        row.unpriced = false;
                    }
                    None => {
                        let lookup = table.builtin_lookup(&row.model);
                        let priced_by_agent =
                            matches!(lookup, PriceLookup::Unknown) && reported.contains(&row.model);
                        row.builtin = if priced_by_agent {
                            PRICED_BY_AGENT.to_string()
                        } else {
                            builtin_text(&table, &row.model, &lookup)
                        };
                        let unknown = matches!(lookup, PriceLookup::Unknown)
                            && !reported.contains(&row.model);
                        row.unpriced =
                            unknown && (unpriced.contains(&row.model) || seen.contains(&row.model));
                    }
                }
                refreshed.push(index);
            }
            refresh_based_options(&mut rows, &table, &resolving);
        }
        for index in refreshed {
            self.refresh_row(index);
        }
    }
}
