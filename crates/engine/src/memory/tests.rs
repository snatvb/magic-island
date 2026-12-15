use crate::tests::*;
use crate::*;
use std::path::PathBuf;

mod backfill_cover;
mod backfill_lifecycle;
mod failed_reads;
mod ledger_file;
mod ledger_progress;
mod logs_folder;
mod logs_lock;
mod opencode;
mod price_settings;
mod provisional;
mod retention;
mod window;
mod zones;

fn ledger_file(root: &TempRoot, name: &str) -> PathBuf {
    root.path.join(format!("{name}-days.json"))
}
