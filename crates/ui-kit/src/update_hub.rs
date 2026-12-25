use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use magic_island_settings::Settings;
use magic_island_update::UpdateChannel;
use magic_island_update::{
    CheckError, CheckPlan, CheckSchedule, FailureLog, InstallError, Release, UpdateFailure,
    UpdateNote, UpdateProgress, UpdateStatus, UpdateStep, Version, fetch_newest, judge,
};
use slint::{Timer, TimerMode};

use crate::platform;

mod install;
#[cfg(test)]
mod tests;

use install::{FirstMinute, Installer, Wanted, failure_text};
pub use install::{SIGNATURE_FAILED, Step, finish_update};
pub use magic_island_update::supervisor_command;

const TICK_EVERY: Duration = Duration::from_secs(1);
const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
const INSTALL_LABEL: &str = "Install and restart";
const NOT_INSTALLABLE_LABEL: &str = "Install from a release build";
const CHECK_LABEL: &str = "Check for updates";
const CHECKING_LABEL: &str = "Checking…";

#[derive(Clone)]
pub struct UpdateHub {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<HubState>,
}

struct HubState {
    schedule: CheckSchedule,
    channel: UpdateChannel,
    status: Option<UpdateStatus>,
    failures: FailureLog,
    checking: bool,
    check_error: Option<String>,
    install: InstallState,
    progress: Option<UpdateProgress>,
    note: UpdateNote,
    first_minute: FirstMinute,
    installable: bool,
    listeners: Vec<Listener>,
}

type Listener = Box<dyn FnMut(&HubView) -> bool + Send>;

#[derive(Debug, PartialEq, Eq)]
pub struct HubView {
    pub update: UpdateView,
    pub install: InstallView,
    pub check: CheckView,
    pub island_button: Option<InstallView>,
    pub progress: Option<UpdateProgress>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallState {
    Idle,
    Working(Step),
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum UpdateView {
    Unknown,
    UpToDate,
    Available(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct CheckView {
    pub label: &'static str,
    pub enabled: bool,
    pub error: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InstallView {
    pub label: String,
    pub enabled: bool,
    pub error: String,
}

pub fn update_view(status: Option<&UpdateStatus>) -> UpdateView {
    match status {
        None => UpdateView::Unknown,
        Some(UpdateStatus::UpToDate) => UpdateView::UpToDate,
        Some(UpdateStatus::Available(release)) => {
            UpdateView::Available(release.version.to_string())
        }
    }
}

fn check_view(checking: bool, error: Option<&str>) -> CheckView {
    if checking {
        return CheckView {
            label: CHECKING_LABEL,
            enabled: false,
            error: String::new(),
        };
    }
    CheckView {
        label: CHECK_LABEL,
        enabled: true,
        error: error.map_or_else(String::new, |error| format!("Check failed: {error}")),
    }
}

fn install_view(install: &InstallState, installable: bool) -> InstallView {
    let (label, enabled) = match (install, installable) {
        (_, false) => (NOT_INSTALLABLE_LABEL, false),
        (InstallState::Idle | InstallState::Failed(_), true) => (INSTALL_LABEL, true),
        (InstallState::Working(step), true) => (step.label(), false),
    };
    InstallView {
        label: label.to_string(),
        enabled,
        error: install_error(install),
    }
}

fn island_button(
    view: &UpdateView,
    install: &InstallState,
    installable: bool,
) -> Option<InstallView> {
    let UpdateView::Available(version) = view else {
        return None;
    };
    let mut button = install_view(install, installable);
    if button.enabled {
        button.label = format!("Update {version}");
    }
    Some(button)
}

fn install_error(install: &InstallState) -> String {
    match install {
        InstallState::Failed(reason) => format!("Update failed: {reason}"),
        InstallState::Idle | InstallState::Working(_) => String::new(),
    }
}

impl Default for UpdateHub {
    fn default() -> UpdateHub {
        UpdateHub::new()
    }
}

impl UpdateHub {
    pub fn new() -> UpdateHub {
        UpdateHub {
            shared: Arc::new(Shared {
                state: Mutex::new(HubState {
                    schedule: CheckSchedule::default(),
                    channel: UpdateChannel::default(),
                    status: None,
                    failures: FailureLog::default(),
                    checking: false,
                    check_error: None,
                    install: InstallState::Idle,
                    progress: None,
                    note: UpdateNote::default(),
                    first_minute: FirstMinute::default(),
                    installable: !cfg!(debug_assertions) && platform::install_supported(),
                    listeners: Vec::new(),
                }),
            }),
        }
    }

    pub fn with_note(self, file: Option<PathBuf>) -> UpdateHub {
        let note = UpdateNote::in_file(file);
        let running = current_version();
        let mut state = lock_state(&self.shared);
        if let Some(told) = note.failure_at_start(running) {
            let reason = failure_text(told, running);
            log_line!("update failed: {reason}");
            state.install = InstallState::Failed(reason);
            state.progress = Some(told);
        }
        state.note = note;
        drop(state);
        self
    }

    pub fn newest(&self) -> Version {
        let running = current_version();
        lock_state(&self.shared)
            .status
            .as_ref()
            .and_then(UpdateStatus::offered)
            .map_or(running, |release| release.version.max(running))
    }

    pub fn can_install(&self) -> bool {
        lock_state(&self.shared).installable
    }

    pub fn quits_normally(&self) {
        let note = lock_state(&self.shared).note.clone();
        if let Err(error) = note.prove(current_version()) {
            log_line!("update: the note cannot be removed: {error}");
        }
    }

    pub fn subscribe(&self, mut show: impl FnMut(&HubView) -> bool + Send + 'static) {
        let mut state = lock_state(&self.shared);
        let view = hub_view(&state);
        state.listeners.retain_mut(|listener| listener(&view));
        if show(&view) {
            state.listeners.push(Box::new(show));
        }
    }

    pub fn open_release_notes(&self) {
        let url = lock_state(&self.shared)
            .status
            .as_ref()
            .and_then(UpdateStatus::offered)
            .map(|release| release.html_url.clone());
        let Some(url) = url else {
            return;
        };
        if let Err(error) = platform::open_url(&url) {
            log_line!("update: {error}");
        }
    }

    pub fn start_install(&self) {
        let offered = lock_state(&self.shared)
            .status
            .as_ref()
            .and_then(UpdateStatus::offered)
            .cloned();
        if let Some(release) = offered {
            self.install(Wanted::Offered(release));
        }
    }

    pub fn install_version(&self, version: Version) {
        if version > current_version() {
            self.install(Wanted::Tagged(version));
        }
    }

    fn install(&self, wanted: Wanted) {
        let note = {
            let mut state = lock_state(&self.shared);
            if !begins_install(&mut state, wanted.version()) {
                return;
            }
            publish(&mut state);
            state.note.clone()
        };
        let worker = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("update-install".to_string())
            .spawn(move || {
                let installer = Installer::of_this_system(note);
                let outcome = installer.install(wanted, &|step| report_step(&worker, step));
                let _ = slint::invoke_from_event_loop(move || finish_install(&worker, outcome));
            });
        if let Err(error) = spawned {
            log_line!("update install cannot start: {error}");
            let error = InstallError::new(UpdateFailure::Other, error.to_string());
            fail_install(&self.shared, error);
        }
    }

    fn tick(&self, now: Instant, channel: UpdateChannel, plan: Option<CheckPlan>) {
        let due = {
            let mut state = lock_state(&self.shared);
            state.channel = channel;
            settle(&mut state, now, &platform::discard_leftover_update);
            state.schedule.check_due(now, plan)
        };
        if due {
            self.check_now();
        }
    }

    pub fn check_now(&self) {
        {
            let mut state = lock_state(&self.shared);
            if state.checking {
                return;
            }
            state.checking = true;
            publish(&mut state);
        }
        self.start_fetch();
    }

    fn start_fetch(&self) {
        let shared = Arc::clone(&self.shared);
        let channel = lock_state(&self.shared).channel;
        let spawned = std::thread::Builder::new()
            .name("update-check".to_string())
            .spawn(move || {
                let outcome = fetch_newest(channel, platform::http_get);
                let _ = slint::invoke_from_event_loop(move || finish(&shared, outcome));
            });
        if let Err(error) = spawned {
            log_line!("update check cannot start: {error}");
            let mut state = lock_state(&self.shared);
            state.checking = false;
            state.check_error = Some(error.to_string());
            publish(&mut state);
        }
    }
}

pub fn start_ticks(hub: &UpdateHub, settings: Rc<RefCell<Settings>>) -> Timer {
    let timer = Timer::default();
    let hub = hub.clone();
    timer.start(TimerMode::Repeated, TICK_EVERY, move || {
        let (channel, plan) = {
            let settings = settings.borrow();
            (settings.update_channel, check_plan(&settings))
        };
        hub.tick(Instant::now(), channel, plan);
    });
    timer
}

fn check_plan(settings: &Settings) -> Option<CheckPlan> {
    let every = settings.check_updates.every()?;
    Some(CheckPlan {
        channel: settings.update_channel,
        every,
    })
}

fn finish(shared: &Shared, outcome: Result<Option<Release>, CheckError>) {
    let mut state = lock_state(shared);
    state.checking = false;
    match outcome {
        Ok(latest) => {
            state.status = Some(judge(current_version(), latest));
            state.check_error = None;
        }
        Err(error) => {
            if state.failures.is_new_kind(&error) {
                log_line!("update check failed: {error}");
            }
            state.check_error = Some(error.to_string());
        }
    }
    publish(&mut state);
}

fn report_step(shared: &Arc<Shared>, step: Step) {
    let shared = Arc::clone(shared);
    let _ = slint::invoke_from_event_loop(move || {
        let mut state = lock_state(&shared);
        set_step(&mut state, step);
        publish(&mut state);
    });
}

fn begins_install(state: &mut HubState, version: Version) -> bool {
    if !state.installable || matches!(state.install, InstallState::Working(_)) {
        return false;
    }
    state.progress = Some(UpdateProgress {
        version,
        step: UpdateStep::Downloading,
    });
    set_step(state, Step::Downloading);
    true
}

fn set_step(state: &mut HubState, step: Step) {
    state.install = InstallState::Working(step);
    if let Some(progress) = &mut state.progress {
        progress.step = step.told();
    }
}

fn settle(state: &mut HubState, now: Instant, discard_leftovers: &dyn Fn() -> bool) {
    if !matches!(state.install, InstallState::Working(_)) {
        state
            .first_minute
            .tick(now, &state.note, current_version(), discard_leftovers);
    }
}

fn fail_install(shared: &Shared, error: InstallError) {
    let mut state = lock_state(shared);
    state.install = InstallState::Failed(error.reason);
    if let Some(progress) = &mut state.progress {
        progress.step = UpdateStep::Failed(error.failure);
    }
    publish(&mut state);
}

fn finish_install(shared: &Shared, outcome: Result<(), InstallError>) {
    match outcome {
        Ok(()) => {
            if let Err(error) = slint::quit_event_loop() {
                log_line!("update cannot quit the app: {error}");
            }
        }
        Err(error) => {
            log_line!("update install failed: {}", error.reason);
            fail_install(shared, error);
        }
    }
}

fn lock_state(shared: &Shared) -> MutexGuard<'_, HubState> {
    shared.state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn publish(state: &mut HubState) {
    let view = hub_view(state);
    state.listeners.retain_mut(|show| show(&view));
}

fn hub_view(state: &HubState) -> HubView {
    let update = update_view(state.status.as_ref());
    let island_button = island_button(&update, &state.install, state.installable);
    HubView {
        update,
        install: install_view(&state.install, state.installable),
        check: check_view(state.checking, state.check_error.as_deref()),
        island_button,
        progress: state.progress,
    }
}

fn current_version() -> Version {
    Version::parse(PACKAGE_VERSION).expect("the package version is X.Y.Z")
}
