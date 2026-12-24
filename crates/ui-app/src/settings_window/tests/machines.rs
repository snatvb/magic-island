use super::*;
use crate::island_link_tests::panel_with_machines;
use crate::{MachineTone, SyncView};
use magic_island_protocol::{HubStatus, LinkStatus, ListenerStatus, MachineStatus};
use magic_island_settings::{MachineIcon, SyncSettings};
use magic_island_ui_kit::test_platform::{
    advance_time, render_last_window, render_last_window_to_buffer,
};
use slint::platform::Key;
use std::time::Instant;

mod focus;
mod icons;
mod limits;
mod removing;
mod sharing;
mod status_line;

const SIZE: (u32, u32) = (720, 1080);
const SECOND: Duration = Duration::from_secs(1);
const FIELD_X: f32 = 500.0;
const SWITCH_X: f32 = 640.0;
const LINK_X: f32 = 658.0;
const BELOW_TWO_ROWS_Y: f32 = 340.0;
const ONE_ROW_PX: f32 = 53.0;
const PAGE_Y: (f32, f32) = (110.0, 560.0);

const TWO_MACHINES: &str =
    "zebra = 1\n[sync]\nname = \"pc\"\nport = 5000\nconnect = [\"mac\", \"nas\"]\n";

const COUNT_KEYS: [&str; 3] = [
    "machines_in_island",
    "machines_in_rows",
    "machines_in_totals",
];

#[derive(Default)]
struct FakeSync {
    status: RefCell<Option<HubStatus>>,
    applied: RefCell<Vec<SyncSettings>>,
    recounts: Cell<usize>,
    wished: RefCell<Vec<(String, MachineIcon)>>,
    wanted_icon: Cell<Option<MachineIcon>>,
    share: sharing::FakeShare,
}

impl MachinesControl for FakeSync {
    fn apply(&self, sync: &SyncSettings) {
        self.applied.borrow_mut().push(sync.clone());
    }

    fn status(&self) -> Option<HubStatus> {
        self.status.borrow().clone()
    }

    fn recount(&self) {
        self.recounts.set(self.recounts.get() + 1);
    }

    fn want_icon(&self, host: &str, icon: MachineIcon) {
        self.wished.borrow_mut().push((host.to_string(), icon));
    }

    fn take_wanted_icon(&self) -> Option<MachineIcon> {
        self.wanted_icon.take()
    }
}

struct Rig {
    window: AppWindow,
    panel: Rc<SettingsPanel>,
    sync: Rc<FakeSync>,
    events: mpsc::Receiver<DataEvent>,
    path: PathBuf,
    _scratch: Scratch,
}

impl Rig {
    fn new(name: &str, file_text: &str) -> Rig {
        Rig::with_status(name, file_text, None)
    }

    fn with_status(name: &str, file_text: &str, status: Option<HubStatus>) -> Rig {
        magic_island_ui_kit::test_platform::install();
        let scratch = Scratch::new(name);
        let path = scratch.file(file_text);
        let loaded = magic_island_store::load_settings(Some(&path));
        let sync = Rc::new(FakeSync::default());
        *sync.status.borrow_mut() = status;
        let (events, received) = mpsc::channel();
        let panel = panel_with_machines(
            started_parts(),
            Rc::new(RefCell::new(loaded.settings)),
            Some(path.clone()),
            events,
            Arc::new(Mutex::new(None)),
            sync.clone(),
        );
        let window = AppWindow::new().expect("settings window on the software platform");
        window.show().unwrap();
        window.set_page(Page::Labs);
        panel.attach(&window);
        panel.watch_machines(true);
        advance_time(SECOND);
        render_last_window(SIZE.0, SIZE.1);
        Rig {
            window,
            panel,
            sync,
            events: received,
            path,
            _scratch: scratch,
        }
    }

    fn state(&self) -> SettingsState<'_> {
        state(&self.window)
    }

    fn view(&self) -> SyncView {
        self.state().get_sync()
    }

    fn machines(&self) -> Vec<(String, String, MachineTone)> {
        self.state()
            .get_machines()
            .iter()
            .map(|row| (row.title.to_string(), row.state.to_string(), row.tone))
            .collect()
    }

    fn hosts(&self) -> Vec<String> {
        let rows = self.state().get_machines();
        rows.iter().map(|row| row.host.to_string()).collect()
    }

    fn stored(&self) -> SyncSettings {
        magic_island_store::load_settings(Some(&self.path))
            .settings
            .sync
    }

    fn status_line(&self) -> (String, bool) {
        let state = self.state();
        (state.get_status().to_string(), state.get_status_ok())
    }

    fn click(&self, x: f32, y: f32) {
        click(&self.window, x, y);
        advance_time(SECOND);
        render_last_window(SIZE.0, SIZE.1);
    }

    fn click_until(&self, what: &str, x: f32, happened: impl Fn() -> bool) -> f32 {
        find_row_y(PAGE_Y.0, PAGE_Y.1, |y| {
            self.click(x, y);
            happened()
        })
        .unwrap_or_else(|| panic!("no click reached {what}"))
    }

    fn type_text(&self, text: &str) {
        for letter in text.chars() {
            self.press(letter.into());
        }
    }

    fn press(&self, text: SharedString) {
        let window = self.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        advance_time(Duration::from_millis(1));
    }

    fn field_y(&self, what: &str, typed: impl Fn() -> bool) -> f32 {
        self.click_until(what, FIELD_X, || {
            self.press('x'.into());
            typed()
        })
    }
}

fn linked(host: &str, link: LinkStatus) -> MachineStatus {
    MachineStatus {
        host: host.to_string(),
        link,
    }
}

fn mac_connected_nas_failed() -> Option<HubStatus> {
    Some(HubStatus {
        machines: vec![
            linked(
                "mac",
                LinkStatus::Connected {
                    name: "MacBook".to_string(),
                    icon: MachineIcon::Laptop,
                    takes_icon: true,
                    last_change: None,
                },
            ),
            linked(
                "nas",
                LinkStatus::Failed {
                    reason: "no route".to_string(),
                },
            ),
        ],
        listener: ListenerStatus::Off,
    })
}

fn saved() -> (String, bool) {
    ("✓ Saved".to_string(), true)
}

fn refused(text: &str) -> (String, bool) {
    (text.to_string(), false)
}

#[test]
fn every_change_is_saved_and_applied_at_once() {
    type Change = fn(&SettingsState);
    type Expected = fn(&mut SyncSettings);
    let rows: [(&str, Change, Expected); 5] = [
        (
            "off",
            |state| state.invoke_sync_toggled(false),
            |sync| sync.enabled = false,
        ),
        (
            "name",
            |state| state.invoke_machine_name_committed(" work-pc ".into()),
            |sync| sync.name = Some("work-pc".to_string()),
        ),
        (
            "add",
            |state| state.invoke_add_machine(" laptop ".into()),
            |sync| sync.connect.push("laptop".to_string()),
        ),
        (
            "remove",
            |state| state.invoke_machine_removed("mac".into()),
            |sync| sync.connect = vec!["nas".to_string()],
        ),
        (
            "incoming",
            |state| state.invoke_incoming_toggled(true),
            |sync| sync.accept = sync.connect.clone(),
        ),
    ];
    for (name, change, expect) in rows {
        let rig = Rig::new(&format!("machines-{name}"), TWO_MACHINES);
        let mut expected = rig.stored();
        expect(&mut expected);
        change(&rig.state());
        assert_eq!(rig.stored(), expected, "{name}");
        assert_eq!(*rig.sync.applied.borrow(), [expected.clone()], "{name}");
        assert_eq!(rig.status_line(), saved(), "{name}");
        assert_eq!(rig.view().enabled, expected.enabled, "{name}");
        assert_eq!(rig.view().incoming, expected.accepts_incoming(), "{name}");
        assert_eq!(rig.hosts(), expected.machines(), "{name}");
        let text = std::fs::read_to_string(&rig.path).unwrap();
        assert!(text.contains("zebra = 1"), "{text}");
    }
}

#[test]
fn a_change_that_changes_nothing_is_neither_saved_nor_applied() {
    let rig = Rig::new("machines-same", TWO_MACHINES);
    let state = rig.state();
    state.invoke_sync_toggled(true);
    state.invoke_machine_name_committed(" pc ".into());
    state.invoke_machine_removed("laptop".into());
    state.invoke_incoming_toggled(false);
    assert_eq!(rig.status_line(), (String::new(), true));
    for name in ["", "a/b"] {
        state.invoke_machine_name_committed(name.into());
        assert_eq!(rig.status_line(), refused("This name cannot be used"));
        assert_eq!(rig.view().name, "pc");
    }
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert_eq!(text, TWO_MACHINES);
    assert!(rig.sync.applied.borrow().is_empty());
}

#[test]
fn an_empty_name_that_was_never_set_is_no_error() {
    let rig = Rig::new("machines-unnamed", "zebra = 1\n");
    rig.state().invoke_machine_name_committed(" ".into());
    assert_eq!(rig.status_line(), (String::new(), true));
}

#[test]
fn a_change_that_cannot_be_saved_still_applies() {
    let rig = Rig::new("machines-unsaved", TWO_MACHINES);
    std::fs::write(&rig.path, "half = ").unwrap();
    rig.state().invoke_sync_toggled(false);
    let (status, ok) = rig.status_line();
    assert!(status.starts_with("Not saved: ") && !ok, "{status}");
    assert_eq!(rig.sync.applied.borrow().len(), 1);
    assert!(!rig.view().enabled);
}

#[test]
fn a_refused_machine_stays_in_its_field_and_an_added_one_leaves_it() {
    let rig = Rig::new("machines-add", TWO_MACHINES);
    let state = rig.state();
    for (text, status, left) in [
        ("  ", refused("Type a name"), "  "),
        ("a/b", refused("Not a machine name: a/b"), "a/b"),
        ("NAS", refused("NAS is already in the list"), "NAS"),
        ("laptop", saved(), ""),
    ] {
        state.set_new_machine(text.into());
        state.invoke_add_machine(text.into());
        assert_eq!(rig.status_line(), status);
        assert_eq!(state.get_new_machine(), left);
    }
    assert_eq!(rig.hosts(), ["mac", "nas", "laptop"]);
}

#[test]
fn the_rows_show_the_state_of_each_machine_only_while_sync_is_on() {
    use MachineTone::{Bad, Good, Quiet};
    let rig = Rig::with_status("machines-rows", TWO_MACHINES, mac_connected_nas_failed());
    let row = |title: &str, state: &str, tone| (title.to_string(), state.to_string(), tone);
    let failed = row("nas", "Cannot connect · no route", Bad);
    assert_eq!(
        rig.machines(),
        [row("MacBook", "Connected · mac", Good), failed]
    );
    *rig.sync.status.borrow_mut() = None;
    rig.state().invoke_sync_toggled(false);
    assert_eq!(
        rig.machines(),
        [row("mac", "", Quiet), row("nas", "", Quiet)]
    );
    assert_eq!(rig.view().name, "pc");
}

#[test]
fn a_new_state_appears_within_a_second_and_an_old_one_is_not_drawn_again() {
    let rig = Rig::with_status("machines-redraw", TWO_MACHINES, mac_connected_nas_failed());
    let rows_read = Rc::new(Cell::new(0));
    let counter = Rc::clone(&rows_read);
    let counted = slint::MapModel::new(rig.state().get_machines(), move |row| {
        counter.set(counter.get() + 1);
        row
    });
    rig.state().set_machines(ModelRc::new(counted));
    render_last_window(SIZE.0, SIZE.1);
    let drawn_after_a_second = || {
        rows_read.set(0);
        advance_time(SECOND);
        render_last_window(SIZE.0, SIZE.1);
        rows_read.get() > 0
    };
    assert!(!drawn_after_a_second());

    let shown = rig.machines();
    if let Some(status) = rig.sync.status.borrow_mut().as_mut() {
        status.machines[1].link = LinkStatus::Waiting;
    }
    assert!(drawn_after_a_second());
    assert_ne!(rig.machines(), shown);

    if let Some(status) = rig.sync.status.borrow_mut().as_mut() {
        status.machines[1].link = LinkStatus::Connected {
            name: "nas".to_string(),
            icon: MachineIcon::Server,
            takes_icon: true,
            last_change: Some(Instant::now()),
        };
    }
    rig.panel.watch_machines(false);
    assert!(!drawn_after_a_second());
}

#[test]
fn each_row_removes_its_own_machine_after_another_one_left() {
    let rig = Rig::with_status(
        "machines-remove-clicks",
        TWO_MACHINES,
        mac_connected_nas_failed(),
    );
    let failed = rig.machines().pop();
    rig.click_until("the first Remove", LINK_X, || rig.hosts() == ["nas"]);
    assert_eq!(rig.machines().pop(), failed);
    rig.click_until("the second Remove", LINK_X, || rig.hosts().is_empty());
    assert!(!rig.stored().is_on());
    assert_eq!(rig.stored().name.as_deref(), Some("pc"));
}

#[test]
fn the_switches_are_there_only_with_a_machine() {
    let rig = Rig::new("machines-switches", TWO_MACHINES);
    rig.click_until("the sync switch", SWITCH_X, || !rig.view().enabled);
    find_row_y(BELOW_TWO_ROWS_Y, PAGE_Y.1, |y| {
        rig.click(SWITCH_X, y);
        rig.view().incoming
    })
    .expect("the incoming switch is below the machines");
    assert_eq!(rig.stored().accept, ["mac", "nas"]);

    let flips: [fn(&mut SyncView); 2] = [
        |view| view.incoming = !view.incoming,
        |view| view.enabled = !view.enabled,
    ];
    let changes_with = |rig: &Rig, flip: fn(&mut SyncView)| {
        let before = render_last_window_to_buffer(SIZE.0, SIZE.1);
        let mut view = rig.view();
        flip(&mut view);
        rig.state().set_sync(view);
        advance_time(Duration::from_millis(500));
        before != render_last_window_to_buffer(SIZE.0, SIZE.1)
    };
    assert!(flips.iter().all(|flip| changes_with(&rig, *flip)));
    let alone = Rig::new("machines-alone", "zebra = 1\n");
    assert!(!flips.iter().any(|flip| changes_with(&alone, *flip)));
}

#[test]
fn the_choices_of_what_to_count_are_there_only_with_a_machine() {
    for (name, text, shown) in [
        ("machines-count", TWO_MACHINES, true),
        ("machines-count-none", "zebra = 1\n", false),
    ] {
        let rig = Rig::new(name, text);
        for key in COUNT_KEYS {
            let before = render_last_window_to_buffer(SIZE.0, SIZE.1);
            rig.state().invoke_choice_changed(key.into(), 0);
            rig.state().set_status("".into());
            advance_time(SECOND);
            let after = render_last_window_to_buffer(SIZE.0, SIZE.1);
            assert_eq!(before != after, shown, "{name} {key}");
        }
    }
}

#[test]
fn a_choice_of_what_to_count_counts_again_after_it_is_known() {
    for (index, key) in COUNT_KEYS.into_iter().enumerate() {
        let rig = Rig::new(&format!("machines-recount-{index}"), TWO_MACHINES);
        rig.state().invoke_choice_changed(key.into(), 0);
        assert_eq!(rig.sync.recounts.get(), 1, "{key}");
        assert_eq!(rig.panel.speed.choices().index_of(key), 0, "{key}");
        rig.state().invoke_choice_changed("time_mark".into(), 0);
        assert_eq!(rig.sync.recounts.get(), 1, "time_mark");
        assert!(rig.sync.applied.borrow().is_empty());
    }
}

#[test]
fn enter_and_the_add_link_add_the_typed_machine() {
    let rig = Rig::new("machines-type", "zebra = 1\n");
    let y = rig.field_y("the new machine field", || {
        !rig.state().get_new_machine().is_empty()
    });
    rig.type_text("1");
    rig.press(Key::Return.into());
    assert_eq!(rig.hosts(), ["x1"]);
    assert_eq!(rig.state().get_new_machine(), "");

    rig.type_text("y2");
    assert_eq!(rig.state().get_new_machine(), "y2");
    find_row_y(y + ONE_ROW_PX, PAGE_Y.1, |y| {
        rig.click(LINK_X, y);
        rig.hosts() == ["x1", "y2"]
    })
    .expect("the Add link adds");
}

#[test]
fn a_refused_name_stays_for_a_fix_after_enter_and_gives_way_to_the_old_one_after_that() {
    let rig = Rig::new("machines-name", "[sync]\nname = \"pc\"\n");
    let y = find_row_y(PAGE_Y.0, PAGE_Y.1, |y| {
        rig.click(FIELD_X, y);
        rig.press('/'.into());
        rig.press(Key::Return.into());
        rig.status_line() == refused("This name cannot be used")
    })
    .expect("the name field takes text");
    rig.press(Key::Backspace.into());
    rig.type_text("2");
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name.as_deref(), Some("pc2"));

    rig.press('/'.into());
    rig.press(Key::Return.into());
    rig.click(FIELD_X, y + 60.0);
    assert_eq!(rig.stored().name.as_deref(), Some("pc2"));
    rig.click(FIELD_X, y);
    rig.press(Key::End.into());
    rig.press(Key::Backspace.into());
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name.as_deref(), Some("pc"));
}
