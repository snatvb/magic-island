use super::*;

const LATER: i64 = NOON + 86_400_000;
const HOUR: i64 = 3_600_000;

fn pc_with_both() -> String {
    shares(PC, "share_settings = true\nshare_prices = true")
}

fn alone(name: &str, text: &str) -> Rig {
    let rig = Rig::with_status(&format!("lasting-{name}"), text, None);
    rig.sync.share.now.set(NOON);
    rig
}

#[test]
fn an_edit_made_before_quitting_keeps_its_time() {
    let rig = alone("quit", &pc_with_both());
    rig.panel.keep_shared();
    rig.sync.share.now.set(NOON + 1_000);
    rig.state().invoke_choice_changed(PERIOD.key.into(), 0);
    rig.panel.flush_pending();
    rig.panel.keep_shared();

    let left = std::fs::read_to_string(&rig.path).unwrap();
    let next_day = alone("quit-next", &left);
    next_day.sync.share.now.set(LATER);
    *next_day.sync.share.book.borrow_mut() = rig.sync.share.book.borrow().clone();
    next_day.panel.keep_shared();
    next_day.arrives(mac("period = \"30d\"\n", BOTH, NOON + HOUR));
    assert_eq!(next_day.settings().period, Period::Days30);
}

#[test]
fn an_edit_made_while_sync_is_off_keeps_its_time() {
    let rig = alone("off", &pc_with_both());
    rig.panel.keep_shared();
    rig.state().invoke_sync_toggled(false);
    rig.sync.share.now.set(NOON + 1_000);
    rig.state().invoke_choice_changed(PERIOD.key.into(), 0);
    rig.panel.keep_shared();
    rig.sync.share.now.set(LATER);
    rig.state().invoke_sync_toggled(true);
    rig.panel.keep_shared();
    rig.arrives(mac("period = \"30d\"\n", BOTH, NOON + HOUR));
    assert_eq!(rig.settings().period, Period::Days30);
}

#[test]
fn a_machine_that_lost_its_settings_does_not_reset_the_others() {
    let theirs = "period = \"30d\"\nshow_speed = true\n[prices.a]\ninput = 1.0\n";
    let shared = mac(theirs, BOTH, NOON).shared.entries;
    let rig = alone("lost", "[sync]\nname = \"pc\"\nconnect = [\"mac\"]\n");
    rig.sync.share.now.set(LATER);
    rig.sync.share.book.borrow_mut().merge(&shared, BOTH);
    rig.state().invoke_share_settings_toggled(true);
    rig.state().invoke_share_prices_toggled(true);
    assert!(!rig.asks());

    let mut there = SharedBook::default();
    there.merge(&shared, BOTH);
    there.merge(&rig.told().pop().unwrap().entries, BOTH);
    let settings = Settings::from_toml(theirs).unwrap();
    assert_eq!(there.settle(&settings, BOTH), settings);

    rig.arrives(mac(theirs, BOTH, NOON));
    assert_eq!(rig.settings().prices, settings.prices);
    assert_eq!(rig.settings().period, Period::Days30);
}

#[test]
fn a_settings_file_missing_while_the_app_runs_erases_nothing() {
    let rig = alone("missing", &pc_with_both());
    rig.panel.keep_shared();
    rig.told();
    std::fs::remove_file(&rig.path).unwrap();
    rig.panel.open();
    rig.panel.keep_shared();
    assert_eq!(rig.told(), []);
    assert_eq!(
        price(&rig.panel.settings.borrow(), "claude-opus-5-5"),
        Some(1.0)
    );
}

#[test]
fn a_settings_file_that_forgot_the_machines_is_not_believed() {
    for speed_is_saved in [true, false] {
        let rig = alone(&format!("forgot-{speed_is_saved}"), &pc_with_both());
        rig.panel.keep_shared();
        rig.told();
        rig.panel.open();
        std::fs::remove_file(&rig.path).unwrap();
        if speed_is_saved {
            rig.state().invoke_show_speed_changed(1);
        } else {
            let row = row_of(&rig.panel, "claude-opus-5-5");
            rig.state().invoke_field_edited(row as i32, 0, "3".into());
        }
        advance_time(SECOND);
        rig.panel.open();
        rig.panel.keep_shared();
        assert_eq!(rig.told(), []);
        assert_eq!(rig.sync.share.stores.get(), 1);
    }
}

#[test]
fn a_change_in_labs_after_the_settings_file_was_lost_keeps_everything() {
    for (case, left) in [("missing", None), ("partial", Some("zebra = 2\n"))] {
        let own = format!("{}[prices.b]\ninput = 4.0\n", pc_with_both());
        let rig = alone(&format!("lost-file-{case}"), &own);
        rig.panel.keep_shared();
        let book = rig.sync.share.book.borrow().clone();
        let before = rig.settings();
        rig.told();
        std::fs::remove_file(&rig.path).unwrap();
        if let Some(text) = left {
            std::fs::write(&rig.path, text).unwrap();
        }
        rig.sync.share.now.set(LATER);
        rig.state().invoke_incoming_toggled(true);
        rig.panel.open();
        rig.panel.keep_shared();

        let mut expected = before;
        expected.sync.set_incoming(true);
        assert_eq!(rig.settings(), expected, "{case}");
        let text = std::fs::read_to_string(&rig.path).unwrap();
        assert_eq!(text.contains("zebra = 2"), left.is_some(), "{case}");
        assert_eq!(*rig.sync.share.book.borrow(), book, "{case}");
    }
}

#[test]
fn a_price_edited_while_the_settings_file_was_lost_does_not_remove_the_others_there() {
    let theirs = "[prices.\"claude-opus-5-5\"]\ninput = 1.0\n[prices.b]\ninput = 4.0\n";
    for (second_passes, file_comes_back) in [(true, true), (true, false), (false, false)] {
        let own = format!("{}[prices.b]\ninput = 4.0\n", pc_with_both());
        let rig = alone("lost-edit", &own);
        rig.panel.open();
        rig.arrives(mac(theirs, BOTH, NOON));
        std::fs::remove_file(&rig.path).unwrap();
        rig.sync.share.now.set(LATER);
        let row = row_of(&rig.panel, "claude-opus-5-5");
        rig.state().invoke_field_edited(row as i32, 0, "3".into());
        advance_time(SECOND);
        if second_passes {
            rig.panel.keep_shared();
        }
        if file_comes_back {
            let whole = own.replace("input = 1.0", "input = 3.0");
            std::fs::write(&rig.path, whole).unwrap();
        } else {
            rig.state().invoke_incoming_toggled(true);
        }
        rig.panel.keep_shared();
        assert_eq!(price(&rig.settings(), "claude-opus-5-5"), Some(3.0));
        assert_eq!(price(&rig.settings(), "b"), Some(4.0));
        let told = rig.told().pop().unwrap().entries;
        assert!(told["prices/b"].value.is_some());
    }
}

#[test]
fn news_that_come_while_the_settings_file_is_away_are_taken_when_it_is_back() {
    let rig = alone("away", &pc_with_both());
    rig.panel.keep_shared();
    let text = std::fs::read_to_string(&rig.path).unwrap();
    std::fs::remove_file(&rig.path).unwrap();
    rig.arrives(mac("period = \"30d\"\n", BOTH, NOON + 9));
    std::fs::write(&rig.path, text).unwrap();
    rig.panel.keep_shared();
    assert_eq!(rig.settings().period, Period::Days30);
}

#[test]
fn a_failing_save_is_reported_once_and_cleared_when_it_succeeds() {
    let rig = alone("report", &pc_with_both());
    rig.panel.keep_shared();
    let text = std::fs::read_to_string(&rig.path).unwrap();
    std::fs::write(&rig.path, "half = ").unwrap();
    rig.arrives(mac("period = \"30d\"\n", BOTH, NOON + 9));
    assert!(rig.status_line().0.starts_with("Not saved: "));

    rig.panel.set_status("another message", true);
    rig.panel.keep_shared();
    assert_eq!(rig.status_line(), ("another message".to_string(), true));

    std::fs::write(&rig.path, &text).unwrap();
    rig.panel.keep_shared();
    assert_eq!(rig.settings().period, Period::Days30);
    assert_eq!(rig.status_line(), saved());
}

#[test]
fn a_removed_price_stays_removed_after_the_switch_was_off() {
    let extra = "[prices.\"my/model\"]\ninput = 4.0\n";
    let rig = alone("removed", &format!("{}{extra}", pc_with_both()));
    rig.arrives(mac(extra, BOTH, NOON));
    rig.sync.share.copies.take();
    rig.open_with_removable_models();
    rig.sync.share.now.set(NOON + 10_000);
    let row = row_of(&rig.panel, "my/model");
    rig.state().invoke_model_removed(row as i32);
    advance_time(SECOND);
    rig.panel.keep_shared();
    assert_eq!(models(&rig.settings()), ["claude-opus-5-5"]);

    rig.state().invoke_share_prices_toggled(false);
    rig.sync.share.now.set(NOON + 20_000);
    rig.state().invoke_share_prices_toggled(true);
    rig.arrives(mac(extra, BOTH, NOON));
    assert_eq!(models(&rig.settings()), ["claude-opus-5-5"]);
}

#[test]
fn a_value_of_a_newer_version_does_not_stop_or_drop_the_others() {
    let own = format!(
        "{}[model_groups]\nmine = [\"claude-sonnet-5-5\"]\n",
        pc_with_both()
    );
    let rig = alone("newer", &own);
    let mut copy = mac(
        "period = \"30d\"\n[prices.b]\ninput = 2.0\n",
        BOTH,
        NOON + 9,
    );
    let newer = "[entries.\"prices/c\"]\nat = 1000009\nvalue = \"later\"\n\
        [entries.\"model_groups/new\"]\nat = 1000009\nvalue = \"later\"\n";
    let newer = SharedBook::from_toml(newer).unwrap().entries(BOTH);
    copy.shared.entries.extend(newer.clone());

    rig.arrives(copy);

    let settings = rig.settings();
    assert_eq!(settings.period, Period::Days30);
    assert_eq!(models(&settings), ["b", "claude-opus-5-5"]);
    assert_eq!(settings.model_groups.keys().collect::<Vec<_>>(), ["mine"]);
    let told = rig.told().pop().unwrap().entries;
    for (key, entry) in newer {
        assert_eq!(told[&key], entry, "{key}");
    }
}
