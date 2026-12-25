use std::cell::RefCell;
use std::mem;
use std::rc::Rc;
use std::time::Duration;

use magic_island_domain::period::UsagePeriod;
use magic_island_island::usage::{UsageParts, UsageReport, added_up};
use magic_island_protocol::{HubStatus, LinkStatus, MachineStatus};
use magic_island_settings::{MachineIcon, Settings, is_same_machine};
use slint::{SharedString, Timer, TimerMode};

use super::{
    AppWindow, Redraw, UsageHandle, UsagePanel, model, period_index, requested_period, state,
};
use crate::app_window::Page;

const LOOK_EVERY: Duration = Duration::from_secs(1);
const LOOKS_BETWEEN_QUESTIONS: u32 = 10;
const MOST_SEGMENTS: usize = 3;
const LONGEST_SEGMENT_CHARS: usize = 12;

pub trait MachinesLink {
    fn status(&self) -> Option<HubStatus>;
    fn ask_usage(&self, period: UsagePeriod);
}

#[derive(Clone, Default)]
pub(super) struct Machine {
    pub(super) name: String,
    pub(super) icon: MachineIcon,
}

struct OtherMachine {
    host: String,
    machine: Machine,
    connected: bool,
    usage: Option<UsageParts>,
}

impl OtherMachine {
    fn told(status: MachineStatus, before: Option<OtherMachine>) -> OtherMachine {
        let host = status.host;
        let (known, usage) = match before {
            Some(before) => (before.machine, before.usage),
            None => (named(&host, MachineIcon::default()), None),
        };
        let (machine, connected) = match status.link {
            LinkStatus::Connected { name, icon, .. } => (named(&name, icon), true),
            LinkStatus::Waiting | LinkStatus::Failed { .. } => (known, false),
        };
        OtherMachine {
            host,
            machine,
            connected,
            usage,
        }
    }

    fn is_known(&self) -> bool {
        self.connected || self.usage.is_some()
    }

    fn is_answer_awaited(&self) -> bool {
        self.connected && self.usage.as_ref().is_none_or(|usage| !usage.complete)
    }
}

struct ToldHost {
    place: usize,
    was_known: bool,
    has_joined: bool,
    other: OtherMachine,
}

fn one_host_per_machine(mut hosts: Vec<ToldHost>) -> Vec<ToldHost> {
    hosts.sort_by_key(|host| (!host.other.connected, !host.was_known));
    let mut kept: Vec<ToldHost> = Vec::with_capacity(hosts.len());
    for host in hosts {
        let name = &host.other.machine.name;
        let twin = kept
            .iter_mut()
            .find(|kept| is_same_machine(&kept.other.machine.name, name));
        match twin {
            Some(twin) => twin.other.usage = twin.other.usage.take().or(host.other.usage),
            None => kept.push(host),
        }
    }
    kept.sort_by_key(|host| host.place);
    kept
}

#[derive(Clone, Default)]
enum Choice {
    #[default]
    All,
    Own,
    Other {
        host: String,
    },
}

pub(super) enum ChosenMachine<'a> {
    All,
    Own,
    Other(&'a str),
}

pub(super) enum Shown {
    Loading,
    Report(Box<UsageReport>),
    NotAnswered(String),
}

pub(super) struct MachineShare<'a> {
    pub(super) machine: &'a Machine,
    pub(super) usd: f64,
    pub(super) processed_tokens: u64,
}

#[derive(PartialEq)]
struct Outline {
    options: Vec<String>,
    index: usize,
    without: String,
    unanswered: Option<String>,
}

#[derive(Default)]
pub(super) struct Machines {
    own: Machine,
    others: Vec<OtherMachine>,
    choice: Choice,
    answers_are_late: bool,
    looks_since_question: u32,
    is_unfolded: bool,
}

impl Machines {
    pub(super) fn has_others(&self) -> bool {
        !self.others.is_empty()
    }

    pub(super) fn own_icon(&self) -> MachineIcon {
        self.own.icon
    }

    pub(super) fn is_unfolded(&self) -> bool {
        self.is_unfolded
    }

    pub(super) fn toggle_fold(&mut self) {
        self.is_unfolded = !self.is_unfolded;
    }

    fn ask_anew(&mut self) {
        self.answers_are_late = false;
        self.looks_since_question = 0;
        for other in &mut self.others {
            other.usage = None;
        }
    }

    fn look(&mut self, own: Machine, status: Option<HubStatus>) -> bool {
        self.own = own;
        let chosen_name = self.chosen_other().map(|other| other.machine.name.clone());
        let mut before = mem::take(&mut self.others);
        let told = status.map(|status| status.machines).unwrap_or_default();
        let hosts = told.into_iter().enumerate().map(|(place, told)| {
            let same_host = before.iter().position(|other| other.host == told.host);
            let known = same_host.map(|index| before.swap_remove(index));
            let was_known = known.is_some();
            let was_connected = known.as_ref().is_some_and(|other| other.connected);
            let other = OtherMachine::told(told, known);
            ToldHost {
                place,
                was_known,
                has_joined: other.connected && !was_connected,
                other,
            }
        });
        let hosts = one_host_per_machine(hosts.collect());
        let someone_joined = hosts.iter().any(|host| host.has_joined);
        self.others = hosts.into_iter().map(|host| host.other).collect();
        if let Some(name) = chosen_name
            && self.chosen_other().is_none()
        {
            self.choose_named(&name);
        }
        someone_joined
    }

    fn choose_named(&mut self, name: &str) {
        self.choice = self.of_name(name).map_or(Choice::All, |other| {
            let host = other.host.clone();
            Choice::Other { host }
        });
    }

    fn is_time_to_ask(&mut self, someone_joined: bool) -> bool {
        self.looks_since_question += 1;
        let is_again = self.looks_since_question >= LOOKS_BETWEEN_QUESTIONS
            && self.others.iter().any(OtherMachine::is_answer_awaited);
        let is_time = someone_joined || is_again;
        if is_time {
            self.looks_since_question = 0;
        }
        is_time
    }

    fn answered(&mut self, name: &str, usage: UsageParts) -> bool {
        let Some(other) = self.of_name(name) else {
            return false;
        };
        other.usage = Some(usage);
        true
    }

    fn of_name(&mut self, name: &str) -> Option<&mut OtherMachine> {
        self.others
            .iter_mut()
            .find(|other| is_same_machine(&other.machine.name, name))
    }

    fn choose(&mut self, index: usize) {
        self.choice = match index {
            0 => Choice::All,
            1 => Choice::Own,
            _ => self.others.get(index - 2).map_or(Choice::All, |other| {
                let host = other.host.clone();
                Choice::Other { host }
            }),
        };
    }

    fn chosen_other(&self) -> Option<&OtherMachine> {
        let Choice::Other { host } = &self.choice else {
            return None;
        };
        self.others.iter().find(|other| other.host == *host)
    }

    pub(super) fn chosen(&self) -> ChosenMachine<'_> {
        match (&self.choice, self.chosen_other()) {
            (Choice::Own, _) => ChosenMachine::Own,
            (_, Some(other)) => ChosenMachine::Other(&other.machine.name),
            _ => ChosenMachine::All,
        }
    }

    fn is_silent(&self, other: &OtherMachine) -> bool {
        other.usage.is_none() && (self.answers_are_late || !other.connected)
    }

    pub(super) fn shown(&self, own: Option<&UsageReport>) -> Shown {
        let Some(own) = own else {
            return Shown::Loading;
        };
        let report = match (&self.choice, self.chosen_other()) {
            (Choice::Own, _) => own.clone(),
            (_, None) => self.together(own),
            (_, Some(other)) => match &other.usage {
                Some(usage) => added_up(own, &[usage]),
                None if self.is_silent(other) => {
                    return Shown::NotAnswered(other.machine.name.clone());
                }
                None => return Shown::Loading,
            },
        };
        Shown::Report(Box::new(report))
    }

    fn together(&self, own: &UsageReport) -> UsageReport {
        let answers: Vec<&UsageParts> = self.answers().map(|(_, usage)| usage).collect();
        if answers.is_empty() {
            return own.clone();
        }
        let own_parts = own.parts();
        let everyone: Vec<&UsageParts> = [&own_parts].into_iter().chain(answers).collect();
        UsageReport {
            ledger: own.ledger.clone(),
            ..added_up(own, &everyone)
        }
    }

    fn answers(&self) -> impl Iterator<Item = (&Machine, &UsageParts)> {
        self.others
            .iter()
            .filter_map(|other| Some((&other.machine, other.usage.as_ref()?)))
    }

    pub(super) fn shares(&self, own: Option<&UsageReport>) -> Vec<MachineShare<'_>> {
        let Some(own) = own.filter(|_| matches!(self.choice, Choice::All)) else {
            return Vec::new();
        };
        let mut shares = vec![share(&self.own, own)];
        shares.extend(
            self.answers()
                .map(|(machine, usage)| share(machine, &added_up(own, &[usage]))),
        );
        if shares.len() == 1 {
            shares.clear();
        }
        shares
    }

    fn outline(&self) -> Outline {
        let chosen = self.chosen_other();
        let is_needed = chosen.is_some() || self.others.iter().any(OtherMachine::is_known);
        let names = [&self.own]
            .into_iter()
            .chain(self.others.iter().map(|other| &other.machine))
            .map(|machine| machine.name.clone());
        let place = |host: &str| self.others.iter().position(|other| other.host == host);
        Outline {
            options: if is_needed {
                ["All".to_string()].into_iter().chain(names).collect()
            } else {
                Vec::new()
            },
            index: match &self.choice {
                Choice::All => 0,
                Choice::Own => 1,
                Choice::Other { host } => place(host).map_or(0, |place| place + 2),
            },
            without: if matches!(self.choice, Choice::All) {
                without_text(&self.silent_names())
            } else {
                String::new()
            },
            unanswered: chosen
                .filter(|other| self.is_silent(other))
                .map(|other| other.machine.name.clone()),
        }
    }

    fn silent_names(&self) -> Vec<&str> {
        self.others
            .iter()
            .filter(|other| self.is_silent(other))
            .map(|other| other.machine.name.as_str())
            .collect()
    }

    pub(super) fn show_picker(&self, window: &AppWindow) {
        let outline = self.outline();
        state(window).set_machine_index(i32::try_from(outline.index).unwrap_or_default());
        state(window).set_without(outline.without.into());
        let options: Vec<SharedString> = outline.options.iter().map(SharedString::from).collect();
        if !slint::Model::iter(&state(window).get_machines()).eq(options.iter().cloned()) {
            state(window).set_machines_fit(fits_in_segments(&outline.options));
            state(window).set_machines(model(options));
        }
    }
}

fn named(name: &str, icon: MachineIcon) -> Machine {
    Machine {
        name: name.to_string(),
        icon,
    }
}

fn share<'a>(machine: &'a Machine, report: &UsageReport) -> MachineShare<'a> {
    MachineShare {
        machine,
        usd: report.usd,
        processed_tokens: report.processed_tokens,
    }
}

fn without_text(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => format!("Without {one}"),
        [one, other] => format!("Without {one} and {other}"),
        many => format!("Without {} machines", many.len()),
    }
}

fn fits_in_segments(options: &[String]) -> bool {
    let is_short = |name: &String| name.chars().count() <= LONGEST_SEGMENT_CHARS;
    options.len() <= MOST_SEGMENTS && options.iter().all(is_short)
}

struct Sync {
    link: Rc<dyn MachinesLink>,
    settings: Rc<RefCell<Settings>>,
}

impl Sync {
    fn own_machine(&self) -> Machine {
        let sync = &self.settings.borrow().sync;
        named(sync.usable_name().unwrap_or_default(), sync.shown_icon())
    }
}

#[derive(Default)]
pub(super) struct Watch {
    sync: RefCell<Option<Sync>>,
    timer: Timer,
}

fn is_on_usage_page(window: &AppWindow) -> bool {
    slint::ComponentHandle::window(window).is_visible() && window.get_page() == Page::Usage
}

impl UsagePanel {
    pub fn attach_machines(&self, link: Rc<dyn MachinesLink>, settings: Rc<RefCell<Settings>>) {
        *self.watch.sync.borrow_mut() = Some(Sync { link, settings });
    }

    pub(super) fn ask_machines(&self, window: &AppWindow) {
        let sync = self.watch.sync.borrow();
        let Some(sync) = sync.as_ref() else {
            return;
        };
        let status = sync.link.status();
        let mut shared = self.handle.lock().unwrap();
        shared.machines.ask_anew();
        shared.machines.look(sync.own_machine(), status);
        shared.show_limits(window);
        shared.show(window, Redraw::Afresh);
        let others = &shared.machines.others;
        let someone_listens = others.iter().any(|other| other.connected);
        self.keep_looking(shared.machines.has_others());
        drop(shared);
        if someone_listens {
            sync.link.ask_usage(requested_period(window));
        }
    }

    fn keep_looking(&self, wanted: bool) {
        if !wanted {
            self.watch.timer.stop();
            return;
        }
        let me = self.me.clone();
        self.watch
            .timer
            .start(TimerMode::Repeated, LOOK_EVERY, move || {
                if let Some(panel) = me.upgrade() {
                    panel.look_again();
                }
            });
    }

    fn look_again(&self) {
        let sync = self.watch.sync.borrow();
        let window = self.window().filter(is_on_usage_page);
        let (Some(sync), Some(window)) = (sync.as_ref(), window) else {
            self.watch.timer.stop();
            return;
        };
        let status = sync.link.status();
        let mut shared = self.handle.lock().unwrap();
        let before = shared.machines.outline();
        shared.machines.answers_are_late = true;
        let someone_joined = shared.machines.look(sync.own_machine(), status);
        if shared.machines.outline() != before {
            shared.show_limits(&window);
            shared.show(&window, Redraw::InPlace);
        }
        let is_time_to_ask = shared.machines.is_time_to_ask(someone_joined);
        drop(shared);
        if is_time_to_ask {
            sync.link.ask_usage(requested_period(&window));
        }
    }

    pub(super) fn choose_machine(&self, window: &AppWindow, index: i32) {
        let mut shared = self.handle.lock().unwrap();
        shared
            .machines
            .choose(usize::try_from(index).unwrap_or_default());
        state(window).set_hovered(false);
        shared.show_limits(window);
        shared.show(window, Redraw::Afresh);
    }
}

pub fn deliver_of_machine(handle: &UsageHandle, machine: &str, usage: UsageParts) {
    let mut shared = handle.lock().unwrap();
    let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) else {
        return;
    };
    if period_index(usage.period) != state(&window).get_requested_period() {
        return;
    }
    if shared.machines.answered(machine, usage) {
        shared.show(&window, Redraw::InPlace);
    }
}
