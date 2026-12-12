use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use magic_island_settings::Settings;
use magic_island_update::UpdateChannel;
use magic_island_update::{
    CheckError, CheckPlan, CheckSchedule, FailureLog, Release, UpdateStatus, Version, fetch_newest,
    judge,
};
use slint::{ComponentHandle, SharedString, Timer, TimerMode};

use crate::platform;
use crate::{AppWindow, IslandTray, IslandWindow, UpdateState};

mod install;
#[cfg(test)]
mod tests;

use install::{Step, install_release};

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
    installable: bool,
    about: Vec<slint::Weak<AppWindow>>,
    tray: Option<slint::Weak<IslandTray>>,
    island: Option<slint::Weak<IslandWindow>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum InstallState {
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
struct CheckView {
    label: &'static str,
    enabled: bool,
    error: String,
}

#[derive(Debug, PartialEq, Eq)]
struct InstallView {
    label: String,
    enabled: bool,
    error: String,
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
                    installable: !cfg!(debug_assertions) && platform::install_supported(),
                    about: Vec::new(),
                    tray: None,
                    island: None,
                }),
            }),
        }
    }

    pub fn attach_tray(&self, tray: &IslandTray) {
        let mut state = lock_state(&self.shared);
        state.tray = Some(tray.as_weak());
        publish_tray(&state);
    }

    pub fn attach_island(&self, island: &IslandWindow) {
        let hub = self.clone();
        island.on_install_update(move || hub.start_install());
        let mut state = lock_state(&self.shared);
        state.island = Some(island.as_weak());
        publish_island(&state);
    }

    pub fn attach_about(&self, window: &AppWindow) {
        let hub = self.clone();
        window.on_open_release_notes(move || hub.open_release_notes());
        let hub = self.clone();
        window.on_install_update(move || hub.start_install());
        let hub = self.clone();
        window.on_check_update(move || hub.check_now());
        let mut state = lock_state(&self.shared);
        state.about.retain(|weak| weak.upgrade().is_some());
        state.about.push(window.as_weak());
        apply_about(window, &state);
    }

    fn open_release_notes(&self) {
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

    fn start_install(&self) {
        let release = {
            let mut state = lock_state(&self.shared);
            let Some(release) = state
                .status
                .as_ref()
                .and_then(UpdateStatus::offered)
                .cloned()
            else {
                return;
            };
            if !state.installable || matches!(state.install, InstallState::Working(_)) {
                return;
            }
            state.install = InstallState::Working(Step::Downloading);
            publish(&mut state);
            release
        };
        let worker = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("update-install".to_string())
            .spawn(move || {
                let outcome = install_release(&release, &|step| report_step(&worker, step));
                let _ = slint::invoke_from_event_loop(move || finish_install(&worker, outcome));
            });
        if let Err(error) = spawned {
            log_line!("update install cannot start: {error}");
            set_install(&self.shared, InstallState::Failed(error.to_string()));
        }
    }

    fn tick(&self, now: Instant, channel: UpdateChannel, plan: Option<CheckPlan>) {
        let due = {
            let mut state = lock_state(&self.shared);
            state.channel = channel;
            state.schedule.check_due(now, plan)
        };
        if due {
            self.check_now();
        }
    }

    fn check_now(&self) {
        {
            let mut state = lock_state(&self.shared);
            if state.checking {
                return;
            }
            state.checking = true;
            publish_about(&mut state);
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
            publish_about(&mut state);
        }
    }
}

pub fn start_ticks(hub: &UpdateHub, settings: Rc<RefCell<Settings>>) -> Timer {
    platform::discard_leftover_update();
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
    set_install(shared, InstallState::Working(step));
}

fn set_install(shared: &Shared, install: InstallState) {
    let mut state = lock_state(shared);
    state.install = install;
    publish(&mut state);
}

fn finish_install(shared: &Shared, outcome: Result<(), String>) {
    match outcome {
        Ok(()) => {
            if let Err(error) = slint::quit_event_loop() {
                log_line!("update cannot quit the app: {error}");
            }
        }
        Err(reason) => {
            log_line!("update install failed: {reason}");
            set_install(shared, InstallState::Failed(reason));
        }
    }
}

fn lock_state(shared: &Shared) -> MutexGuard<'_, HubState> {
    shared.state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn publish(state: &mut HubState) {
    publish_about(state);
    publish_tray(state);
    publish_island(state);
}

fn publish_island(state: &HubState) {
    let Some(island) = state.island.as_ref().and_then(slint::Weak::upgrade) else {
        return;
    };
    let view = update_view(state.status.as_ref());
    let Some(button) = island_button(&view, &state.install, state.installable) else {
        island.set_update_shown(false);
        return;
    };
    island.set_update_shown(true);
    island.set_update_label(SharedString::from(button.label));
    island.set_update_enabled(button.enabled);
}

fn publish_about(state: &mut HubState) {
    state.about.retain(|weak| weak.upgrade().is_some());
    for window in state.about.iter().filter_map(|weak| weak.upgrade()) {
        apply_about(&window, state);
    }
}

fn publish_tray(state: &HubState) {
    let Some(tray) = state.tray.as_ref().and_then(|weak| weak.upgrade()) else {
        return;
    };
    let view = update_view(state.status.as_ref());
    let (available, version) = match view {
        UpdateView::Available(version) => (true, version),
        UpdateView::Unknown | UpdateView::UpToDate => (false, String::new()),
    };
    tray.set_update_available(available);
    tray.set_update_version(SharedString::from(version));
}

fn apply_about(window: &AppWindow, state: &HubState) {
    apply_update(window, &update_view(state.status.as_ref()));
    let install = install_view(&state.install, state.installable);
    window.set_install_label(SharedString::from(install.label));
    window.set_install_enabled(install.enabled);
    window.set_install_error(SharedString::from(install.error));
    let check = check_view(state.checking, state.check_error.as_deref());
    window.set_check_label(SharedString::from(check.label));
    window.set_check_enabled(check.enabled);
    window.set_check_error(SharedString::from(check.error));
}

fn apply_update(window: &AppWindow, view: &UpdateView) {
    let (state, version) = match view {
        UpdateView::Unknown => (UpdateState::Unknown, String::new()),
        UpdateView::UpToDate => (UpdateState::UpToDate, String::new()),
        UpdateView::Available(version) => (UpdateState::Available, version.clone()),
    };
    window.set_update_state(state);
    window.set_update_version(SharedString::from(version));
}

fn current_version() -> Version {
    Version::parse(PACKAGE_VERSION).expect("the package version is X.Y.Z")
}
