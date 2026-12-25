use super::*;
use magic_island_domain::period::Period;
use magic_island_protocol::MachineCopy;
use magic_island_settings::{MACHINES_LOOK, MachinesLook, SharedBook, SharedNews, SharedParts};

mod histories;
mod lasting;
mod live;
mod questions;
mod unfinished;

const BOTH: SharedParts = SharedParts::ALL;
const NOON: i64 = 1_000_000;
const PC: &str = "zebra = 1\n\
    font = \"Arial\"\n\
    island_size = \"150%\"\n\
    period = \"7d\"\n\
    [sync]\nname = \"pc\"\nconnect = [\"mac\"]\n\
    [prices.\"claude-opus-5-5\"]\ninput = 1.0\n";
const MAC: &str = "font = \"Courier\"\n\
    show_speed = true\n\
    [agents]\nlimits_off = [\"codex\"]\n\
    [prices.\"claude-opus-5-5\"]\ninput = 2.0\n\
    [prices.\"claude-haiku-5-5\"]\ninput = 3.0\n\
    [model_groups]\nmine = [\"claude-sonnet-5-5\"]\n";

#[derive(Default)]
pub(super) struct FakeShare {
    now: Cell<i64>,
    book: RefCell<SharedBook>,
    stores: Cell<usize>,
    told: RefCell<Vec<SharedNews>>,
    has_news: Cell<bool>,
    pub(super) copies: RefCell<Vec<MachineCopy>>,
    copies_read: Cell<usize>,
}

impl ShareControl for FakeSync {
    fn now(&self) -> i64 {
        self.share.now.get()
    }

    fn stored_book(&self) -> SharedBook {
        self.share.book.borrow().clone()
    }

    fn store_book(&self, book: &SharedBook) {
        *self.share.book.borrow_mut() = book.clone();
        self.share.stores.set(self.share.stores.get() + 1);
    }

    fn share(&self, news: SharedNews) {
        self.share.told.borrow_mut().push(news);
    }

    fn take_news(&self) -> bool {
        self.share.has_news.take()
    }

    fn copies(&self) -> Vec<MachineCopy> {
        self.share.copies_read.set(self.share.copies_read.get() + 1);
        self.share.copies.borrow().clone()
    }
}

fn mac(text: &str, parts: SharedParts, at: i64) -> MachineCopy {
    let settings = Settings::from_toml(text).unwrap();
    let mut book = SharedBook::default();
    book.observe(&settings, parts, at);
    MachineCopy {
        name: "mac".to_string(),
        prices: Some(PriceSettings {
            prices: settings.prices,
            groups: settings.model_groups,
        }),
        differing_prices: 0,
        shared: SharedNews {
            parts,
            entries: book.entries(parts),
        },
    }
}

impl Rig {
    fn beside(name: &str, text: &str, copy: MachineCopy) -> Rig {
        let status = HubStatus {
            machines: vec![linked(
                "mac",
                LinkStatus::Connected {
                    name: "mac".to_string(),
                    icon: MachineIcon::Laptop,
                    takes_icon: true,
                    takes_name: false,
                    renaming_to: None,
                    last_change: None,
                },
            )],
            listener: ListenerStatus::Off,
        };
        let rig = Rig::with_status(&format!("sharing-{name}"), text, Some(status));
        rig.sync.share.now.set(NOON);
        rig.arrives(copy);
        rig
    }

    fn arrives(&self, copy: MachineCopy) {
        self.all_arrive(vec![copy]);
    }

    fn all_arrive(&self, mut copies: Vec<MachineCopy>) {
        let own = self.panel.price_settings();
        for copy in &mut copies {
            let theirs = copy.prices.as_ref();
            copy.differing_prices = theirs.map_or(0, |theirs| own.count_differences(theirs));
        }
        *self.sync.share.copies.borrow_mut() = copies;
        self.sync.share.has_news.set(true);
        self.panel.keep_shared();
        advance_time(SECOND);
    }

    fn open_with_removable_models(&self) {
        *self.panel.latest.lock().unwrap() = Some(snapshot_with(&[]));
        self.panel.open();
    }

    fn settings(&self) -> Settings {
        let on_disk = magic_island_store::load_settings(Some(&self.path)).settings;
        assert_eq!(*self.panel.settings.borrow(), on_disk);
        on_disk
    }

    fn question(&self) -> (String, String, Vec<String>) {
        let question = self.state().get_share_question();
        let options = question.options.iter().map(|option| option.to_string());
        (
            question.title.to_string(),
            question.note.to_string(),
            options.collect(),
        )
    }

    fn asks(&self) -> bool {
        !self.question().2.is_empty()
    }

    fn told(&self) -> Vec<SharedNews> {
        self.sync.share.told.take()
    }

    fn told_keys(&self) -> Vec<Vec<String>> {
        let told = self.told().into_iter();
        told.map(|news| news.entries.into_keys().collect())
            .collect()
    }
}

fn shares(text: &str, switches: &str) -> String {
    text.replace("[sync]\n", &format!("[sync]\n{switches}\n"))
}

fn models(settings: &Settings) -> Vec<&str> {
    settings.prices.keys().map(String::as_str).collect()
}

fn price(settings: &Settings, model: &str) -> Option<f64> {
    match settings.prices.get(model)? {
        PriceOverride::Custom { price, .. } => Some(price.input),
        PriceOverride::Linked { .. } => None,
    }
}

#[test]
fn nothing_is_told_or_stored_while_both_switches_are_off() {
    let rig = Rig::beside("off", PC, mac(MAC, BOTH, NOON + 9));
    rig.state().invoke_choice_changed(PERIOD.key.into(), 0);
    rig.panel.keep_shared();
    assert_eq!(rig.told(), []);
    assert_eq!(rig.sync.share.stores.get(), 0);
    assert_eq!(rig.settings().period, Period::Today);
    assert!(!rig.settings().show_speed);
}

#[test]
fn a_switch_without_a_difference_turns_on_at_once_and_tells_its_part() {
    for (name, parts, key) in [
        ("on-settings", SharedParts::SETTINGS, "period"),
        ("on-prices", SharedParts::PRICES, "prices/claude-opus-5-5"),
    ] {
        let rig = Rig::beside(name, PC, mac(PC, SharedParts::default(), NOON));
        let state = rig.state();
        if parts.settings {
            state.invoke_share_settings_toggled(true);
        } else {
            state.invoke_share_prices_toggled(true);
        }
        assert!(!rig.asks(), "{name}");
        assert_eq!(rig.view().share_settings, parts.settings, "{name}");
        assert_eq!(rig.view().share_prices, parts.prices, "{name}");
        assert_eq!(rig.settings().sync.share_settings, parts.settings);
        let told = rig.told();
        assert_eq!(told.len(), 1, "{name}");
        assert_eq!(told[0].parts, parts, "{name}");
        assert_eq!(told[0].entries.keys().collect::<Vec<_>>(), [key]);
        assert_eq!(rig.sync.share.stores.get(), 1, "{name}");
    }
}

#[test]
fn an_edit_is_told_once_and_a_quiet_second_tells_nothing() {
    let text = shares(PC, "share_settings = true");
    let rig = Rig::beside("edit", &text, mac("", BOTH, NOON));
    assert_eq!(rig.told_keys(), [["period"]]);
    let read = rig.sync.share.copies_read.get();
    rig.panel.keep_shared();
    assert_eq!(rig.told(), []);
    assert_eq!(rig.sync.share.copies_read.get(), read);

    rig.state().invoke_choice_changed(PERIOD.key.into(), 0);
    rig.panel.keep_shared();
    rig.panel.keep_shared();
    assert_eq!(rig.told_keys(), [["period"]]);
    assert_eq!(rig.sync.share.stores.get(), 2);

    rig.state().invoke_share_settings_toggled(false);
    assert_eq!(rig.told(), [SharedNews::default()]);
}

#[test]
fn a_newer_edit_of_another_machine_is_shown_and_saved_at_once() {
    let text = shares(PC, "share_settings = true\nshare_prices = true");
    let rig = Rig::beside("arrives", &text, mac("", BOTH, NOON));
    rig.events.try_iter().count();
    let place = rig.settings().position;
    let theirs = format!("machines_look = \"icons\"\nperiod = \"today\"\n{MAC}");

    let mut copy = mac("period = \"30d\"\n", BOTH, NOON + 5);
    let mut book = SharedBook::default();
    book.merge(&copy.shared.entries, BOTH);
    book.observe(&Settings::from_toml(&theirs).unwrap(), BOTH, NOON + 9);
    copy.shared.entries = book.entries(BOTH);
    rig.arrives(copy);

    let settings = rig.settings();
    assert_eq!(settings.period, Period::Today);
    assert!(settings.show_speed);
    assert_eq!(settings.machines_look, MachinesLook::Icons);
    assert_eq!(price(&settings, "claude-opus-5-5"), Some(2.0));
    assert_eq!(price(&settings, "claude-haiku-5-5"), Some(3.0));
    assert_eq!(settings.model_groups.keys().collect::<Vec<_>>(), ["mine"]);
    assert_eq!(settings.font.as_deref(), Some("Arial"));
    assert_eq!(settings.island_size, IslandSize::of_word("150%"));
    assert_eq!(settings.position, place);
    assert_eq!(settings.sync.name.as_deref(), Some("pc"));
    let text = std::fs::read_to_string(&rig.path).unwrap();
    assert!(text.contains("zebra = 1"), "{text}");

    let speed = &rig.panel.speed;
    assert!(speed.shown());
    assert_eq!(speed.choices().get(&PERIOD), Period::Today);
    assert_eq!(speed.choices().get(&MACHINES_LOOK), MachinesLook::Icons);
    assert!(!speed.limits_shown(magic_island_domain::session::Provider::Codex));
    assert_eq!(rig.state().get_show_speed(), 1);
    let choices = rig.state().get_choices();
    let shown = choices.iter().find(|view| view.key == PERIOD.key).unwrap();
    assert_eq!(shown.selected, i32::from(Period::Today.index()));
    let events: Vec<DataEvent> = rig.events.try_iter().collect();
    let prices = DataEvent::Prices(rig.panel.price_settings());
    assert!(events.contains(&prices), "{events:?}");
    assert!(events.contains(&DataEvent::ViewChanged), "{events:?}");
}

#[test]
fn an_older_edit_of_another_machine_changes_nothing_here() {
    let text = shares(PC, "share_settings = true\nshare_prices = true");
    let rig = Rig::beside("older", &text, mac("", BOTH, NOON));
    rig.events.try_iter().count();
    let before = rig.settings();
    rig.arrives(mac(
        "period = \"30d\"\n[prices.\"claude-opus-5-5\"]\ninput = 9.0\n",
        BOTH,
        NOON - 1,
    ));
    assert_eq!(rig.settings(), before);
    assert_eq!(rig.events.try_iter().count(), 0);
}

#[test]
fn a_price_being_typed_is_saved_before_the_others_arrive() {
    let text = shares(PC, "share_prices = true");
    let rig = Rig::beside("typing", &text, mac("", BOTH, NOON));
    rig.panel.open();
    let row = row_of(&rig.panel, "claude-opus-5-5");
    rig.state().invoke_field_edited(row as i32, 0, "7".into());
    rig.sync.share.now.set(NOON + 20);

    *rig.sync.share.copies.borrow_mut() = vec![mac(MAC, BOTH, NOON + 10)];
    rig.sync.share.has_news.set(true);
    rig.panel.keep_shared();
    assert_eq!(price(&rig.settings(), "claude-haiku-5-5"), None);
    advance_time(SECOND);
    rig.panel.keep_shared();

    assert_eq!(price(&rig.settings(), "claude-opus-5-5"), Some(7.0));
    assert_eq!(price(&rig.settings(), "claude-haiku-5-5"), Some(3.0));
}

#[test]
fn settings_that_cannot_be_saved_are_not_taken_and_are_tried_again() {
    let text = shares(PC, "share_settings = true");
    let rig = Rig::beside("unsaved", &text, mac("", BOTH, NOON));
    std::fs::write(&rig.path, "half = ").unwrap();

    rig.arrives(mac("period = \"30d\"\n", BOTH, NOON + 9));

    let (status, ok) = rig.status_line();
    assert!(status.starts_with("Not saved: ") && !ok, "{status}");
    assert_eq!(rig.panel.settings.borrow().period, Period::Days7);
    let known = rig.sync.share.book.borrow().entries(BOTH);
    assert_eq!(known["period"].at, NOON);

    std::fs::write(&rig.path, &text).unwrap();
    rig.panel.keep_shared();
    assert_eq!(rig.settings().period, Period::Days30);
}

#[test]
fn a_row_says_how_many_prices_differ_and_what_is_not_shared_there() {
    let on = shares(PC, "share_settings = true\nshare_prices = true");
    for (name, text, theirs, parts, state, link) in [
        ("row-same", PC, PC, BOTH, "Connected", false),
        (
            "row-three",
            PC,
            MAC,
            BOTH,
            "Connected · 3 prices differ",
            true,
        ),
        (
            "row-one",
            PC,
            "[prices.\"claude-opus-5-5\"]\ninput = 5.0\n",
            SharedParts::default(),
            "Connected · 1 price differs",
            true,
        ),
        (
            "row-off-there",
            on.as_str(),
            PC,
            SharedParts::default(),
            "Connected · settings and prices are not synced there",
            false,
        ),
        (
            "row-prices-off-there",
            on.as_str(),
            PC,
            SharedParts::SETTINGS,
            "Connected · prices are not synced there",
            false,
        ),
    ] {
        let rig = Rig::beside(name, text, mac(theirs, parts, NOON - 1));
        let row = rig.state().get_machines().row_data(0).unwrap();
        assert_eq!(row.state, state, "{name}");
        assert_eq!(row.prices_differ, link, "{name}");
    }
}
