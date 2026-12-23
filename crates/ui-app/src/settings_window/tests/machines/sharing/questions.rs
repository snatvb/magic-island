use super::*;

#[test]
fn different_prices_are_asked_about_and_nothing_changes_until_the_answer() {
    let rig = Rig::beside("ask", PC, mac(MAC, SharedParts::default(), NOON));
    rig.state().invoke_share_prices_toggled(true);
    let (title, note, options) = rig.question();
    assert_eq!(title, "Whose prices to start with?");
    assert_eq!(
        note,
        "They replace the prices of the others. After that the latest change wins."
    );
    assert_eq!(options, ["This machine, pc", "mac"]);
    assert!(!rig.view().share_prices);

    rig.state().invoke_share_cancelled();
    assert!(!rig.asks());
    rig.state().invoke_share_answered(1);
    assert!(!rig.settings().sync.share_prices);
    assert_eq!(rig.told(), []);

    rig.state().invoke_share_prices_toggled(true);
    rig.panel.watch_machines(false);
    assert!(!rig.asks());
}

#[test]
fn prices_start_from_the_chosen_machine() {
    for (name, answer, opus, haiku) in [
        ("whose-own", 0, Some(1.0), None),
        ("whose-mac", 1, Some(2.0), Some(3.0)),
    ] {
        let rig = Rig::beside(name, PC, mac(MAC, SharedParts::PRICES, NOON + 60_000));
        rig.state().invoke_share_prices_toggled(true);
        rig.state().invoke_share_answered(answer);

        let settings = rig.settings();
        assert!(settings.sync.share_prices, "{name}");
        assert_eq!(price(&settings, "claude-opus-5-5"), opus, "{name}");
        assert_eq!(price(&settings, "claude-haiku-5-5"), haiku, "{name}");
        assert_eq!(settings.model_groups.is_empty(), answer == 0, "{name}");

        let told = rig.told().pop().unwrap();
        let mut there = SharedBook::default();
        let mac_settings = Settings::from_toml(MAC).unwrap();
        there.merge(
            &mac(MAC, SharedParts::PRICES, NOON + 60_000).shared.entries,
            BOTH,
        );
        there.merge(&told.entries, BOTH);
        let there = there.settle(&mac_settings, SharedParts::PRICES);
        assert_eq!(there.prices, settings.prices, "{name}");
        assert_eq!(there.model_groups, settings.model_groups, "{name}");
    }
}

#[test]
fn settings_are_asked_about_only_when_the_other_machine_shares_different_ones() {
    for (name, copy, asks) in [
        (
            "settings-not-there",
            mac(MAC, SharedParts::PRICES, NOON),
            false,
        ),
        ("settings-same", mac(PC, BOTH, NOON), false),
        ("settings-other", mac(MAC, BOTH, NOON), true),
    ] {
        let rig = Rig::beside(name, PC, copy);
        rig.state().invoke_share_settings_toggled(true);
        assert_eq!(rig.asks(), asks, "{name}");
        assert_eq!(rig.view().share_settings, !asks, "{name}");
        if asks {
            assert_eq!(rig.question().0, "Whose settings to start with?");
            rig.state().invoke_share_answered(1);
            let settings = rig.settings();
            assert!(settings.show_speed && settings.sync.share_settings);
            assert_eq!(settings.period, Period::Today);
            assert_eq!(settings.font.as_deref(), Some("Arial"));
            assert_eq!(price(&settings, "claude-opus-5-5"), Some(1.0));
        }
    }
}

#[test]
fn prices_of_another_machine_are_taken_after_a_question() {
    let rig = Rig::beside("take", PC, mac(MAC, SharedParts::default(), NOON));
    rig.state().invoke_prices_wanted("mac".into());
    let (title, note, options) = rig.question();
    assert_eq!(title, "Take prices from mac?");
    assert_eq!(
        note,
        "Your prices and model groups here become the same as there. 3 prices differ."
    );
    assert_eq!(options, ["Take prices"]);

    rig.state().invoke_share_answered(0);

    let settings = rig.settings();
    let theirs = Settings::from_toml(MAC).unwrap();
    assert_eq!(settings.prices, theirs.prices);
    assert_eq!(settings.model_groups, theirs.model_groups);
    assert!(!settings.show_speed && !settings.sync.share_prices);
    let status = ("✓ Prices are taken from mac".to_string(), true);
    assert_eq!(rig.status_line(), status);
}

#[test]
fn an_answer_means_the_same_after_the_other_machine_left() {
    let rig = Rig::beside("left-take", PC, mac(MAC, SharedParts::default(), NOON));
    rig.state().invoke_prices_wanted("mac".into());
    rig.sync.share.copies.take();
    rig.state().invoke_share_answered(0);
    assert_eq!(price(&rig.settings(), "claude-haiku-5-5"), Some(3.0));

    let rig = Rig::beside("left-own", PC, mac(MAC, BOTH, NOON + 5));
    rig.state().invoke_share_settings_toggled(true);
    rig.sync.share.copies.take();
    rig.state().invoke_share_answered(0);
    rig.arrives(mac(MAC, BOTH, NOON + 5));
    assert!(!rig.settings().show_speed);
    assert_eq!(rig.settings().period, Period::Days7);
}

#[test]
fn a_price_being_typed_does_not_come_back_over_the_taken_ones() {
    let rig = Rig::beside("typed-take", PC, mac(MAC, SharedParts::default(), NOON));
    rig.panel.open();
    let row = row_of(&rig.panel, "claude-opus-5-5");
    rig.state().invoke_field_edited(row as i32, 0, "7".into());
    rig.state().invoke_prices_wanted("mac".into());
    rig.state().invoke_share_answered(0);
    advance_time(SECOND);
    assert_eq!(price(&rig.settings(), "claude-opus-5-5"), Some(2.0));
}

#[test]
fn the_chosen_machine_is_the_pattern_for_a_third_one_too() {
    let pattern = "period = \"30d\"\n[prices.a]\ninput = 1.0\n";
    let nas = "show_speed = true\n[prices.extra]\ninput = 9.0\n";
    let nas = named("nas", mac(nas, BOTH, NOON + 60_000));
    let rig = Rig::beside("three", PC, mac("", SharedParts::default(), NOON));
    rig.all_arrive(vec![mac(pattern, BOTH, NOON), nas]);
    for toggled in [
        SettingsState::invoke_share_settings_toggled,
        SettingsState::invoke_share_prices_toggled,
    ] {
        toggled(&rig.state(), true);
        assert_eq!(rig.question().2, ["This machine, pc", "mac", "nas"]);
        rig.state().invoke_share_answered(1);
    }
    let settings = rig.settings();
    assert_eq!(settings.period, Period::Days30);
    assert!(!settings.show_speed);
    assert_eq!(settings.prices.keys().collect::<Vec<_>>(), ["a"]);
}

fn named(name: &str, copy: MachineCopy) -> MachineCopy {
    MachineCopy {
        name: name.to_string(),
        ..copy
    }
}

#[test]
fn an_edit_made_there_while_the_question_was_open_is_kept() {
    let old = "period = \"30d\"\n[prices.a]\ninput = 5.0\n";
    let new = "period = \"24h\"\n[prices.a]\ninput = 6.0\n";
    let rig = Rig::beside("meanwhile", PC, mac(old, BOTH, NOON));
    rig.sync.share.now.set(NOON + 60_000);
    rig.state().invoke_share_settings_toggled(true);
    rig.arrives(mac(new, BOTH, NOON + 50_000));
    rig.state().invoke_share_answered(1);
    rig.arrives(mac(old, BOTH, NOON));
    rig.state().invoke_share_prices_toggled(true);
    rig.arrives(mac(new, BOTH, NOON + 50_000));
    rig.state().invoke_share_answered(1);
    assert_eq!(rig.settings().period, Period::Hours24);
    assert_eq!(price(&rig.settings(), "a"), Some(6.0));

    let rig = Rig::beside("meanwhile-take", PC, mac(old, BOTH, NOON));
    rig.state().invoke_prices_wanted("mac".into());
    rig.arrives(mac(new, BOTH, NOON + 50_000));
    rig.state().invoke_share_answered(0);
    assert_eq!(price(&rig.settings(), "a"), Some(6.0));
}

#[test]
fn a_machine_that_has_just_come_back_and_told_nothing_yet_is_taken_as_it_was_asked_about() {
    let rig = Rig::beside("back", PC, mac(MAC, BOTH, NOON));
    rig.state().invoke_share_settings_toggled(true);
    let silent = MachineCopy {
        name: "mac".to_string(),
        ..MachineCopy::default()
    };
    rig.all_arrive(vec![silent]);
    rig.state().invoke_share_answered(1);
    assert!(rig.settings().show_speed);
}

#[test]
fn what_the_chosen_machine_lacks_does_not_come_back_from_a_third_one() {
    let extra = "[agents]\nlimits_off = [\"codex\"]\n[prices.extra]\ninput = 9.0\n";
    let own = PC.replace("[prices.", &format!("{extra}[prices."));
    let pattern = "period = \"30d\"\n[prices.a]\ninput = 2.0\n";
    let chosen = || mac(pattern, BOTH, NOON);
    let same_as_here = || named("nas", mac(&own, BOTH, NOON));
    for (name, before, during) in [
        ("third-same", vec![chosen(), same_as_here()], None),
        (
            "third-joins",
            vec![chosen()],
            Some(vec![chosen(), same_as_here()]),
        ),
        ("third-away", vec![chosen()], None),
    ] {
        let rig = Rig::beside(name, &own, mac("", SharedParts::default(), NOON));
        rig.sync.share.now.set(NOON + 60_000);
        rig.all_arrive(before);
        for toggled in [
            SettingsState::invoke_share_settings_toggled,
            SettingsState::invoke_share_prices_toggled,
        ] {
            toggled(&rig.state(), true);
            assert_eq!(rig.question().2, ["This machine, pc", "mac"], "{name}");
            if let Some(during) = &during {
                rig.all_arrive(during.clone());
            }
            rig.state().invoke_share_answered(1);
        }
        rig.all_arrive(vec![chosen(), same_as_here()]);
        let settings = rig.settings();
        assert_eq!(models(&settings), ["a"], "{name}");
        assert_eq!(settings.agents, Settings::default().agents, "{name}");
        assert_eq!(settings.period, Period::Days30, "{name}");
    }
}

#[test]
fn a_question_opened_while_a_name_is_typed_takes_the_keys() {
    let rig = Rig::beside("typing-name", PC, mac(MAC, BOTH, NOON));
    rig.click(FIELD_X, 218.0);
    rig.press('z'.into());
    rig.state().invoke_share_prices_toggled(true);
    advance_time(SECOND);
    render_last_window(SIZE.0, SIZE.1);
    let name = rig.stored().name;
    rig.press('y'.into());
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name, name);
    rig.press(Key::Escape.into());
    assert!(!rig.asks());
}

#[test]
fn prices_kept_here_replace_those_of_a_machine_that_shares_them_later() {
    let rig = Rig::beside("later", PC, mac(MAC, SharedParts::default(), NOON));
    rig.state().invoke_share_prices_toggled(true);
    rig.state().invoke_share_answered(0);

    let theirs = Settings::from_toml(MAC).unwrap();
    let mut there = SharedBook::default();
    there.observe(&theirs, SharedParts::PRICES, NOON - 1);
    there.merge(&rig.told().pop().unwrap().entries, BOTH);
    let there = there.settle(&theirs, SharedParts::PRICES);
    assert_eq!(there.prices, rig.settings().prices);
    assert!(there.model_groups.is_empty());
}

#[test]
fn the_question_is_answered_by_clicks_and_left_by_escape_or_a_click_outside() {
    const MIDDLE_X: f32 = 440.0;
    const PRICES_SWITCH: (f32, f32) = (SWITCH_X, 621.0);
    const TITLE: (f32, f32) = (MIDDLE_X, 437.0);
    const THIS_MACHINE: (f32, f32) = (MIDDLE_X, 532.0);
    const THE_OTHER_ONE: (f32, f32) = (MIDDLE_X, 578.0);
    const CANCEL: (f32, f32) = (MIDDLE_X, 618.0);
    const OUTSIDE: (f32, f32) = (SWITCH_X, 543.0);
    let rig = Rig::beside("clicks", PC, mac(MAC, SharedParts::default(), NOON));
    let click = |(x, y): (f32, f32)| rig.click(x, y);
    for leaves in [CANCEL, OUTSIDE] {
        click(PRICES_SWITCH);
        click(TITLE);
        assert!(rig.asks());
        click(leaves);
        assert!(!rig.asks(), "{leaves:?}");
    }
    click(PRICES_SWITCH);
    for key in [Key::Return, Key::Tab, Key::Tab] {
        rig.press(key.into());
        rig.press('q'.into());
    }
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name.as_deref(), Some("pc"));
    assert!(rig.asks());
    rig.press(Key::Escape.into());
    assert!(!rig.asks());
    let sync = rig.settings().sync;
    assert!(!sync.share_prices && !sync.share_settings);

    click(PRICES_SWITCH);
    click(THE_OTHER_ONE);
    assert!(rig.settings().sync.share_prices);
    assert_eq!(price(&rig.settings(), "claude-opus-5-5"), Some(2.0));

    rig.state().invoke_share_prices_toggled(false);
    assert!(!rig.settings().sync.share_prices);
    rig.arrives(mac(PC, SharedParts::default(), NOON));
    click(PRICES_SWITCH);
    click(THIS_MACHINE);
    assert!(rig.settings().sync.share_prices);
    assert_eq!(price(&rig.settings(), "claude-opus-5-5"), Some(2.0));
}

#[test]
fn a_click_on_the_link_of_a_row_asks_about_its_prices() {
    let rig = Rig::beside("link", PC, mac(MAC, SharedParts::default(), NOON));
    rig.click(566.0, 339.0);
    assert_eq!(rig.question().0, "Take prices from mac?");
    let same = Rig::beside("no-link", PC, mac(PC, SharedParts::default(), NOON));
    same.click(566.0, 339.0);
    assert!(!same.asks());
}
