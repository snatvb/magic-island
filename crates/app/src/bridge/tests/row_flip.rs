use super::*;
use magic_island_core::island::LimitShare;
use magic_island_core::settings::ShareWindow;

const NOW: &str = "2026-11-25T06:20:00Z";

#[test]
fn hovering_the_rows_shows_the_other_limit_window_and_leaving_restores_the_setting() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.rows = vec![SessionRow {
        limit_share: LimitShare {
            week: Some(9.24),
            five_hour: Some(41.0),
        },
        ..SessionRow::new(Provider::Claude, "a")
    }];
    let switches = switches(
        ShareRings::Money,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    switches.speed.set_share_window(ShareWindow::Week);
    let share = |switches: &DisplaySwitches| {
        let view = switches.expanded(&snapshot, utc(NOW));
        view.rows[0].limit_share.to_string()
    };
    assert_eq!(share(&switches), "9.2%");
    assert!(switches.note_hover(HoverZone::Rows, true));
    assert_eq!(share(&switches), "41%");
    assert!(switches.note_hover(HoverZone::Rows, false));
    assert_eq!(share(&switches), "9.2%");
    switches.speed.set_share_window(ShareWindow::FiveHour);
    assert_eq!(share(&switches), "41%");
}

#[test]
fn an_off_share_window_hides_the_share_and_makes_the_row_hover_inert() {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.rows = vec![SessionRow {
        limit_share: LimitShare {
            week: Some(9.24),
            five_hour: Some(41.0),
        },
        ..SessionRow::new(Provider::Claude, "a")
    }];
    let switches = switches(
        ShareRings::Money,
        SharePeriod::Week,
        LimitRingMode::Off,
        OuterRing::FiveHour,
        false,
    );
    switches.speed.set_share_window(ShareWindow::Off);
    let shown = |switches: &DisplaySwitches| {
        switches.expanded(&snapshot, utc(NOW)).rows[0]
            .limit_share
            .to_string()
    };
    assert_eq!(shown(&switches), "");
    assert!(!switches.note_hover(HoverZone::Rows, true));
    assert_eq!(shown(&switches), "");
    assert!(switches.note_hover(HoverZone::Shares, true));
}
