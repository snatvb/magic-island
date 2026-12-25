use super::*;
use magic_island_protocol::{AskedUpdate, MachineCopy, PeerBuild};
use magic_island_update::{UpdateFailure, UpdateProgress, UpdateStep};
use slint::private_unstable_api::re_exports::{
    AccessibleRole, AccessibleStringProperty, ItemRc, WindowInner,
};
use std::ops::Range;

pub const NEWEST: Version = Version {
    major: 0,
    minor: 14,
    patch: 0,
};
const OLD: Version = Version {
    minor: 13,
    ..NEWEST
};
const UPDATE_X: f32 = 570.0;
const NAME_X: f32 = 270.0;
const MAC_NAME_Y: f32 = 268.0;
const MAC_LINES: Range<f32> = 250.0..305.0;
const NAME_COLUMNS: Range<usize> = 256..676;
const DOUBLE_CLICK: Duration = Duration::from_millis(150);
const LONG: &str = "averyveryverylongsinglewordnameofmyworkstation01averyveryverylong";

pub fn note_the_question(status: &RefCell<Option<HubStatus>>, host: &str, version: Version) {
    let mut status = status.borrow_mut();
    let machines = status.iter_mut().flat_map(|status| &mut status.machines);
    for build in machines
        .filter(|machine| machine.host == host)
        .filter_map(|machine| machine.build.as_mut())
    {
        build.progress = None;
        build.asked = Some(AskedUpdate {
            version,
            is_overdue: false,
        });
    }
}

fn build_of(version: Version) -> PeerBuild {
    PeerBuild {
        version,
        takes_update: true,
        speaks_other_protocol: false,
        progress: None,
        asked: None,
    }
}

fn failed_on_the_newest() -> PeerBuild {
    let step = UpdateStep::Failed(UpdateFailure::DidNotStart);
    PeerBuild {
        progress: Some(UpdateProgress {
            version: NEWEST,
            step,
        }),
        ..build_of(OLD)
    }
}

fn renamable(name: &str) -> LinkStatus {
    LinkStatus::Connected {
        name: name.to_string(),
        icon: MachineIcon::Laptop,
        takes_icon: true,
        takes_name: true,
        renaming_to: None,
        last_change: None,
    }
}

fn machine(host: &str, link: LinkStatus, build: PeerBuild) -> MachineStatus {
    MachineStatus {
        build: Some(build),
        ..linked(host, link)
    }
}

fn rig_with(name: &str, mac: MachineStatus, nas: PeerBuild) -> Rig {
    let status = HubStatus {
        machines: vec![mac, machine("nas", renamable("nas"), nas)],
        listener: ListenerStatus::Off,
    };
    Rig::with_status(name, TWO_MACHINES, Some(status))
}

fn one_older(name: &str) -> Rig {
    let mac = machine("mac", renamable("mac"), build_of(OLD));
    rig_with(name, mac, build_of(NEWEST))
}

fn both_older(name: &str) -> Rig {
    let mac = machine("mac", renamable("mac"), build_of(OLD));
    rig_with(name, mac, build_of(OLD))
}

fn links(rig: &Rig) -> Vec<String> {
    let rows = rig.state().get_machines();
    rows.iter().map(|row| row.update.to_string()).collect()
}

fn update_wish(host: &str) -> (String, MachineWish) {
    (host.to_string(), MachineWish::Update(NEWEST))
}

fn click_the_update_of_mac(rig: &Rig) {
    find_row_y(MAC_LINES.start, MAC_LINES.end, |y| {
        rig.click(UPDATE_X, y);
        !rig.sync.wished.borrow().is_empty()
    })
    .expect("the update link is in the row");
}

#[test]
fn an_older_machine_tells_its_version_and_has_the_link() {
    let failure = LinkStatus::Failed {
        reason: "another protocol".to_string(),
    };
    let met_with_another_protocol = PeerBuild {
        speaks_other_protocol: true,
        ..build_of(OLD)
    };
    let changed_now = connected("mac", MachineIcon::Laptop, Some(Instant::now()));
    for (name, link, build, state) in [
        (
            "updates-offered",
            renamable("mac"),
            build_of(OLD),
            "Connected · 0.13.0",
        ),
        (
            "updates-changed",
            changed_now,
            build_of(OLD),
            "Connected · 0.13.0 · last change 0 s ago",
        ),
        (
            "updates-protocol",
            failure,
            met_with_another_protocol,
            "Cannot connect · another protocol",
        ),
    ] {
        let rig = rig_with(name, machine("mac", link, build), build_of(NEWEST));
        assert_eq!(rig.machines()[0].1, state, "{name}");
        assert_eq!(rig.machines()[1].1, "Connected", "{name}");
        assert_eq!(links(&rig), ["Update to 0.14.0", ""], "{name}");
    }
}

#[test]
fn a_click_asks_for_the_newest_version_and_the_row_says_so_at_once() {
    let rig = one_older("updates-click");
    rig.state().set_status("something old".into());
    click_the_update_of_mac(&rig);
    assert_eq!(*rig.sync.wished.borrow(), [update_wish("mac")]);
    assert_eq!(rig.status_line(), (String::new(), true));
    let running = "Updating to 0.14.0…".to_string();
    let row = ("mac".to_string(), running, MachineTone::Quiet);
    assert_eq!(rig.machines()[0], row);
    assert_eq!(links(&rig), ["", ""]);
    rig.click(UPDATE_X, MAC_NAME_Y);
    assert_eq!(rig.sync.wished.borrow().len(), 1);
}

#[test]
fn a_question_is_on_the_screen_before_the_next_refresh() {
    let states = |rig: &Rig| -> Vec<String> {
        let rows = rig.machines().into_iter();
        rows.map(|(_, state, _)| state).collect()
    };
    let rig = both_older("updates-at-once");
    rig.state().invoke_machine_update_wanted("mac".into());
    assert_eq!(states(&rig), ["Updating to 0.14.0…", "Connected · 0.13.0"]);
    let rig = both_older("updates-all-at-once");
    rig.state().invoke_all_updates_wanted();
    assert_eq!(states(&rig), ["Updating to 0.14.0…"; 2]);
}

#[test]
fn the_row_follows_the_update_while_the_machine_is_away_and_after_it() {
    let rig = one_older("updates-steps");
    let shown_after = |link, build| {
        if let Some(status) = rig.sync.status.borrow_mut().as_mut() {
            status.machines[0] = machine("mac", link, build);
        }
        advance_time(SECOND);
        let (_, state, tone) = rig.machines().remove(0);
        (state, tone, links(&rig).remove(0))
    };
    let installing = || PeerBuild {
        progress: Some(UpdateProgress {
            version: NEWEST,
            step: UpdateStep::Installing,
        }),
        ..build_of(OLD)
    };
    for link in [renamable("mac"), LinkStatus::Waiting] {
        assert_eq!(
            shown_after(link, installing()),
            (
                "Updating to 0.14.0 · installing…".to_string(),
                MachineTone::Quiet,
                String::new()
            )
        );
    }
    assert_eq!(
        shown_after(renamable("mac"), build_of(NEWEST)),
        ("Connected".to_string(), MachineTone::Good, String::new())
    );
}

#[test]
fn a_failed_update_is_tried_again_by_the_link() {
    let mac = machine("mac", renamable("mac"), failed_on_the_newest());
    let rig = rig_with("updates-again", mac, build_of(NEWEST));
    let words = "Update to 0.14.0 failed: it did not start, the version before is back";
    let row = ("mac".to_string(), words.to_string(), MachineTone::Bad);
    assert_eq!(rig.machines()[0], row);
    assert_eq!(links(&rig), ["Try again", ""]);
    click_the_update_of_mac(&rig);
    assert_eq!(*rig.sync.wished.borrow(), [update_wish("mac")]);
    assert_eq!(rig.machines()[0].1, "Updating to 0.14.0…");
}

#[test]
fn a_machine_that_cannot_be_asked_is_named_in_the_status() {
    let rig = both_older("updates-refused");
    rig.sync.refusal.set(Some(WishRefusal::NotReachable));
    rig.state().invoke_machine_update_wanted("mac".into());
    assert_eq!(rig.status_line(), refused("This machine is not connected"));
    assert_eq!(links(&rig), ["Update to 0.14.0"; 2]);
    rig.state().invoke_all_updates_wanted();
    assert_eq!(rig.status_line(), refused("Not connected: mac, nas"));
}

#[test]
fn the_row_above_the_machines_asks_each_older_one() {
    let rig = both_older("updates-all");
    let shown = || {
        let view = rig.state().get_update_all();
        (view.title.to_string(), view.note.to_string())
    };
    let title = "2 machines have an older version".to_string();
    assert_eq!(shown(), (title, "Magic Island 0.14.0 is out".to_string()));
    let y = rig.click_until("Update all", LINK_X, || {
        !rig.sync.wished.borrow().is_empty()
    });
    let everyone = [update_wish("mac"), update_wish("nas")];
    assert_eq!(*rig.sync.wished.borrow(), everyone);
    assert_eq!(shown(), Default::default());
    assert!((MAC_LINES.start..MAC_LINES.end).contains(&y), "{y}");
}

#[test]
fn a_double_click_on_an_update_reaches_nothing_that_moved_under_the_pointer() {
    for (name, x) in [
        ("updates-double-all", LINK_X),
        ("updates-double-one", UPDATE_X),
    ] {
        for y in (250..420).step_by(6).map(|y| y as f32) {
            let rig = both_older(name);
            let hosts = rig.hosts();
            click(&rig.window, x, y);
            let wished = rig.sync.wished.borrow().clone();
            if wished.is_empty() {
                continue;
            }
            advance_time(DOUBLE_CLICK);
            render_last_window(SIZE.0, SIZE.1);
            click(&rig.window, x, y);
            assert_eq!(rig.hosts(), hosts, "{name} {y}");
            assert_eq!(*rig.sync.wished.borrow(), wished, "{name} {y}");
        }
    }
}

fn heights_of_remove(host: &str) -> Vec<f32> {
    let heights = (250..480).step_by(6).map(|y| y as f32);
    let removes = |y: &f32| {
        let rig = one_older("updates-remove-heights");
        click(&rig.window, LINK_X, *y);
        !rig.hosts().contains(&host.to_string())
    };
    heights.filter(removes).collect()
}

#[test]
fn a_row_that_comes_by_itself_puts_no_other_remove_under_the_pointer() {
    let heights = heights_of_remove("nas");
    assert!(!heights.is_empty());
    for y in heights {
        let rig = one_older("updates-row-comes");
        if let Some(status) = rig.sync.status.borrow_mut().as_mut() {
            status.machines[1].build = Some(build_of(OLD));
        }
        advance_time(SECOND);
        render_last_window(SIZE.0, SIZE.1);
        click(&rig.window, LINK_X, y);
        assert_eq!(rig.hosts(), ["mac", "nas"], "{y}");
    }
}

fn columns(is_shown: impl Fn(&slint::Rgb8Pixel) -> bool) -> Vec<usize> {
    let page = render_last_window_to_buffer(SIZE.0, SIZE.1);
    let pixel = |x: usize, y: usize| &page[y * SIZE.0 as usize + x];
    let lines = MAC_LINES.start as usize..MAC_LINES.end as usize;
    let is_inked = |x: &usize| lines.clone().any(|y| is_shown(pixel(*x, y)));
    NAME_COLUMNS.filter(is_inked).collect()
}

#[test]
fn three_links_leave_a_long_name_its_own_place_and_all_of_them_work() {
    let mac = machine("mac", renamable(LONG), build_of(OLD));
    let rig = rig_with("updates-three", mac, build_of(NEWEST));
    *rig.sync.share.copies.borrow_mut() = vec![MachineCopy {
        name: LONG.to_string(),
        differing_prices: 1,
        ..MachineCopy::default()
    }];
    for _the_refresh_and_the_fade_after_it in 0..2 {
        rig.panel.refresh_machines();
        advance_time(SECOND);
    }
    let is_blue = |pixel: &slint::Rgb8Pixel| pixel.b > 150 && pixel.r < 80;
    let is_label = |pixel: &slint::Rgb8Pixel| pixel.r > 150;
    let (blue, label) = (columns(is_blue), columns(is_label));
    let name_end = label[label.len() - 1];
    assert!(name_end + 12 <= blue[0], "{name_end} {}", blue[0]);

    let middle = |from: usize, to: usize| (from + to) as f32 / 2.0;
    let gaps = blue.windows(2).filter(|pair| pair[1] - pair[0] >= 12);
    let gaps: Vec<&[usize]> = gaps.collect();
    assert_eq!(gaps.len(), 2, "{blue:?}");
    let last = blue[blue.len() - 1];
    let take = middle(gaps[0][1], gaps[1][0]);
    let (update, remove) = (middle(blue[0], gaps[0][0]), middle(gaps[1][1], last));
    rig.click(take, MAC_NAME_Y + 10.0);
    assert!(!rig.state().get_share_question().title.is_empty());
    assert!(rig.sync.wished.borrow().is_empty());
    rig.state().invoke_share_cancelled();
    advance_time(SECOND);
    render_last_window(SIZE.0, SIZE.1);
    rig.click(update, MAC_NAME_Y + 10.0);
    assert_eq!(*rig.sync.wished.borrow(), [update_wish("mac")]);
    rig.click(remove, MAC_NAME_Y + 10.0);
    assert_eq!(rig.hosts(), ["nas"]);
}

#[test]
fn an_older_machine_is_renamed_beside_its_link() {
    let rig = one_older("updates-rename");
    rig.click(NAME_X, MAC_NAME_Y);
    rig.type_text("mini");
    advance_time(SECOND);
    render_last_window(SIZE.0, SIZE.1);
    rig.press(Key::Return.into());
    let name = MachineWish::Name("mini".to_string());
    assert_eq!(*rig.sync.wished.borrow(), [("mac".to_string(), name)]);
}

fn spoken(item: &ItemRc, said: &mut Vec<(AccessibleRole, String)>) {
    if let Some(label) = item.accessible_string_property(AccessibleStringProperty::Label) {
        said.push((item.accessible_role(), label.to_string()));
    }
    let mut child = item.first_child();
    while let Some(item) = child {
        spoken(&item, said);
        child = item.next_sibling();
    }
}

#[test]
fn a_screen_reader_meets_the_new_links_as_the_others() {
    let rig = both_older("updates-reader");
    let root = WindowInner::from_pub(rig.window.window()).component();
    let mut said = Vec::new();
    spoken(&ItemRc::new(root, 0), &mut said);
    let role_of = |label: &str| {
        let mut found = said.iter().filter(|(_, spoken)| spoken == label);
        found.next().map(|(role, _)| *role)
    };
    let role_of_a_link = role_of("Remove");
    assert!(role_of_a_link.is_some());
    assert_eq!(role_of("Update to 0.14.0"), role_of_a_link);
    assert_eq!(role_of("Update all"), role_of_a_link);
}
