use super::*;
use std::collections::BTreeSet;

pub(super) type Values = BTreeMap<String, String>;

pub(super) const MODELS: [&str; 4] = ["a", "b", "claude-opus-5-5", "gpt-5.5"];
const GROUPS: [&str; 2] = ["g1", "g2"];
const SAME_AS: i32 = 2;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    Settings,
    Prices,
}

pub(super) struct Side {
    pub rig: Rig,
    pub news: SharedNews,
    pub online: bool,
    pub when_switched_off: BTreeMap<usize, Values>,
}

impl Part {
    pub(super) const ALL: [Part; 2] = [Part::Settings, Part::Prices];

    pub(super) fn of(key: &str) -> Part {
        if key.contains('/') {
            Part::Prices
        } else {
            Part::Settings
        }
    }
}

pub(super) fn values(settings: &Settings) -> Values {
    let mut all = Values::from([
        ("period".to_string(), format!("{:?}", settings.period)),
        (
            "show_speed".to_string(),
            format!("{:?}", settings.show_speed),
        ),
        ("agents".to_string(), format!("{:?}", settings.agents)),
    ]);
    for (model, price) in &settings.prices {
        all.insert(format!("prices/{model}"), format!("{price:?}"));
    }
    for (name, members) in &settings.model_groups {
        all.insert(format!("model_groups/{name}"), format!("{members:?}"));
    }
    all
}

pub(super) fn get<'a>(all: &'a Values, key: &str) -> &'a str {
    all.get(key).map_or("None", String::as_str)
}

pub(super) fn differing(one: &Values, other: &Values) -> Vec<String> {
    let keys: BTreeSet<&String> = one.keys().chain(other.keys()).collect();
    keys.into_iter()
        .filter(|key| get(one, key) != get(other, key))
        .cloned()
        .collect()
}

impl Side {
    pub(super) fn started(name: &str, text: &str, book: SharedBook) -> Side {
        let rig = Rig::with_status(&format!("histories-{name}"), text, None);
        *rig.sync.share.book.borrow_mut() = book;
        rig.window.set_page(Page::Prices);
        rig.open_with_removable_models();
        Side {
            rig,
            news: SharedNews::default(),
            online: true,
            when_switched_off: BTreeMap::new(),
        }
    }

    pub(super) fn restarted(&mut self, name: &str) -> Side {
        let book = self.rig.sync.share.book.borrow().to_toml().unwrap();
        let book = SharedBook::from_toml(&book).unwrap();
        Side {
            online: self.online,
            when_switched_off: std::mem::take(&mut self.when_switched_off),
            ..Side::started(name, &self.file(), book)
        }
    }

    pub(super) fn file(&self) -> String {
        std::fs::read_to_string(&self.rig.path).unwrap()
    }

    pub(super) fn values(&self) -> Values {
        values(&self.rig.settings())
    }

    pub(super) fn second(&mut self, now: i64) -> bool {
        self.rig.sync.share.now.set(now);
        self.rig.panel.keep_shared();
        let news = self.rig.told().pop();
        let has_told = news.is_some();
        self.news = news.unwrap_or_else(|| self.news.clone());
        has_told
    }

    pub(super) fn is_on(&self, part: Part) -> bool {
        let sync = &self.rig.panel.settings.borrow().sync;
        match part {
            Part::Settings => sync.share_settings,
            Part::Prices => sync.share_prices,
        }
    }

    pub(super) fn toggle(&self, part: Part, on: bool) {
        match part {
            Part::Settings => self.rig.state().invoke_share_settings_toggled(on),
            Part::Prices => self.rig.state().invoke_share_prices_toggled(on),
        }
    }

    pub(super) fn close(&self) {
        self.rig.panel.watch_machines(false);
        *self.rig.panel.window.borrow_mut() = None;
    }

    pub(super) fn reopen(&self) {
        if self.rig.panel.window.borrow().is_none() {
            *self.rig.panel.window.borrow_mut() = Some(self.rig.window.as_weak());
            self.rig.panel.open();
            self.rig.panel.watch_machines(true);
        }
    }

    pub(super) fn row(&self, model: &str) -> Option<i32> {
        let rows = self.rig.panel.rows.borrow();
        let place = rows.iter().position(|row| row.model == model)?;
        i32::try_from(place).ok()
    }

    pub(super) fn has_an_error(&self, model: &str) -> bool {
        let place = self.row(model).and_then(|row| usize::try_from(row).ok());
        place.is_some_and(|place| !self.rig.panel.errors.borrow()[place].is_empty())
    }

    pub(super) fn adds_a_model_without_a_price(&self, model: &str) {
        if self.row(model).is_none() {
            self.rig.state().invoke_add_model(model.into());
            advance_time(SECOND);
        }
    }

    pub(super) fn types(&self, model: &str, field: i32, text: &str) {
        if let Some(row) = self.row(model) {
            self.rig
                .state()
                .invoke_field_edited(row, field, text.into());
        }
    }

    pub(super) fn edit(&self, dice: &mut Dice) -> String {
        let state = self.rig.state();
        let model = MODELS[dice.roll(MODELS.len())];
        let group = GROUPS[dice.roll(GROUPS.len())];
        let what = match dice.roll(13) {
            0 => {
                state.invoke_choice_changed(PERIOD.key.into(), dice.roll(4) as i32);
                "changes the period".to_string()
            }
            1 => {
                state.invoke_show_speed_changed(dice.roll(2) as i32);
                "changes the speed switch".to_string()
            }
            2 => {
                state.invoke_agent_sessions_toggled("codex".into());
                "switches an agent".to_string()
            }
            3 | 4 => {
                if let Some(row) = self.row(model) {
                    state.invoke_model_removed(row);
                }
                format!("removes {model}")
            }
            5 => {
                if let Some(row) = self.row(model) {
                    state.invoke_group_created(row, group.into());
                }
                format!("puts {model} into {group}")
            }
            6 => {
                if let Some(row) = self.row(group) {
                    state.invoke_member_removed(row, 0);
                }
                format!("takes a member out of {group}")
            }
            7 => {
                if let Some(row) = self.row(group) {
                    state.invoke_model_removed(row);
                }
                format!("removes {group}")
            }
            8 => {
                if let Some(row) = self.row(model) {
                    state.invoke_source_chosen(row, SAME_AS);
                }
                format!("links {model}")
            }
            9 => {
                self.types(group, 1, &format!("{}.25", dice.roll(9)));
                format!("prices {group}")
            }
            _ => {
                self.adds_a_model_without_a_price(model);
                let text = format!("{}.5", dice.roll(90));
                self.types(model, dice.roll(2) as i32, &text);
                format!("prices {model} at {text}")
            }
        };
        advance_time(SECOND);
        what
    }
}
