use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

mod limits;
mod opencode;
mod snapshot;

#[path = "../support/mod.rs"]
mod support;

use support::Fixture;

const DEFAULT_OUTPUT: &str = concat!(
    "collapsed running claude count=1 total=$4.50\n",
    "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
    "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
    "ring -\n",
    "tps - window=60s combined=-\n",
    "today $9.50\n",
    "week $11.50\n",
    "month $13.50\n",
    "models opus=$10.00,sonnet=$1.00,haiku=$0.50\n",
    "agents Claude=$11.50\n",
    "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
    "agent_tokens Claude=3.2M\n",
    "unpriced qwen3.8-flash-next\n",
    "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
);

fn default_logs(root: &Path) -> PathBuf {
    root.to_path_buf()
}
