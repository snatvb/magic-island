use super::*;
use crate::settings_window::SettingsPanelParams;
use magic_island_settings::{GrokName, HiddenLimits, LimitPalette};
use magic_island_ui_kit::island_control::IslandControl;
use magic_island_ui_kit::palette;

const PC_ON: &str =
    "[sync]\nname = \"pc\"\nconnect = [\"mac\"]\nshare_settings = true\nshare_prices = true\n";
const CHANGED: &str = "period = \"30d\"\nshow_speed = true\ngrok_name = \"cursor\"\n\
    ring_style = \"custom\"\noverrun_color = \"#112233\"\nlimits_from = \"codex\"\n\
    limit_ring = \"week\"\nshare_rings = \"off\"\nshare_window = \"week\"\ntime_mark = \"on\"\n\
    machines_look = \"icons\"\nmachines_in_rows = \"this_machine\"\nisland_speed_window = \"5s\"\n\
    update_channel = \"prerelease\"\ncheck_updates = \"off\"\n\
    [limit_colors]\non_pace = \"#445566\"\n[limit_alerts]\nweek = [10]\nmonth = [55]\n\
    [agents]\nsessions_off = [\"claude\"]\n[panel_limits]\nhidden_windows = [\"claude:7d:opus\"]\n\
    [prices.b]\ninput = 5.0\n[model_groups]\nmine = [\"claude-sonnet-5-5\"]\n";
const WHOLE_PAGE: (u32, u32) = (720, 2400);

#[derive(Default)]
struct SeenIsland {
    hidden: RefCell<HiddenLimits>,
    palette: RefCell<Option<LimitPalette>>,
    grok_name: Cell<GrokName>,
    pills: Cell<usize>,
    rings: Cell<usize>,
}

impl IslandControl for SeenIsland {
    fn set_font_family(&self, _family: SharedString) {}

    fn font_family(&self) -> Option<SharedString> {
        None
    }

    fn apply_size(&self, _settings: &Settings) {
        panic!("the size belongs to the machine");
    }

    fn place(&self, _position: &Position) {
        panic!("the place belongs to the machine");
    }

    fn set_hidden_limits(&self, hidden: HiddenLimits) {
        *self.hidden.borrow_mut() = hidden;
    }

    fn redraw_collapsed(&self) {
        self.pills.set(self.pills.get() + 1);
    }

    fn redraw_rings(&self) {
        self.rings.set(self.rings.get() + 1);
    }

    fn apply_palette(&self, palette: &LimitPalette) {
        *self.palette.borrow_mut() = Some(*palette);
    }

    fn apply_grok_name(&self, grok_name: GrokName) {
        self.grok_name.set(grok_name);
    }
}

#[test]
fn every_page_looks_as_if_the_window_was_opened_with_the_new_settings() {
    let live = Rig::beside("live", PC_ON, mac("", BOTH, NOON));
    live.panel.open();
    live.arrives(mac(CHANGED, BOTH, NOON + 9));
    let text = std::fs::read_to_string(&live.path).unwrap();
    let pages = [Page::Settings, Page::Prices, Page::Appearance, Page::Labs];
    let shown = |rig: &Rig, page: Page| {
        rig.panel.set_status("", true);
        rig.window.set_page(page);
        advance_time(SECOND);
        render_last_window_to_buffer(WHOLE_PAGE.0, WHOLE_PAGE.1)
    };
    let live_pages = pages.map(|page| shown(&live, page));

    let opened = Rig::beside("live-opened", &text, mac("", BOTH, NOON));
    opened.panel.open();
    let opened_pages = pages.map(|page| shown(&opened, page));
    let untouched = Rig::beside("live-untouched", PC_ON, mac("", BOTH, NOON));
    untouched.panel.open();
    for ((page, live_page), opened_page) in pages.into_iter().zip(live_pages).zip(opened_pages) {
        assert!(live_page == opened_page, "{page:?} is out of date");
        assert!(
            live_page != shown(&untouched, page),
            "{page:?} shows nothing"
        );
    }
}

#[test]
fn the_island_and_the_limits_follow_at_once() {
    magic_island_ui_kit::test_platform::install();
    let scratch = Scratch::new("sharing-island");
    let path = scratch.file(&format!("{PC_ON}[agents]\nlimits_off = [\"codex\"]\n"));
    let loaded = magic_island_store::load_settings(Some(&path)).settings;
    let island = Rc::new(SeenIsland::default());
    let sync = Rc::new(FakeSync::default());
    let (events, _received) = mpsc::channel();
    let panel = SettingsPanel::new(SettingsPanelParams {
        island: island.clone(),
        settings: Rc::new(RefCell::new(loaded)),
        settings_file: Some(path.clone()),
        data_events: events,
        latest: Arc::new(Mutex::new(None)),
        speed: SpeedWindowSwitches::default(),
        table: test_prices(),
        machines: sync.clone(),
    });
    let (wake, woken) = mpsc::channel();
    panel.attach_wake(wake);
    panel.keep_shared();
    assert_eq!((island.pills.get(), island.rings.get()), (0, 0));

    let limits_on = "[agents]\nsessions_off = [\"claude\"]\n";
    let theirs = CHANGED.replace("[agents]\nsessions_off = [\"claude\"]\n", limits_on);
    *sync.share.copies.borrow_mut() = vec![mac(&theirs, BOTH, NOON + 9)];
    sync.share.has_news.set(true);
    panel.keep_shared();

    let settings = magic_island_store::load_settings(Some(&path)).settings;
    assert_eq!(*island.hidden.borrow(), settings.panel_limits);
    assert!(!settings.panel_limits.is_empty());
    let expected = palette::for_settings(&settings);
    assert_eq!(*island.palette.borrow(), Some(expected));
    assert_eq!(island.grok_name.get(), settings.grok_name);
    assert!(island.pills.get() > 0 && island.rings.get() > 0);
    assert_eq!(sync.recounts.get(), 1);
    assert_eq!(
        woken.try_iter().count(),
        1,
        "the limits of codex are asked for"
    );
}
