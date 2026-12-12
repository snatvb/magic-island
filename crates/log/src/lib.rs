use std::backtrace::Backtrace;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Local};

const ROTATE_ABOVE_BYTES: u64 = 1024 * 1024;
const TIMESTAMP_FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.3f%:z";
const UNNAMED_THREAD: &str = "unnamed";
const UNKNOWN_LOCATION: &str = "unknown location";
const NON_STRING_PAYLOAD: &str = "non-string panic payload";

static LOG_FILE: OnceLock<Mutex<File>> = OnceLock::new();

#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => {
        $crate::write_line(format_args!($($arg)*))
    };
}

pub fn write_line(message: fmt::Arguments<'_>) {
    let thread = std::thread::current();
    let line = format_line(
        Local::now(),
        thread.name().unwrap_or(UNNAMED_THREAD),
        &message.to_string(),
    );
    let _ = writeln!(io::stderr(), "{line}");
    if let Some(file) = LOG_FILE.get() {
        append(file, &line);
    }
}

fn format_line(stamp: DateTime<Local>, thread: &str, message: &str) -> String {
    format!("{} [{thread}] {message}", stamp.format(TIMESTAMP_FORMAT))
}

fn append(file: &Mutex<File>, line: &str) {
    if let Ok(mut file) = file.lock() {
        let _ = writeln!(file, "{line}");
    }
}

pub fn start(path: &Path) {
    if let Err(error) = rotate_if_large(path) {
        log_line!("log rotation failed: {}: {error}", path.display());
    }
    match open_append(path) {
        Ok(file) => {
            let _ = LOG_FILE.set(Mutex::new(file));
        }
        Err(error) => {
            log_line!("log file cannot be opened: {}: {error}", path.display());
        }
    }
}

fn open_append(path: &Path) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

fn rotate_if_large(path: &Path) -> io::Result<()> {
    let size = match fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if size > ROTATE_ABOVE_BYTES {
        fs::rename(path, rotated_path(path))?;
    }
    Ok(())
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".1");
    PathBuf::from(name)
}

pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report_panic(info);
        previous(info);
    }));
}

fn report_panic(info: &PanicHookInfo<'_>) {
    let message = info.payload_as_str().unwrap_or(NON_STRING_PAYLOAD);
    log_line!("PANIC at {}: {message}", panic_location(info));
    log_line!("{}", Backtrace::force_capture());
}

fn panic_location(info: &PanicHookInfo<'_>) -> String {
    match info.location() {
        Some(at) => format!("{}:{}:{}", at.file(), at.line(), at.column()),
        None => UNKNOWN_LOCATION.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let path = std::env::temp_dir()
                .join(format!("magic-island-log-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Scratch(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_bytes(path: &Path, count: u64) {
        fs::write(path, vec![b'x'; count as usize]).unwrap();
    }

    #[test]
    fn a_line_has_the_local_time_thread_name_and_message() {
        let stamp = Local.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        let line = format_line(stamp, "worker", "hello");
        assert!(line.starts_with("2026-01-02T03:04:05.000"), "{line}");
        assert!(line.ends_with(" [worker] hello"), "{line}");
    }

    #[test]
    fn a_log_over_one_mebibyte_moves_to_dot_one_and_replaces_the_old_copy() {
        let scratch = Scratch::new("rotate");
        let log = scratch.0.join("magic-island.log");
        let old = scratch.0.join("magic-island.log.1");
        write_bytes(&old, 3);
        write_bytes(&log, ROTATE_ABOVE_BYTES + 1);
        rotate_if_large(&log).unwrap();
        assert!(!log.exists());
        assert_eq!(fs::metadata(&old).unwrap().len(), ROTATE_ABOVE_BYTES + 1);
    }

    #[test]
    fn a_log_of_exactly_one_mebibyte_stays() {
        let scratch = Scratch::new("stay");
        let log = scratch.0.join("magic-island.log");
        let old = scratch.0.join("magic-island.log.1");
        write_bytes(&log, ROTATE_ABOVE_BYTES);
        rotate_if_large(&log).unwrap();
        assert!(log.exists());
        assert!(!old.exists());
    }

    #[test]
    fn the_panic_hook_writes_the_location_and_message_to_the_log() {
        let scratch = Scratch::new("panic");
        let log = scratch.0.join("magic-island.log");
        start(&log);
        let original = std::panic::take_hook();
        install_panic_hook();
        let _ = std::panic::catch_unwind(|| panic!("boom"));
        drop(std::panic::take_hook());
        std::panic::set_hook(original);
        let text = fs::read_to_string(&log).unwrap();
        let panic_line = text.lines().find(|line| line.contains("PANIC at")).unwrap();
        assert!(panic_line.contains(file!()), "{panic_line}");
        assert!(panic_line.ends_with(": boom"), "{panic_line}");
    }
}
