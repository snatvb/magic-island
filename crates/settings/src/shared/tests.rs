use super::*;
use crate::{Anchor, Placement, Position};
use magic_island_domain::period::Period;
use magic_island_pricing::{ModelPrice, PriceOverride};

const BOTH: SharedParts = SharedParts::ALL;
const NOON: i64 = 1_000_000;

struct Desk {
    settings: Settings,
    book: SharedBook,
}

impl Desk {
    fn with(text: &str) -> Desk {
        Desk {
            settings: Settings::from_toml(text).unwrap(),
            book: SharedBook::default(),
        }
    }

    fn turned_on_at(text: &str, now: i64) -> Desk {
        let mut desk = Desk::with(text);
        desk.look(now);
        desk
    }

    fn look(&mut self, now: i64) {
        self.book.observe(&self.settings, BOTH, now);
    }

    fn edit(&mut self, now: i64, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        self.look(now);
    }

    fn hear(&mut self, other: &Desk) {
        self.book.merge(&other.book.entries(BOTH), BOTH);
        self.settings = self.book.settle(&self.settings, BOTH);
    }

    fn keys(&self) -> Vec<String> {
        self.book.entries(BOTH).into_keys().collect()
    }

    fn input_price(&self, model: &str) -> Option<f64> {
        match self.settings.prices.get(model)? {
            PriceOverride::Custom { price, .. } => Some(price.input),
            PriceOverride::Linked { .. } => None,
        }
    }
}

fn exchange(one: &mut Desk, other: &mut Desk) {
    one.hear(other);
    other.hear(one);
}

fn price(input: f64) -> PriceOverride {
    ModelPrice {
        input,
        ..ModelPrice::default()
    }
    .into()
}

fn set_price(settings: &mut Settings, model: &str, input: f64) {
    settings.prices.insert(model.to_string(), price(input));
}

#[test]
fn only_changed_settings_that_do_not_belong_to_the_machine_are_recorded() {
    let untouched = Desk::turned_on_at("", NOON);
    assert_eq!(untouched.keys(), Vec::<String>::new());

    let changed = Desk::turned_on_at(
        r#"
        period = "7d"
        font = "Arial"
        island_size = "150%"
        drag_hint_seen = true
        [position.placement]
        mode = "free"
        x = 1
        y = 2
        [sync]
        name = "pc"
        connect = ["mac"]
        [prices."a/b"]
        input = 1.0
        [model_groups]
        mine = ["a/b"]
        "#,
        NOON,
    );
    assert_eq!(
        changed.keys(),
        ["model_groups/mine", "period", "prices/a/b"]
    );
}

#[test]
fn a_machine_never_takes_what_belongs_to_another_one() {
    let mut desk = Desk::with("");
    let before = desk.settings.clone();
    let foreign = [
        ("position", Value::Boolean(true)),
        ("sync", Value::Boolean(true)),
        ("font", Value::String("Arial".to_string())),
        ("island_size", Value::String("150%".to_string())),
        ("sync/connect", Value::Boolean(true)),
        ("prices", Value::Boolean(true)),
    ];
    let entries: SharedEntries = foreign
        .map(|(key, value)| {
            let value = Some(value);
            (key.to_string(), SharedEntry { at: NOON, value })
        })
        .into();

    desk.book.merge(&entries, BOTH);

    assert_eq!(desk.book, SharedBook::default());
    assert_eq!(desk.book.settle(&before, BOTH), before);
}

#[test]
fn only_the_parts_that_are_on_are_recorded_sent_and_taken() {
    let text = "period = \"7d\"\n[prices.m]\ninput = 1.0\n";
    for (parts, keys) in [
        (SharedParts::SETTINGS, vec!["period"]),
        (SharedParts::PRICES, vec!["prices/m"]),
        (SharedParts::default(), vec![]),
    ] {
        let mut book = SharedBook::default();
        book.observe(&Settings::from_toml(text).unwrap(), parts, NOON);
        assert_eq!(book.entries(BOTH).into_keys().collect::<Vec<_>>(), keys);

        let everything = Desk::turned_on_at(text, NOON).book;
        let sent = everything.entries(parts);
        assert_eq!(sent.into_keys().collect::<Vec<_>>(), keys);

        let mut taken = SharedBook::default();
        taken.merge(&everything.entries(BOTH), parts);
        assert_eq!(taken.entries(BOTH).into_keys().collect::<Vec<_>>(), keys);
    }
}

#[test]
fn a_fresh_machine_gets_the_settings_and_does_not_reset_them() {
    let mut old = Desk::turned_on_at("period = \"7d\"\nshow_speed = true\n", NOON);
    let mut fresh = Desk::turned_on_at("", NOON + 60_000);
    exchange(&mut old, &mut fresh);
    for desk in [&old, &fresh] {
        assert_eq!(desk.settings.period, Period::Days7);
        assert!(desk.settings.show_speed);
    }
}

#[test]
fn edits_of_different_models_made_apart_are_both_kept() {
    let mut pc = Desk::turned_on_at("[prices.a]\ninput = 1.0\n[prices.b]\ninput = 1.0\n", NOON);
    let mut mac = Desk::turned_on_at("", NOON);
    exchange(&mut pc, &mut mac);

    pc.edit(NOON + 10, |settings| set_price(settings, "a", 2.0));
    mac.edit(NOON + 20, |settings| {
        settings.prices.remove("b");
        set_price(settings, "c", 3.0);
    });
    exchange(&mut pc, &mut mac);

    for desk in [&pc, &mac] {
        assert_eq!(desk.input_price("a"), Some(2.0));
        assert_eq!(desk.input_price("b"), None);
        assert_eq!(desk.input_price("c"), Some(3.0));
    }
}

#[test]
fn the_later_edit_of_one_setting_wins_on_both_machines() {
    let mut pc = Desk::turned_on_at("", NOON);
    let mut mac = Desk::turned_on_at("", NOON);
    pc.edit(NOON + 20, |settings| settings.period = Period::Days7);
    mac.edit(NOON + 10, |settings| settings.period = Period::Days30);
    exchange(&mut mac, &mut pc);
    assert_eq!(pc.settings.period, Period::Days7);
    assert_eq!(mac.settings.period, Period::Days7);
}

#[test]
fn a_slow_clock_does_not_undo_a_new_edit() {
    let mut ahead = Desk::turned_on_at("", NOON);
    ahead.edit(NOON + 3_600_000, |settings| settings.period = Period::Days7);
    let mut behind = Desk::turned_on_at("", NOON);
    behind.hear(&ahead);

    behind.edit(NOON + 1, |settings| settings.period = Period::Today);
    ahead.hear(&behind);

    assert_eq!(ahead.settings.period, Period::Today);
}

#[test]
fn edits_made_at_the_same_moment_end_the_same_everywhere() {
    let mut pc = Desk::turned_on_at("[prices.m]\ninput = 1.0\n", NOON);
    let mut mac = Desk::turned_on_at("[prices.m]\ninput = 2.0\n", NOON);
    exchange(&mut pc, &mut mac);
    assert_eq!(pc.settings, mac.settings);
}

#[test]
fn machines_agree_whatever_the_order_of_edits_and_meetings() {
    let mut seed = 7_u64;
    let mut next = |limit: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % limit
    };
    for round in 0..40 {
        let mut desks: Vec<Desk> = (0..3).map(|_| Desk::turned_on_at("", NOON)).collect();
        for _ in 0..30 {
            let (who, whom, model) = (next(3) as usize, next(3) as usize, next(3).to_string());
            let (now, input) = (NOON + next(50) as i64, next(4) as f64);
            match next(4) {
                0 if who != whom => {
                    let entries = desks[whom].book.entries(BOTH);
                    let desk = &mut desks[who];
                    desk.book.merge(&entries, BOTH);
                    desk.settings = desk.book.settle(&desk.settings, BOTH);
                }
                1 => desks[who].edit(now, |settings| {
                    settings.prices.remove(&model);
                }),
                2 => desks[who].edit(now, |settings| set_price(settings, &model, input)),
                _ => desks[who].edit(now, |settings| settings.show_speed = !settings.show_speed),
            }
        }
        for _ in 0..2 {
            for (who, whom) in [(0, 1), (1, 2), (2, 0), (1, 0), (2, 1), (0, 2)] {
                let entries = desks[whom].book.entries(BOTH);
                let desk = &mut desks[who];
                desk.book.merge(&entries, BOTH);
                desk.settings = desk.book.settle(&desk.settings, BOTH);
            }
        }
        assert_eq!(desks[0].settings, desks[1].settings, "round {round}");
        assert_eq!(desks[1].settings, desks[2].settings, "round {round}");
        assert_eq!(desks[0].book, desks[2].book, "round {round}");
    }
}

#[test]
fn a_value_this_version_cannot_read_is_passed_on_and_is_not_an_edit() {
    let newer = SharedEntries::from(
        [
            ("period", Value::String("90d".to_string())),
            ("new_switch", Value::Boolean(true)),
            ("prices/m", Value::String("free".to_string())),
        ]
        .map(|(key, value)| {
            let value = Some(value);
            (key.to_string(), SharedEntry { at: NOON, value })
        }),
    );
    let mut desk = Desk::turned_on_at("", NOON);
    desk.book.merge(&newer, BOTH);
    desk.settings = desk.book.settle(&desk.settings, BOTH);
    assert_eq!(desk.settings, Settings::default());

    desk.book = SharedBook::from_toml(&desk.book.to_toml().unwrap()).unwrap();
    desk.look(NOON + 10);
    assert_eq!(desk.book.entries(BOTH), newer);

    desk.edit(NOON + 20, |settings| settings.period = Period::Days7);
    let period = &desk.book.entries(BOTH)["period"];
    assert_eq!(period.value, Some(Value::String("7d".to_string())));
}

fn told(key: &str, value: &str) -> SharedEntries {
    let value = Some(Value::String(value.to_string()));
    [(key.to_string(), SharedEntry { at: NOON, value })].into()
}

#[test]
fn a_setting_unknown_before_an_update_is_taken_after_it() {
    let mut book = SharedBook::default();
    book.merge(&told("setting_of_tomorrow", "30d"), BOTH);
    book.settle(&Settings::default(), BOTH);
    let stored = book.to_toml().unwrap();

    let stored = stored.replace("setting_of_tomorrow", "period");
    let mut updated = SharedBook::from_toml(&stored).unwrap();
    updated.observe(&Settings::default(), BOTH, NOON + 500);

    let settled = updated.settle(&Settings::default(), BOTH);
    assert_eq!(settled.period, Period::Days30);
}

#[test]
fn a_setting_this_version_dropped_is_not_erased_on_the_others() {
    let entries = told("setting_of_yesterday", "x");
    let mut book = SharedBook::default();
    book.merge(&entries, BOTH);
    book.observe(&Settings::default(), BOTH, NOON + 500);
    assert_eq!(book.entries(BOTH), entries);
    book.claim(&Settings::default(), BOTH, NOON + 500);
    assert_eq!(
        book.entries(BOTH)["setting_of_yesterday"],
        entries["setting_of_yesterday"]
    );
}

#[test]
fn values_that_became_usual_are_forgotten_and_the_rest_keeps_its_time() {
    let mut desk = Desk::turned_on_at(
        "period = \"7d\"\nshow_speed = true\n[prices.a]\ninput = 1.0\n[prices.b]\ninput = 1.0\n",
        NOON,
    );
    desk.settings = Settings::from_toml("period = \"7d\"\n[prices.a]\ninput = 2.0\n").unwrap();

    desk.book.forget_lost(&desk.settings, SharedParts::SETTINGS);
    assert_eq!(desk.keys(), ["period", "prices/a", "prices/b"]);
    desk.book.forget_lost(&desk.settings, SharedParts::PRICES);
    assert_eq!(desk.keys(), ["period", "prices/a"]);

    desk.look(NOON + 10);
    let entries = desk.book.entries(BOTH);
    assert_eq!(
        (entries["period"].at, entries["prices/a"].at),
        (NOON, NOON + 10)
    );
}

#[test]
fn a_price_that_is_not_a_number_never_leaves_the_machine() {
    let desk = Desk::turned_on_at("[prices.m]\ninput = inf\n[prices.n]\ninput = nan\n", NOON);
    assert_eq!(desk.keys(), Vec::<String>::new());
}

#[test]
fn a_book_survives_its_file() {
    let mut desk = Desk::turned_on_at(
        "period = \"7d\"\n[prices.\"a/b.c\"]\ninput = 1.0\noutput = 0.1\n[limit_alerts]\nweek = [10]\n",
        NOON,
    );
    desk.edit(NOON + 1, |settings| settings.prices.clear());
    let read = SharedBook::from_toml(&desk.book.to_toml().unwrap());
    assert_eq!(read, Some(desk.book));
}

#[test]
fn a_machine_chosen_as_the_source_gives_everything_even_untouched_settings() {
    let mut pc = Desk::turned_on_at("period = \"7d\"\n[prices.only-pc]\ninput = 1.0\n", NOON);
    let mut mac = Desk::with("show_speed = true\n[prices.only-mac]\ninput = 2.0\n");
    let from_pc = pc.book.entries(BOTH);

    mac.book.merge(&from_pc, BOTH);
    mac.book.claim(&mac.settings, BOTH, NOON - 100);
    exchange(&mut pc, &mut mac);

    for desk in [&pc, &mac] {
        assert_eq!(desk.settings.period, Period::Today);
        assert!(desk.settings.show_speed);
        assert_eq!(desk.input_price("only-pc"), None);
        assert_eq!(desk.input_price("only-mac"), Some(2.0));
    }
}

#[test]
fn settings_taken_from_another_machine_replace_all_but_the_place() {
    let pc = Desk::turned_on_at("period = \"7d\"\n[prices.pc]\ninput = 1.0\n", NOON);
    let mut mac = Desk::with("show_speed = true\nfont = \"Arial\"\n[prices.mac]\ninput = 2.0\n");
    let place = Position {
        monitor: None,
        placement: Placement::Snapped {
            anchor: Anchor::TopLeft,
        },
    };
    mac.settings.position = place.clone();
    let others = pc.book.entries(BOTH);
    assert!(differs_from(&mac.settings, &others, SharedParts::SETTINGS));

    let taken = taken_from(&mac.settings, &others, SharedParts::SETTINGS);

    assert_eq!(taken.period, Period::Days7);
    assert!(!taken.show_speed);
    assert_eq!(taken.font.as_deref(), Some("Arial"));
    assert_eq!(taken.position, place);
    assert_eq!(taken.prices, mac.settings.prices);
    assert!(!differs_from(&taken, &others, SharedParts::SETTINGS));
}

#[test]
fn changes_are_written_next_to_what_the_file_already_has() {
    let text = "zebra = 1\npill_speed_window = \"60s\"\n[prices.old]\ninput = 1.0\n[sync]\nname = \"pc\"\n";
    let before = Settings::from_toml(text).unwrap();
    let mut after = before.clone();
    after.period = Period::Days7;
    after.prices.clear();
    after.island_speed_window = crate::SpeedWindow::S5;
    after.model_groups = BTreeMap::from([("g".to_string(), vec!["m".to_string()])]);

    let changes = shared_changes(&before, &after);
    let written = with_shared_changes(text, &changes).unwrap();

    assert_eq!(Settings::from_toml(&written).unwrap(), after);
    let table: Table = toml::from_str(&written).unwrap();
    assert_eq!(table["zebra"], Value::Integer(1));
    assert!(!table.contains_key("prices"), "{written}");
    assert!(!table.contains_key("pill_speed_window"), "{written}");
    assert!(!table.contains_key("share_rings"), "{written}");
}

#[test]
fn old_keys_of_the_file_do_not_come_back_after_a_restart() {
    for (file, key, value) in [
        (
            "[ring_colors]\nouter_on_pace = \"#112233\"\nouter_over_pace = \"#445566\"\n",
            "limit_colors",
            None,
        ),
        (
            "share_rings = \"month\"\n",
            "share_rings",
            Some(Value::String("tokens".to_string())),
        ),
    ] {
        let mut desk = Desk::turned_on_at(file, NOON);
        let before = desk.settings.clone();
        let entry = SharedEntry {
            at: NOON + 5,
            value,
        };
        desk.book.merge(&[(key.to_string(), entry)].into(), BOTH);
        desk.settings = desk.book.settle(&before, BOTH);
        let changes = shared_changes(&before, &desk.settings);

        let written = with_shared_changes(file, &changes).unwrap();

        assert_eq!(
            Settings::from_toml(&written).unwrap(),
            desk.settings,
            "{key}"
        );
    }
}
