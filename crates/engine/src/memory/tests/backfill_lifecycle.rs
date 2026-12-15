use super::*;
use crate::backfill::{
    BackfillMessage, BackfillOutcome, land_backfill_days, receive_thread_backfill,
};
use chrono::TimeDelta;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, ChangeKind, History, HistoryRequest, ReadReport, ReadWindow,
    WatchSpec,
};
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::memory_floor;
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::LedgerDay;
use magic_island_pricing::PriceTable;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

mod ledger;
mod polling;
mod redelivery;
