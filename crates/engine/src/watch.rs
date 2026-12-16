use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use chrono::TimeZone;
use notify::Watcher;

use magic_island_domain::agent::{ChangeFilter, ChangeKind, WatchSpec};
use magic_island_domain::session::Provider;
use magic_island_island::IslandSnapshot;
use magic_island_island::compare::CompareReport;
use magic_island_island::usage::UsageReport;

use super::*;

fn change_kind(kind: &notify::EventKind) -> ChangeKind {
    match kind {
        notify::EventKind::Any => ChangeKind::Any,
        notify::EventKind::Create(_) => ChangeKind::Create,
        notify::EventKind::Modify(_) => ChangeKind::Modify,
        _ => ChangeKind::Other,
    }
}

pub fn kept_paths(event: &notify::Event, filter: &ChangeFilter) -> Vec<PathBuf> {
    let kind = change_kind(&event.kind);
    event
        .paths
        .iter()
        .filter(|path| filter(kind, path.as_path()))
        .cloned()
        .collect()
}

pub(super) type AttachFn =
    fn(Provider, &WatchSpec, Sender<DataEvent>) -> Option<Box<dyn Watcher + Send>>;

pub(super) fn attach_watch(
    provider: Provider,
    spec: &WatchSpec,
    events: Sender<DataEvent>,
) -> Option<Box<dyn Watcher + Send>> {
    let filter = spec.filter.clone();
    let mode = if spec.recursive {
        notify::RecursiveMode::Recursive
    } else {
        notify::RecursiveMode::NonRecursive
    };
    let outcome = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            let paths = kept_paths(&event, &filter);
            if !paths.is_empty() {
                let _ = events.send(DataEvent::Changed { provider, paths });
            }
        }
    })
    .and_then(|mut watcher| watcher.watch(&spec.folder, mode).map(|()| watcher));
    match outcome {
        Ok(watcher) => Some(Box::new(watcher)),
        Err(error) => {
            log_line!(
                "watching {} failed: {}: {error}",
                spec.label,
                spec.target.display()
            );
            None
        }
    }
}

fn folder_birth(root: &Path) -> Option<SystemTime> {
    root.metadata()
        .ok()
        .and_then(|metadata| metadata.created().ok())
}

struct Watch {
    provider: Provider,
    spec: WatchSpec,
    attach: AttachFn,
    watcher: Option<Box<dyn Watcher + Send>>,
    birth: Option<SystemTime>,
}

impl Watch {
    fn attached(
        provider: Provider,
        spec: WatchSpec,
        events: Sender<DataEvent>,
        attach: AttachFn,
    ) -> Watch {
        let watcher = attach(provider, &spec, events);
        let birth = watcher.as_ref().and_then(|_| folder_birth(&spec.folder));
        Watch {
            provider,
            spec,
            attach,
            watcher,
            birth,
        }
    }

    fn gone(&self) -> bool {
        match folder_birth(&self.spec.folder) {
            Some(now) => Some(now) != self.birth,
            None => !self.spec.folder.is_dir(),
        }
    }

    fn refresh(&mut self, events: &Sender<DataEvent>) -> bool {
        if self.spec.follows_folder && self.watcher.is_some() && self.gone() {
            log_line!(
                "{} folder gone: {}",
                self.spec.label,
                self.spec.target.display()
            );
            self.watcher = None;
            self.birth = None;
        }
        if self.watcher.is_some() || !self.spec.folder.is_dir() {
            return false;
        }
        self.watcher = (self.attach)(self.provider, &self.spec, events.clone());
        self.birth = self
            .watcher
            .as_ref()
            .and_then(|_| folder_birth(&self.spec.folder));
        self.watcher.is_some() && self.spec.follows_folder
    }
}

pub(super) struct Watches {
    sender: Sender<DataEvent>,
    entries: Vec<Watch>,
}

impl Watches {
    pub(super) fn new(specs: Vec<(Provider, WatchSpec)>, sender: Sender<DataEvent>) -> Watches {
        Watches::with_attach(specs, sender, attach_watch)
    }

    pub(super) fn with_attach(
        specs: Vec<(Provider, WatchSpec)>,
        sender: Sender<DataEvent>,
        attach: AttachFn,
    ) -> Watches {
        let entries = specs
            .into_iter()
            .map(|(provider, spec)| Watch::attached(provider, spec, sender.clone(), attach))
            .collect();
        Watches { sender, entries }
    }

    pub(super) fn refresh<Tz: TimeZone>(&mut self, source: &mut DataSource<Tz>) {
        for entry in &mut self.entries {
            if entry.refresh(&self.sender) {
                log_line!("{}", cold_scan_message(&source.cold_scan()));
            }
        }
    }
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub(super) fn watch_specs(&self) -> Vec<(Provider, WatchSpec)> {
        self.agents
            .iter()
            .map(|slot| (slot.spec.provider(), slot.agent.watch()))
            .collect()
    }
}

fn run_data_thread<Tz, M, S, U, C>(
    mut source: DataSource<Tz>,
    events: Receiver<DataEvent>,
    watcher_events: Sender<DataEvent>,
    timings: LoopTimings,
    outputs: Outputs<M, S, U, C>,
) where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
    M: FnMut(&mut DataSource<Tz>),
    S: FnMut(IslandSnapshot),
    U: FnMut(UsageReport),
    C: FnMut(CompareReport),
{
    let mut watches = Watches::new(source.watch_specs(), watcher_events);
    log_line!("{}", cold_scan_message(&source.cold_scan()));
    let Outputs {
        mut on_maintenance,
        on_snapshot,
        on_usage,
        on_compare,
    } = outputs;
    run_loop(
        source,
        events,
        RealTime,
        timings,
        Outputs {
            on_maintenance: move |source: &mut DataSource<Tz>| {
                watches.refresh(&mut *source);
                on_maintenance(source);
            },
            on_snapshot,
            on_usage,
            on_compare,
        },
    );
}

pub fn spawn_data_thread_with<Tz, M, S, U, C>(
    source: DataSource<Tz>,
    timings: LoopTimings,
    outputs: Outputs<M, S, U, C>,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
    M: FnMut(&mut DataSource<Tz>) + Send + 'static,
    S: FnMut(IslandSnapshot) + Send + 'static,
    U: FnMut(UsageReport) + Send + 'static,
    C: FnMut(CompareReport) + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    let watcher_events = sender.clone();
    std::thread::Builder::new()
        .name("data".to_string())
        .spawn(move || {
            run_data_thread(source, receiver, watcher_events, timings, outputs);
        })?;
    Ok(sender)
}

pub fn spawn_data_thread<Tz, M, S, U, C>(
    source: DataSource<Tz>,
    outputs: Outputs<M, S, U, C>,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
    M: FnMut(&mut DataSource<Tz>) + Send + 'static,
    S: FnMut(IslandSnapshot) + Send + 'static,
    U: FnMut(UsageReport) + Send + 'static,
    C: FnMut(CompareReport) + Send + 'static,
{
    spawn_data_thread_with(source, LoopTimings::default(), outputs)
}

#[cfg(test)]
mod tests;
