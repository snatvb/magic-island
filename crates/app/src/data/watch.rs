use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::SystemTime;

use chrono::TimeZone;
use notify::Watcher;

use magic_island_core::island::IslandSnapshot;
use magic_island_core::usage::UsageReport;

use super::*;

pub fn changed_logs(event: &notify::Event) -> Vec<PathBuf> {
    match event.kind {
        notify::EventKind::Create(_) | notify::EventKind::Modify(_) => event
            .paths
            .iter()
            .filter(|path| {
                path.extension() == Some(OsStr::new("jsonl"))
                    || path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().ends_with(".meta.json"))
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

fn attach_watcher(root: &Path, events: Sender<DataEvent>) -> Option<notify::RecommendedWatcher> {
    let outcome = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            let paths = changed_logs(&event);
            if !paths.is_empty() {
                let _ = events.send(DataEvent::FilesChanged(paths));
            }
        }
    })
    .and_then(|mut watcher| {
        watcher
            .watch(root, notify::RecursiveMode::Recursive)
            .map(|()| watcher)
    });
    match outcome {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            log_line!("watching logs failed: {}: {error}", root.display());
            None
        }
    }
}

fn folder_birth(root: &Path) -> Option<SystemTime> {
    root.metadata()
        .ok()
        .and_then(|metadata| metadata.created().ok())
}

pub(super) struct LogsWatch {
    root: PathBuf,
    sender: Sender<DataEvent>,
    watcher: Option<notify::RecommendedWatcher>,
    birth: Option<SystemTime>,
    opencode_db: Option<PathBuf>,
    opencode_watcher: Option<notify::RecommendedWatcher>,
}

impl LogsWatch {
    pub(super) fn new(
        root: PathBuf,
        opencode_db: Option<PathBuf>,
        sender: Sender<DataEvent>,
    ) -> LogsWatch {
        let watcher = attach_watcher(&root, sender.clone());
        let birth = watcher.as_ref().and_then(|_| folder_birth(&root));
        let opencode_watcher = opencode_db
            .as_deref()
            .and_then(|db| attach_opencode_watcher(db, sender.clone()));
        LogsWatch {
            root,
            sender,
            watcher,
            birth,
            opencode_db,
            opencode_watcher,
        }
    }

    fn gone(&self) -> bool {
        match folder_birth(&self.root) {
            Some(now) => Some(now) != self.birth,
            None => !self.root.is_dir(),
        }
    }

    pub(super) fn refresh<Tz: TimeZone>(&mut self, source: &mut DataSource<Tz>) {
        if self.watcher.is_some() && self.gone() {
            log_line!("logs folder gone: {}", self.root.display());
            self.watcher = None;
            self.birth = None;
        }
        if self.watcher.is_none() && self.root.is_dir() {
            self.watcher = attach_watcher(&self.root, self.sender.clone());
            self.birth = self.watcher.as_ref().and_then(|_| folder_birth(&self.root));
            if self.watcher.is_some() {
                log_line!("{}", cold_scan_message(&self.root, &source.cold_scan()));
            }
        }
        self.refresh_opencode();
    }

    fn refresh_opencode(&mut self) {
        if self.opencode_watcher.is_some() {
            return;
        }
        let Some(db) = self.opencode_db.as_deref() else {
            return;
        };
        if !db.parent().is_some_and(|folder| folder.is_dir()) {
            return;
        }
        self.opencode_watcher = attach_opencode_watcher(db, self.sender.clone());
    }
}

fn run_data_thread<Tz>(
    mut source: DataSource<Tz>,
    events: Receiver<DataEvent>,
    watcher_events: Sender<DataEvent>,
    timings: LoopTimings,
    on_snapshot: impl FnMut(IslandSnapshot),
    on_usage: impl FnMut(UsageReport),
) where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let root = source.root().to_path_buf();
    let opencode_db = source.opencode_db().map(PathBuf::from);
    let mut watch = LogsWatch::new(root.clone(), opencode_db, watcher_events);
    log_line!("{}", cold_scan_message(&root, &source.cold_scan()));
    run_loop(
        source,
        events,
        timings,
        move |source| watch.refresh(source),
        on_snapshot,
        on_usage,
    );
}

pub fn spawn_data_thread_with<Tz>(
    source: DataSource<Tz>,
    timings: LoopTimings,
    on_snapshot: impl FnMut(IslandSnapshot) + Send + 'static,
    on_usage: impl FnMut(UsageReport) + Send + 'static,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let (sender, receiver) = mpsc::channel();
    let watcher_events = sender.clone();
    std::thread::Builder::new()
        .name("data".to_string())
        .spawn(move || {
            run_data_thread(
                source,
                receiver,
                watcher_events,
                timings,
                on_snapshot,
                on_usage,
            );
        })?;
    Ok(sender)
}

pub fn spawn_data_thread<Tz>(
    source: DataSource<Tz>,
    on_snapshot: impl FnMut(IslandSnapshot) + Send + 'static,
    on_usage: impl FnMut(UsageReport) + Send + 'static,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    spawn_data_thread_with(source, LoopTimings::default(), on_snapshot, on_usage)
}
