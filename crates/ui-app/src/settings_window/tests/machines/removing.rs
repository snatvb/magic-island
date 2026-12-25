use super::*;

const FOUR_MACHINES: &str = "[sync]\nname = \"pc\"\nconnect = [\"a\", \"b\", \"c\", \"d\"]\n";
const DOUBLE_CLICK: Duration = Duration::from_millis(150);
const JUST_BEFORE_THE_LINKS_WORK: Duration = Duration::from_millis(340);
const REST_OF_THE_PAUSE: Duration = Duration::from_millis(20);
const LONG_WORD: &str = "averyveryverylongsinglewordhostnameofmyworkstation01";
const MACHINE_ROW_LINES: std::ops::Range<usize> = 248..306;
const LINK_COLUMNS: std::ops::Range<usize> = 614..676;

#[test]
fn a_double_click_on_remove_removes_one_machine() {
    let rig = Rig::new("removing-double", FOUR_MACHINES);
    let y = rig.click_until("the first Remove", LINK_X, || rig.hosts().len() == 3);
    let click_after = |pause| {
        advance_time(pause);
        render_last_window(SIZE.0, SIZE.1);
        click(&rig.window, LINK_X, y);
        rig.hosts()
    };
    assert_eq!(click_after(Duration::ZERO), ["c", "d"]);
    assert_eq!(click_after(DOUBLE_CLICK), ["c", "d"]);
    assert_eq!(click_after(JUST_BEFORE_THE_LINKS_WORK), ["c", "d"]);
    assert_eq!(click_after(REST_OF_THE_PAUSE), ["d"]);
    assert_eq!(rig.stored().connect, ["d"]);
}

#[test]
fn a_replaced_machine_is_let_in_like_the_one_before() {
    let rig = Rig::new(
        "removing-incoming",
        "[sync]\nname = \"mac\"\naccept = [\"pc\"]\n",
    );
    rig.state().invoke_machine_removed("pc".into());
    assert!(!rig.stored().is_on());
    rig.state().invoke_add_machine("work-pc".into());
    assert!(rig.view().incoming);
    assert_eq!(rig.stored().connect, ["work-pc"]);
    assert_eq!(rig.stored().accept, ["work-pc"]);
}

fn link_pixels(name: &str, host: &str, greeting: &str) -> Vec<slint::Rgb8Pixel> {
    let link = LinkStatus::Connected {
        name: greeting.to_string(),
        icon: MachineIcon::Server,
        takes_icon: true,
        takes_name: false,
        renaming_to: None,
        last_change: None,
    };
    let status = HubStatus {
        machines: vec![linked(host, link)],
        listener: ListenerStatus::Off,
    };
    let text = format!("[sync]\nname = \"pc\"\nconnect = [\"{host}\"]\n");
    let _rig = Rig::with_status(name, &text, Some(status));
    let buffer = render_last_window_to_buffer(SIZE.0, SIZE.1);
    let line = |y: usize| {
        let start = y * SIZE.0 as usize;
        buffer[start + LINK_COLUMNS.start..start + LINK_COLUMNS.end].to_vec()
    };
    MACHINE_ROW_LINES.flat_map(line).collect()
}

fn link_ink(pixels: &[slint::Rgb8Pixel]) -> (usize, usize) {
    let width = LINK_COLUMNS.len();
    let columns = (0..width).filter(|x| {
        let mut column = pixels.iter().skip(*x).step_by(width);
        column.any(|pixel| pixel.b > 150 && pixel.r < 80)
    });
    let columns: Vec<usize> = columns.collect();
    (columns[0], columns[columns.len() - 1])
}

#[test]
fn a_long_word_leaves_remove_in_its_place() {
    let usual = link_ink(&link_pixels("removing-short", "mac", "mac"));
    let long_host = format!("{LONG_WORD}.tail1a2b3c.ts.net");
    for (name, host, greeting) in [
        ("removing-long-host", long_host.as_str(), "ws"),
        ("removing-long-title", LONG_WORD, LONG_WORD),
    ] {
        assert_eq!(
            link_ink(&link_pixels(name, host, greeting)),
            usual,
            "{name}"
        );
    }
}
