use super::*;

impl SettingsPanel {
    pub(super) fn row_clicked(&self, row: i32) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        let Some(model) = self.rows.borrow().get(index).map(|row| row.model.clone()) else {
            return;
        };
        {
            let mut open = self.open.borrow_mut();
            *open = if open.as_deref() == Some(model.as_str()) {
                None
            } else {
                Some(model)
            };
        }
        self.refresh_open();
    }

    pub(super) fn choose_source(&self, row: i32, segment: i32) {
        let (Ok(index), Ok(segment)) = (usize::try_from(row), u8::try_from(segment)) else {
            return;
        };
        let (linked, origin) = {
            let rows = self.rows.borrow();
            match rows.get(index) {
                Some(row) => (row.linked, row.based_on.clone()),
                None => return,
            }
        };
        match segment {
            0 => self.set_builtin(index),
            1 => self.set_custom(index, linked, origin),
            2 => self.set_same_as(index, origin),
            _ => {}
        }
    }

    fn set_builtin(&self, index: usize) {
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            if row.linked || row.based_on.is_some() {
                apply_builtin(row, &PriceTable::embedded());
            }
            row.custom = false;
            row.added = false;
            row.linked = false;
            row.based_on = None;
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    fn set_custom(&self, index: usize, linked: bool, origin: Option<String>) {
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            row.custom = true;
            row.added = false;
            row.linked = false;
            if linked || origin.is_some() {
                row.based_on = origin;
            }
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    fn set_same_as(&self, index: usize, origin: Option<String>) {
        let target = {
            let rows = self.rows.borrow();
            match rows.get(index) {
                Some(row) => origin.or_else(|| row.based_options.get(1).cloned()),
                None => return,
            }
        };
        let Some(target) = target else {
            return;
        };
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            row.added = false;
            let built_from = self.built_from.borrow().clone();
            let mut resolving = PriceTable::embedded();
            resolving.set_overrides(built_from);
            apply_link(row, &target, &resolving);
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    pub(super) fn target_chosen(&self, row: i32, index: i32) {
        let (Ok(row), Ok(index)) = (usize::try_from(row), usize::try_from(index)) else {
            return;
        };
        let Some(target) = self
            .rows
            .borrow()
            .get(row)
            .and_then(|row| row.based_options.get(index + 1).cloned())
        else {
            return;
        };
        if let Some(row) = self.rows.borrow_mut().get_mut(row) {
            row.added = false;
            let built_from = self.built_from.borrow().clone();
            let mut resolving = PriceTable::embedded();
            resolving.set_overrides(built_from);
            apply_link(row, &target, &resolving);
        }
        self.refresh_row(row);
        self.pending.stop();
        self.autosave();
    }

    pub(super) fn customize(&self, row: i32) {
        self.choose_source(row, 1);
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
                        row.priced_by_agent = false;
                        match based_on.as_deref() {
                            Some(target) => {
                                let lookup = resolving.lookup(target, &TokenUsage::default());
                                let base = resolving.base_price(target);
                                row.link_broken = matches!(lookup, PriceLookup::Unknown);
                                row.target_line = target_line(&lookup, base.as_ref());
                            }
                            None => {
                                row.link_broken = false;
                                row.target_line = String::new();
                            }
                        }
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
                        row.priced_by_agent = priced_by_agent;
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
