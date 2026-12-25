use std::cell::RefCell;
use std::time::Duration;

use super::limits::push_limits_of_all;
use super::*;
use magic_island_domain::limits::LimitWindow;
use magic_island_island::usage::{ModelUsage, UsageParts};
use magic_island_island::{MachineLimits, OtherLimits};
use magic_island_protocol::{HubStatus, LinkStatus, ListenerStatus, MachineStatus};
use magic_island_settings::{MachineIcon, Settings, SyncSettings};
use magic_island_ui_kit::test_platform::advance_time;

mod asking;
mod by_machine;
mod choosing;
mod extremes;
mod harness;
mod hosts;
mod hover;
mod watching;

const SECOND: Duration = Duration::from_secs(1);

#[derive(Default)]
struct FakeLink {
    machines: RefCell<Option<Vec<MachineStatus>>>,
    asked: RefCell<Vec<UsagePeriod>>,
    looks: Cell<usize>,
}

impl MachinesLink for FakeLink {
    fn status(&self) -> Option<HubStatus> {
        self.looks.set(self.looks.get() + 1);
        self.machines.borrow().clone().map(|machines| HubStatus {
            machines,
            listener: ListenerStatus::Off,
        })
    }

    fn ask_usage(&self, period: UsagePeriod) {
        self.asked.borrow_mut().push(period);
    }
}

fn on(host: &str) -> MachineStatus {
    MachineStatus {
        host: host.to_string(),
        link: LinkStatus::Connected {
            name: host.to_string(),
            icon: MachineIcon::Laptop,
            takes_icon: true,
            takes_name: false,
            renaming_to: None,
            last_change: None,
        },
        build: None,
    }
}

fn off(host: &str) -> MachineStatus {
    MachineStatus {
        host: host.to_string(),
        link: LinkStatus::Waiting,
        build: None,
    }
}

fn named_settings() -> Rc<RefCell<Settings>> {
    Rc::new(RefCell::new(Settings {
        sync: SyncSettings {
            name: Some("work-pc".to_string()),
            icon: Some(MachineIcon::Briefcase),
            ..SyncSettings::default()
        },
        ..Settings::default()
    }))
}

struct Desk {
    window: AppWindow,
    panel: Rc<UsagePanel>,
    handle: UsageHandle,
    link: Rc<FakeLink>,
    events: mpsc::Receiver<DataEvent>,
}

impl Desk {
    fn closed(machines: Option<Vec<MachineStatus>>) -> Desk {
        let window = open_window();
        let handle = usage_handle();
        let panel = UsagePanel::new(handle.clone());
        panel.attach(&window);
        let link = Rc::new(FakeLink::default());
        *link.machines.borrow_mut() = machines;
        panel.attach_machines(link.clone(), named_settings());
        let (sender, events) = mpsc::channel();
        panel.attach_sender(sender);
        state(&window).set_period(period_index(UsagePeriod::Days7));
        Desk {
            window,
            panel,
            handle,
            link,
            events,
        }
    }

    fn waiting(machines: Vec<MachineStatus>) -> Desk {
        let desk = Desk::closed(Some(machines));
        desk.panel.open(&desk.window);
        desk
    }

    fn with_own(machines: Vec<MachineStatus>) -> Desk {
        let desk = Desk::waiting(machines);
        deliver(&desk.handle, report());
        desk
    }

    fn state(&self) -> UsageState<'_> {
        state(&self.window)
    }

    fn tell(&self, machines: Vec<MachineStatus>) {
        *self.link.machines.borrow_mut() = Some(machines);
    }

    fn answer(&self, machine: &str, usage: UsageParts) {
        deliver_of_machine(&self.handle, machine, usage);
    }

    fn asked(&self) -> Vec<UsagePeriod> {
        self.link.asked.take()
    }

    fn total(&self) -> String {
        self.state().get_total().to_string()
    }

    fn options(&self) -> Vec<String> {
        strings(&self.state().get_machines())
    }

    fn without(&self) -> String {
        self.state().get_without().to_string()
    }

    fn unanswered(&self) -> String {
        self.state().get_unanswered().to_string()
    }

    fn body_shown(&self) -> bool {
        !self.state().get_loading() && self.unanswered().is_empty()
    }

    fn machine_rows(&self) -> Vec<(String, String, String, String)> {
        let rows = self.state().get_machine_rows();
        rows.iter()
            .map(|row| {
                let texts = [row.name, row.machine_icon, row.amount, row.secondary];
                texts.map(String::from).into()
            })
            .collect()
    }

    fn agents(&self) -> Vec<String> {
        let agents = self.state().get_agents();
        agents.iter().map(|agent| agent.name.into()).collect()
    }

    fn limit_groups(&self) -> Vec<(String, String, usize)> {
        strip_groups(&self.window)
            .into_iter()
            .map(|group| {
                let limits = group.limits.row_count();
                (group.provider.into(), group.machine.into(), limits)
            })
            .collect()
    }

    fn breakdown_labels(&self) -> Vec<String> {
        let rows = self.state().get_breakdown();
        rows.iter().map(|row| row.leading.into()).collect()
    }

    fn breakdown_place(&self, label: &str) -> usize {
        let rows = self.state().get_breakdown();
        rows.iter().position(|row| row.leading == label).unwrap()
    }

    fn draw(&self) {
        for _ in 0..2 {
            magic_island_ui_kit::test_platform::render_last_window(SCREEN_WIDTH, SCREEN_HEIGHT);
            advance_time(Duration::from_millis(16));
        }
    }

    fn rest_on_row(&self, label: &str) {
        let index = self.breakdown_place(label);
        self.state().set_scroll_y(300.0);
        self.draw();
        let y = self.window.get_rows_top() + index as f32 * self.window.get_row_pitch() + 4.0;
        pointer_to(&self.window, (self.window.get_content_x() + 60.0, y));
        advance_time(Duration::from_millis(500));
        assert!(self.window.get_row_tip_shown(), "no card over {label}");
        assert_eq!(self.window.get_row_tip_row(), index as i32);
    }

    fn row_tip(&self) -> (String, String) {
        let state = self.state();
        (
            state.get_row_tip_label().into(),
            state.get_row_tip_amount().into(),
        )
    }
}

fn strings(model: &ModelRc<SharedString>) -> Vec<String> {
    model.iter().map(String::from).collect()
}

fn input_only(usd: f64) -> TypeSplit {
    TypeSplit {
        cost: CostByType {
            input: usd,
            ..CostByType::default()
        },
        tokens: TokenTotals {
            input: 1_000,
            ..TokenTotals::default()
        },
    }
}

fn usage_of(provider: Provider, label: &str, usd: f64, tokens: u64) -> UsageParts {
    let start = utc("2026-11-29T00:00:00Z");
    UsageParts {
        period: UsagePeriod::Days7,
        complete: true,
        points: vec![UsagePoint {
            start,
            start_local: start.naive_utc(),
            providers: Some(vec![ProviderUsage {
                split: input_only(usd),
                ..used(provider, usd, tokens)
            }]),
        }],
        models: vec![ModelUsage {
            label: label.to_string(),
            provider,
            usd,
            processed_tokens: tokens,
            split: input_only(usd),
        }],
        cache_savings_usd: 0.0,
    }
}

fn mac_usage() -> UsageParts {
    usage_of(Provider::Codex, "gpt", 1_402.627_5, 110_004_115)
}

fn small_usage(usd: f64) -> UsageParts {
    usage_of(Provider::Codex, "gpt", usd, 1)
}

fn choose_tab(desk: &Desk, tab: i32) {
    desk.state().invoke_tab_chosen(tab);
}

fn choose(desk: &Desk, index: i32) {
    desk.state().invoke_machine_chosen(index);
}

#[test]
fn opening_a_new_period_and_refresh_ask_this_machine_and_the_connected_ones() {
    let desk = Desk::closed(Some(vec![on("mac"), off("nas")]));
    let open = || desk.panel.open(&desk.window);
    let day = || desk.state().invoke_period_chosen(0);
    let refresh = || desk.state().invoke_refresh();
    let steps: [(&dyn Fn(), UsagePeriod); 3] = [
        (&open, UsagePeriod::Days7),
        (&day, UsagePeriod::Hours24),
        (&refresh, UsagePeriod::Hours24),
    ];
    for (step, period) in steps {
        step();
        assert_eq!(desk.asked(), [period]);
        let last = desk.events.try_iter().last();
        assert_eq!(last, Some(DataEvent::UsageRequested(period)));
    }
}

#[test]
fn with_sync_off_the_page_is_drawn_as_without_any_link() {
    let drawn = |linked: bool| {
        let window = open_window();
        let handle = usage_handle();
        let panel = UsagePanel::new(handle.clone());
        panel.attach(&window);
        if linked {
            panel.attach_machines(Rc::new(FakeLink::default()), named_settings());
        }
        push_limits(&handle, &limit_groups(), clock());
        state(&window).set_period(period_index(UsagePeriod::Days7));
        panel.open(&window);
        deliver(&handle, report());
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(SCREEN_WIDTH, 1_400)
    };
    assert!(drawn(true) == drawn(false));
}

#[test]
fn the_own_report_shows_at_once_and_the_others_are_added_as_they_come() {
    let desk = Desk::with_own(vec![on("mac"), on("nas")]);
    assert!(desk.body_shown());
    assert_eq!(desk.total(), "≥$5,610.51");
    assert_eq!(desk.machine_rows(), []);
    desk.state().set_scroll_y(120.0);

    desk.answer("mac", mac_usage());
    assert!(desk.body_shown());
    assert_eq!(desk.total(), "≥$7,013.14");
    assert_eq!(desk.state().get_scroll_y(), 120.0);
    desk.answer("NAS", small_usage(10.0));
    assert_eq!(desk.total(), "≥$7,023.14");
}

#[test]
fn an_agent_only_the_other_machine_has_is_everywhere_on_the_page() {
    let desk = Desk::with_own(vec![on("mac")]);
    assert_eq!(desk.agents(), ["Claude", "OpenCode"]);
    desk.answer("mac", mac_usage());
    assert_eq!(desk.agents(), ["Claude", "Codex", "OpenCode"]);
    let harnesses = strings(&desk.state().get_breakdown_harnesses());
    assert_eq!(harnesses, ["All", "Claude", "Codex", "OpenCode"]);
    assert_eq!(desk.state().get_layers().row_count(), 3);
    assert_eq!(desk.breakdown_place("gpt"), 1);
    desk.state().invoke_hovered_at(1.0);
    let tip: Vec<String> = desk
        .state()
        .get_tip_rows()
        .iter()
        .map(|row| row.name.into())
        .collect();
    assert_eq!(tip, ["Claude", "Codex", "OpenCode"]);
}

#[test]
fn nothing_shows_until_the_own_report_is_there() {
    let desk = Desk::waiting(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    assert!(desk.state().get_loading());
    deliver(&desk.handle, report());
    assert_eq!(desk.total(), "≥$7,013.14");
}

#[test]
fn a_report_of_another_period_or_of_an_unknown_machine_is_dropped() {
    let desk = Desk::with_own(vec![on("mac")]);
    let month = UsageParts {
        period: UsagePeriod::Days30,
        ..mac_usage()
    };
    desk.answer("mac", month);
    desk.answer("stranger", mac_usage());
    assert_eq!(desk.total(), "≥$5,610.51");
    assert_eq!(desk.machine_rows(), []);
}

#[test]
fn a_newer_report_of_a_machine_replaces_its_older_one() {
    let desk = Desk::waiting(vec![on("mac")]);
    desk.panel.refresh();
    desk.panel.refresh();
    for _ in 0..2 {
        deliver(&desk.handle, report());
        desk.answer("mac", small_usage(100.0));
    }
    assert_eq!(desk.total(), "≥$5,710.51");
    desk.answer("mac", small_usage(10.0));
    assert_eq!(desk.total(), "≥$5,620.51");
}

#[test]
fn shares_by_machine_are_of_money_or_of_tokens() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    let rows = |first: (&str, &str), second: (&str, &str)| {
        [("work-pc", "briefcase", first), ("mac", "laptop", second)].map(
            |(name, icon, (amount, secondary))| {
                [name, icon, amount, secondary].map(String::from).into()
            },
        )
    };
    assert_eq!(
        desk.machine_rows(),
        rows(
            ("$5,610.51", "80.0 % · 330M tokens"),
            ("$1,402.63", "20.0 % · 110M tokens")
        )
    );
    choose_tab(&desk, 1);
    assert_eq!(
        desk.machine_rows(),
        rows(
            ("330M", "75.0 % · $5,610.51"),
            ("110M", "25.0 % · $1,402.63")
        )
    );
}

#[test]
fn the_progress_of_older_days_here_stays_beside_the_sum() {
    let desk = Desk::waiting(vec![on("mac")]);
    let mut counting = report();
    counting.ledger.recounting = true;
    deliver(&desk.handle, counting);
    desk.answer("mac", mac_usage());
    let progress = || desk.state().get_status_text().to_string();
    assert_eq!(progress(), "Recounting older days…");
    choose(&desk, 2);
    assert_eq!(progress(), "");
}

fn told(machine: &str, provider: Provider, repeats: bool) -> OtherLimits {
    OtherLimits {
        machine: machine.to_string(),
        icon: MachineIcon::Laptop,
        limits: MachineLimits {
            provider,
            windows: vec![LimitWindow {
                kind: LimitKind::FiveHour,
                used_percent: 25.0,
                window_minutes: LimitKind::FiveHour.minutes(),
                resets_at: Some(clock() + chrono::TimeDelta::hours(1)),
            }],
        },
        repeats,
    }
}

#[test]
fn the_limits_are_of_the_chosen_machine_repeated_accounts_included() {
    let desk = Desk::with_own(vec![on("mac"), on("nas")]);
    let snapshot = IslandSnapshot {
        limit_groups: limit_groups(),
        own_machine: Some("work-pc".to_string()),
        other_limits: vec![
            told("mac", Provider::Claude, true),
            told("mac", Provider::Codex, false),
            told("nas", Provider::Codex, true),
        ],
        ..plain_snapshot()
    };
    push_limits_of_all(&desk.handle, &snapshot, clock());
    let group =
        |provider: &str, machine: &str, limits| (provider.to_string(), machine.to_string(), limits);
    let all = vec![group("claude", "", 3), group("codex", "mac", 1)];
    assert_eq!(desk.limit_groups(), all);
    for (index, expected) in [
        (1, vec![group("claude", "", 3)]),
        (2, vec![group("claude", "", 1), group("codex", "", 1)]),
        (3, vec![group("codex", "", 1)]),
        (0, all),
    ] {
        choose(&desk, index);
        assert_eq!(desk.limit_groups(), expected);
        push_limits_of_all(&desk.handle, &snapshot, clock());
        assert_eq!(desk.limit_groups(), expected);
    }
}

#[test]
fn one_agent_of_several_machines_stands_together_each_with_the_icon_of_its_machine() {
    let desk = Desk::with_own(vec![on("mac")]);
    let own_codex = LimitGroup::new(Provider::Codex, limit_groups()[0].bars.clone());
    let snapshot = IslandSnapshot {
        limit_groups: [limit_groups(), vec![own_codex]].concat(),
        own_machine: Some("work-pc".to_string()),
        other_limits: vec![OtherLimits {
            icon: MachineIcon::Cloud,
            ..told("mac", Provider::Claude, false)
        }],
        ..plain_snapshot()
    };
    push_limits_of_all(&desk.handle, &snapshot, clock());
    let shown: Vec<[SharedString; 3]> = strip_groups(&desk.window)
        .into_iter()
        .map(|group| [group.provider, group.machine, group.machine_icon])
        .collect();
    let expected = [
        ["claude", "work-pc", "briefcase"],
        ["claude", "mac", "cloud"],
        ["codex", "", ""],
    ];
    assert_eq!(shown, expected.map(|group| group.map(SharedString::from)));
}
