use super::price_groups::build_group_row;
use super::*;

pub(super) fn break_link_into_copy(row: &mut PriceRow) {
    if matches!(row.source, Source::Linked { .. }) {
        let origin = row.source.origin().map(str::to_string);
        row.source = Source::Custom { origin };
    }
}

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

    pub(super) fn choose_source(&self, row: i32, source: PriceSource) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        match source {
            PriceSource::BuiltIn => self.set_builtin(index),
            PriceSource::Custom => self.set_custom(index),
            PriceSource::SameAs => self.set_same_as(index),
            PriceSource::SameGroup => self.start_join(index),
        }
    }

    fn start_join(&self, index: usize) {
        let grouped = self
            .rows
            .borrow()
            .get(index)
            .is_some_and(|row| matches!(row.source, Source::Grouped));
        if grouped {
            return;
        }
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            row.joining = true;
        }
        self.refresh_row(index);
    }

    fn join_group(&self, index: usize, name: String) {
        let Some(model) = self.rows.borrow().get(index).map(|row| row.model.clone()) else {
            return;
        };
        self.move_into_group(&model, &name);
    }

    pub(super) fn move_into_group(&self, model: &str, name: &str) {
        let mut groups = self.settings.borrow().model_groups.clone();
        for members in groups.values_mut() {
            members.retain(|member| *member != model);
        }
        let emptied: Vec<String> = groups
            .iter()
            .filter(|(group, members)| *group != name && members.is_empty())
            .map(|(group, _)| group.clone())
            .collect();
        for group in &emptied {
            self.forget_group(group, &mut groups);
        }
        let members = groups.entry(name.to_string()).or_default();
        if !members.contains(&model.to_string()) {
            members.push(model.to_string());
        }
        self.hand_price_to_group(model, name);
        self.follow_open(model, name);
        self.save_groups(groups);
    }

    pub(super) fn group_joined(&self, row: i32, option: i32) {
        let (Ok(row), Ok(option)) = (usize::try_from(row), usize::try_from(option)) else {
            return;
        };
        let names = join_option_names(&self.row_sources().resolving);
        let Some(name) = names.get(option).cloned() else {
            return;
        };
        self.join_group(row, name);
    }

    pub(super) fn group_created(&self, row: i32, text: String) {
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let name = text.trim();
        if name.is_empty() || name.contains('/') {
            return;
        }
        self.join_group(row, name.to_string());
    }

    fn hand_price_to_group(&self, member: &str, group: &str) {
        let group_priced = self.built_from.borrow().contains_key(group);
        let linked_to_member = self.linked_target(group).as_deref() == Some(member);
        if group_priced && !linked_to_member {
            self.drop_price_key(member);
        } else {
            self.move_price_key(member, group);
        }
    }

    pub(super) fn follow_open(&self, from: &str, to: &str) {
        let mut open = self.open.borrow_mut();
        if open.as_deref() == Some(from) {
            *open = Some(to.to_string());
        }
    }

    fn set_builtin(&self, index: usize) {
        let sources = self.row_sources();
        let context = self.row_context(&sources);
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            apply_builtin(row, &context);
            row.added = false;
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    fn set_custom(&self, index: usize) {
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            let origin = match &row.source {
                Source::Linked { target } => Some(target.clone()),
                Source::Custom { origin } => origin.clone(),
                Source::BuiltIn | Source::Grouped => None,
            };
            row.source = Source::Custom { origin };
            row.added = false;
            row.joining = false;
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    fn set_same_as(&self, index: usize) {
        let target = {
            let rows = self.rows.borrow();
            match rows.get(index) {
                Some(row) => row
                    .source
                    .origin()
                    .map(str::to_string)
                    .or_else(|| row.based_options.first().cloned()),
                None => return,
            }
        };
        let Some(target) = target else {
            return;
        };
        let sources = self.row_sources();
        let context = self.row_context(&sources);
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            row.added = false;
            apply_link(row, &target, &context);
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
            .and_then(|row| row.based_options.get(index).cloned())
        else {
            return;
        };
        let sources = self.row_sources();
        let context = self.row_context(&sources);
        if let Some(row) = self.rows.borrow_mut().get_mut(row) {
            row.added = false;
            apply_link(row, &target, &context);
        }
        self.refresh_row(row);
        self.pending.stop();
        self.autosave();
    }

    pub(super) fn customize(&self, row: i32) {
        self.choose_source(row, PriceSource::Custom);
    }

    pub(super) fn relink(&self, row: i32) {
        let Ok(index) = usize::try_from(row) else {
            return;
        };
        let target = self
            .rows
            .borrow()
            .get(index)
            .and_then(|row| row.source.origin().map(str::to_string));
        let Some(target) = target else {
            return;
        };
        let sources = self.row_sources();
        let context = self.row_context(&sources);
        if let Some(row) = self.rows.borrow_mut().get_mut(index) {
            apply_link(row, &target, &context);
        }
        self.refresh_row(index);
        self.pending.stop();
        self.autosave();
    }

    pub(super) fn refresh_options(&self) {
        let sources = self.row_sources();
        let mut rows = self.rows.borrow_mut();
        refresh_based_options(&mut rows, &sources.resolving);
        let count = rows.len();
        drop(rows);
        for index in 0..count {
            self.refresh_row(index);
        }
    }

    pub(super) fn relabel(&self) {
        let sources = self.row_sources();
        let context = self.row_context(&sources);
        let settings = PriceSettings {
            prices: self.built_from.borrow().clone(),
            groups: self.settings.borrow().model_groups.clone(),
        };
        let mut rows = self.rows.borrow_mut();
        for (row, error) in rows.iter_mut().zip(self.errors.borrow().iter()) {
            let entry = settings.prices.get(&row.model);
            let is_group = matches!(row.source, Source::Grouped);
            let fresh = if is_group {
                build_group_row(&row.model, &settings, &context)
            } else {
                build_row(&row.model, entry, &context)
            };
            let is_linked_group = is_group && matches!(entry, Some(PriceOverride::Linked { .. }));
            let shows_linked_price = matches!(row.source, Source::Linked { .. })
                || (is_linked_group && error.is_empty());
            let typed = std::mem::replace(row, fresh);
            row.source = typed.source;
            row.added = typed.added;
            if !shows_linked_price {
                row.fields = typed.fields;
                row.tier_fields = typed.tier_fields;
                row.long_context = typed.long_context;
                row.tier_threshold = typed.tier_threshold;
            }
        }
        refresh_based_options(&mut rows, &sources.resolving);
        let count = rows.len();
        drop(rows);
        for index in 0..count {
            self.refresh_row(index);
        }
    }
}
