use super::limits::push_limits_of_all;
use super::*;
use magic_island_domain::limits::LimitWindow;
use magic_island_island::{MachineLimits, OtherLimits};
use magic_island_settings::MachineIcon;

fn mac(provider: Provider, kinds: &[LimitKind]) -> OtherLimits {
    let window = |kind: &LimitKind| LimitWindow {
        kind: kind.clone(),
        used_percent: 25.0,
        window_minutes: kind.minutes(),
        resets_at: Some(clock() + chrono::TimeDelta::hours(1)),
    };
    OtherLimits {
        machine: "mac".to_string(),
        icon: MachineIcon::Laptop,
        limits: MachineLimits {
            provider,
            windows: kinds.iter().map(window).collect(),
        },
        repeats: false,
    }
}

fn beside(other_limits: Vec<OtherLimits>) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups: limit_groups(),
        own_machine: Some("work-pc".to_string()),
        other_limits,
        ..plain_snapshot()
    }
}

fn window_with(snapshot: &IslandSnapshot) -> AppWindow {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits_of_all(&handle, snapshot, clock());
    window
}

fn drawn(snapshot: &IslandSnapshot) -> Vec<slint::Rgb8Pixel> {
    let window = window_with(snapshot);
    state(&window).set_loading(false);
    magic_island_ui_kit::test_platform::render_last_window_to_buffer(SCREEN_WIDTH, SCREEN_HEIGHT)
}

#[test]
fn the_strip_shows_the_groups_of_all_machines_and_counts_their_columns() {
    use LimitKind::{FiveHour, FiveHourModel, Month, SevenDay};
    let four = [FiveHour, SevenDay, Month, FiveHourModel("opus".to_string())];
    for (others, expected, columns) in [
        (Vec::new(), vec![("claude", "", 3)], 3),
        (
            vec![mac(Provider::Codex, &[FiveHour])],
            vec![("claude", "", 3), ("codex", "mac", 1)],
            3,
        ),
        (
            vec![mac(Provider::Claude, &four)],
            vec![("claude", "work-pc", 3), ("claude", "mac", 4)],
            4,
        ),
    ] {
        let window = window_with(&beside(others));
        let groups = state(&window).get_limit_groups();
        let shown: Vec<_> = groups
            .iter()
            .map(|group| {
                let limits = group.limits.row_count();
                (group.provider, group.machine, limits)
            })
            .collect();
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(provider, machine, limits)| (provider.into(), machine.into(), limits))
            .collect();
        assert_eq!(shown, expected);
        assert_eq!(state(&window).get_limit_columns(), columns);
    }
}

#[test]
fn a_bar_of_another_machine_is_counted_like_an_own_one() {
    let window = window_with(&beside(vec![mac(Provider::Codex, &[LimitKind::FiveHour])]));
    let group = state(&window).get_limit_groups().row_data(1).unwrap();
    let limit = group.limits.row_data(0).unwrap();
    assert_eq!(limit.name, "5 h");
    assert_eq!(limit.left_line, "75 % left · +25 % in 1h 0m");
    assert_eq!(limit.time_left, 20.0);
}

#[test]
fn the_strip_draws_the_name_of_the_machine() {
    let named = beside(vec![mac(Provider::Claude, &[LimitKind::FiveHour])]);
    let renamed = IslandSnapshot {
        own_machine: Some("play-pc".to_string()),
        ..named.clone()
    };
    assert!(drawn(&named) != drawn(&renamed));
}
