use super::*;

const THEIRS: &str = "show_speed = true\n[prices.b]\ninput = 4.0\n";
const OPUS: &str = "claude-opus-5-5";

fn pc() -> Rig {
    let on = shares(PC, "share_settings = true\nshare_prices = true");
    let group = "[prices.g]\ninput = 1.0\noutput = 5.0\n[model_groups]\ng = [\"x\"]\n";
    let text = format!("{on}output = 5.0\n{group}");
    let rig = Rig::with_status("unfinished", &text, None);
    rig.sync.share.now.set(NOON);
    rig.window.set_page(Page::Prices);
    rig.open_with_removable_models();
    rig.panel.keep_shared();
    rig
}

impl Rig {
    fn types(&self, model: &str, field: i32, text: &str) {
        let row = row_of(&self.panel, model);
        self.state()
            .invoke_field_edited(row as i32, field, text.into());
        advance_time(SECOND);
    }

    fn typed(&self, model: &str) -> PriceRow {
        self.panel.rows.borrow()[row_of(&self.panel, model)].clone()
    }
}

struct Unfinished {
    case: &'static str,
    start: fn(&Rig),
    is_there: fn(&Rig) -> bool,
    finish: fn(&Rig),
}

const UNFINISHED: [Unfinished; 7] = [
    Unfinished {
        case: "a model without a price is given one",
        start: |rig| rig.state().invoke_add_model("my/model".into()),
        is_there: |rig| rig.typed("my/model").added,
        finish: |rig| rig.types("my/model", 0, "2"),
    },
    Unfinished {
        case: "a model without a price is removed",
        start: |rig| rig.state().invoke_add_model("my/model".into()),
        is_there: |rig| rig.typed("my/model").added,
        finish: |rig| {
            let row = row_of(&rig.panel, "my/model");
            rig.state().invoke_model_removed(row as i32);
        },
    },
    Unfinished {
        case: "a wrong price is corrected",
        start: |rig| rig.types(OPUS, 0, "12x"),
        is_there: |rig| rig.typed(OPUS).fields[0] == "12x",
        finish: |rig| rig.types(OPUS, 0, "12"),
    },
    Unfinished {
        case: "a wrong price of a group is corrected",
        start: |rig| rig.types("g", 1, "-3"),
        is_there: |rig| rig.typed("g").fields[1] == "-3",
        finish: |rig| rig.types("g", 1, "3"),
    },
    Unfinished {
        case: "a wrong long context price is switched off",
        start: |rig| {
            let row = row_of(&rig.panel, OPUS) as i32;
            rig.state().invoke_tier_toggled(row, true);
            rig.state().invoke_tier_field_edited(row, 1, "3x".into());
        },
        is_there: |rig| rig.typed(OPUS).tier_fields[0] == "3x",
        finish: |rig| {
            let row = row_of(&rig.panel, OPUS) as i32;
            rig.state().invoke_tier_toggled(row, false);
        },
    },
    Unfinished {
        case: "another page is opened",
        start: |rig| rig.types(OPUS, 0, "12x"),
        is_there: |rig| rig.typed(OPUS).fields[0] == "12x",
        finish: |rig| rig.window.set_page(Page::Usage),
    },
    Unfinished {
        case: "the window is closed",
        start: |rig| rig.types(OPUS, 0, "12x"),
        is_there: |rig| rig.typed(OPUS).fields[0] == "12x",
        finish: |rig| *rig.panel.window.borrow_mut() = None,
    },
];

#[test]
fn prices_wait_until_the_row_is_finished_and_settings_do_not() {
    for row in UNFINISHED {
        let rig = pc();
        (row.start)(&rig);
        advance_time(SECOND);

        rig.arrives(mac(THEIRS, BOTH, NOON + 9));
        rig.panel.keep_shared();
        assert!(rig.settings().show_speed, "{}", row.case);
        assert_eq!(price(&rig.settings(), "b"), None, "{}", row.case);
        assert!((row.is_there)(&rig), "{}", row.case);

        (row.finish)(&rig);
        advance_time(SECOND);
        rig.panel.keep_shared();
        assert_eq!(price(&rig.settings(), "b"), Some(4.0), "{}", row.case);
    }
}

#[test]
fn a_second_of_waiting_does_no_work() {
    let rig = pc();
    rig.types(OPUS, 0, "12x");
    rig.arrives(mac(THEIRS, BOTH, NOON + 9));
    let read = rig.sync.share.copies_read.get();
    let stored = rig.sync.share.stores.get();
    rig.told();
    rig.panel.keep_shared();
    assert_eq!(rig.sync.share.copies_read.get(), read);
    assert_eq!(rig.sync.share.stores.get(), stored);
    assert_eq!(rig.told(), []);
}

#[test]
fn an_edit_of_another_row_is_told_while_prices_wait() {
    let rig = pc();
    rig.types("g", 0, "12x");
    let theirs = "[prices.\"claude-opus-5-5\"]\ninput = 8.0\n";
    rig.arrives(mac(theirs, BOTH, NOON + 9));
    rig.told();
    rig.sync.share.now.set(NOON + 20);
    rig.types(OPUS, 0, "7");
    rig.panel.keep_shared();
    let told = rig.told().pop().unwrap().entries;
    assert_eq!(told["prices/claude-opus-5-5"].at, NOON + 20);

    rig.types("g", 0, "12");
    rig.panel.keep_shared();
    assert_eq!(price(&rig.settings(), OPUS), Some(7.0));
}

#[test]
fn a_model_being_added_here_and_there_keeps_the_later_price() {
    for (own, expected) in [(Some("2"), 2.0), (None, 4.0)] {
        let rig = pc();
        rig.state().invoke_add_model("b".into());
        rig.arrives(mac(THEIRS, BOTH, NOON + 9));
        rig.types(OPUS, 0, "7");
        assert_eq!(price(&rig.settings(), "b"), None);

        rig.sync.share.now.set(NOON + 20);
        match own {
            Some(text) => rig.types("b", 0, text),
            None => rig.panel.open(),
        }
        rig.panel.keep_shared();
        assert_eq!(price(&rig.settings(), "b"), Some(expected));
    }
}

#[test]
fn taken_prices_replace_the_waiting_ones_too() {
    let rig = pc();
    rig.types(OPUS, 0, "12x");
    let nas = MachineCopy {
        name: "nas".to_string(),
        ..mac(THEIRS, BOTH, NOON + 9)
    };
    let own = std::fs::read_to_string(&rig.path).unwrap();
    let other = "[prices.\"claude-opus-5-5\"]\ninput = 6.0\n";
    for (at, theirs) in [(NOON + 20, own.as_str()), (NOON + 30, other)] {
        rig.all_arrive(vec![nas.clone(), mac(theirs, BOTH, NOON)]);
        rig.sync.share.now.set(at);
        rig.told();
        rig.state().invoke_prices_wanted("mac".into());
        rig.state().invoke_share_answered(0);
        let removed = &rig.sync.share.book.borrow().entries(BOTH)["prices/b"];
        assert_eq!((removed.at, &removed.value), (NOON + 20, &None));
        let taken = Settings::from_toml(theirs).unwrap().prices;
        assert_eq!(rig.settings().prices, taken);
        rig.panel.keep_shared();
        assert_eq!(rig.settings().prices, taken);
    }
}

#[test]
fn a_waiting_price_that_is_taken_counts_as_an_edit_made_now() {
    let rig = pc();
    rig.types(OPUS, 0, "12x");
    let own = std::fs::read_to_string(&rig.path).unwrap();
    let theirs = format!("{own}[prices.b]\ninput = 4.0\n");
    rig.arrives(mac(&theirs, BOTH, NOON + 9));
    rig.sync.share.now.set(NOON + 20);
    rig.state().invoke_prices_wanted("mac".into());
    rig.state().invoke_share_answered(0);
    assert_eq!(price(&rig.settings(), "b"), Some(4.0));
    let stored = rig.sync.share.book.borrow().entries(BOTH);
    assert_eq!(stored["prices/b"].at, NOON + 20);
    assert_eq!(stored["prices/claude-opus-5-5"].at, NOON + 9);
}

#[test]
fn right_fields_beside_a_wrong_one_are_saved_with_it() {
    let rig = pc();
    rig.types(OPUS, 0, "2x");
    rig.types(OPUS, 1, "9");
    rig.arrives(mac(THEIRS, BOTH, NOON + 9));
    rig.types(OPUS, 0, "2");
    rig.panel.keep_shared();
    match &rig.settings().prices[OPUS] {
        PriceOverride::Custom { price, .. } => {
            assert_eq!((price.input, price.output), (2.0, 9.0));
        }
        PriceOverride::Linked { model } => panic!("linked to {model}"),
    }
    assert_eq!(price(&rig.settings(), "b"), Some(4.0));
}

#[test]
fn a_price_typed_while_the_file_could_not_be_written_is_saved_later() {
    for window_is_closed in [false, true] {
        let rig = pc();
        let text = std::fs::read_to_string(&rig.path).unwrap();
        std::fs::write(&rig.path, "half = ").unwrap();
        rig.arrives(mac(THEIRS, BOTH, NOON + 9));
        rig.types(OPUS, 0, "7");
        assert!(!rig.status_line().1);
        if window_is_closed {
            *rig.panel.window.borrow_mut() = None;
        }

        std::fs::write(&rig.path, text).unwrap();
        rig.panel.keep_shared();

        assert_eq!(price(&rig.settings(), OPUS), Some(7.0));
        assert_eq!(price(&rig.settings(), "b"), Some(4.0));
    }
}

#[test]
fn a_price_that_still_cannot_be_written_is_not_called_saved() {
    let rig = pc();
    let writable = std::fs::metadata(&rig.path).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&rig.path, read_only).unwrap();
    rig.types(OPUS, 0, "7");
    for _ in 0..3 {
        rig.panel.keep_shared();
        let (status, ok) = rig.status_line();
        assert!(status.starts_with("Not saved: ") && !ok, "{status}");
    }
    std::fs::set_permissions(&rig.path, writable).unwrap();
    rig.panel.keep_shared();
    assert_eq!(rig.status_line(), saved());
    assert_eq!(price(&rig.settings(), OPUS), Some(7.0));
}

#[test]
fn settings_that_came_while_a_price_could_not_be_written_are_not_forgotten() {
    let rig = pc();
    let text = std::fs::read_to_string(&rig.path).unwrap();
    std::fs::write(&rig.path, "half = ").unwrap();
    rig.types(OPUS, 0, "7");
    rig.arrives(mac("show_speed = true\n", BOTH, NOON + 9));
    rig.panel.open();
    std::fs::write(&rig.path, text).unwrap();
    rig.panel.keep_shared();
    assert!(rig.settings().show_speed);
}
