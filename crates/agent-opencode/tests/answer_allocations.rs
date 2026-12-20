use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Utc};
use magic_island_agent_opencode::{OpenCodeReader, OpenCodeRows};
use rusqlite::{Connection, params};

struct CountingAllocator;

thread_local! {
    static ALLOCATED_BYTES: Cell<usize> = const { Cell::new(0) };
}

fn count(bytes: usize) {
    let _ = ALLOCATED_BYTES.try_with(|total| total.set(total.get() + bytes));
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const SCHEMA: &str = "
    create table session_v2 (
        id text primary key,
        parent_id text,
        directory text,
        title text,
        time_busy integer,
        time_idle integer,
        time_updated integer,
        cost real,
        model text
    );
    create table session_message (
        id text primary key,
        session_id text,
        type text,
        time_created integer,
        time_updated integer,
        data text
    );
    create index session_message_time_created_idx on session_message (time_created);
";

const CREATED_MS: i64 = 1_764_670_000_000;

fn answer_json(content: &str) -> String {
    format!(
        r#"{{"time":{{"created":{CREATED_MS},"completed":{done}}},"model":{{"id":"qwen3.8-flash-next","providerID":"gateway"}},"cost":0.002,"tokens":{{"input":1200,"output":300,"cache":{{"read":9000,"write":0}}}},"content":[{{"type":"text","text":"{content}"}}]}}"#,
        done = CREATED_MS + 3_000,
    )
}

fn read_week(path: &Path) -> OpenCodeRows {
    let since = DateTime::<Utc>::from_timestamp(0, 0).expect("the epoch is a valid instant");
    OpenCodeReader::new(path.to_path_buf(), since)
        .read_since(since)
        .expect("the week read succeeds")
}

fn allocated_during<T>(work: impl FnOnce() -> T) -> (T, usize) {
    ALLOCATED_BYTES.with(|total| total.set(0));
    let result = work();
    (result, ALLOCATED_BYTES.with(Cell::get))
}

#[test]
fn reading_an_answer_allocates_the_same_whatever_its_content_size() {
    let folder = std::env::temp_dir().join(format!(
        "magic-island-oc-allocations-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("the test folder exists");
    let path = folder.join("opencode.db");

    let connection = Connection::open(&path).expect("the database opens");
    connection.execute_batch(SCHEMA).expect("the tables exist");
    let insert =
        "insert into session_message (id, session_id, type, time_created, time_updated, data)
         values ('msg_1', 's1', 'assistant', ?1, ?1, ?2)";
    connection
        .execute(insert, params![CREATED_MS, answer_json(&"x".repeat(1_024))])
        .expect("the small answer inserts");

    read_week(&path);
    let (small_rows, small_bytes) = allocated_during(|| read_week(&path));

    connection
        .execute(
            "update session_message set data = ?1",
            params![answer_json(&"x".repeat(1_024 * 1_024))],
        )
        .expect("the large answer replaces it");
    let (large_rows, large_bytes) = allocated_during(|| read_week(&path));

    drop(connection);
    fs::remove_dir_all(&folder).expect("the test folder is removed");

    assert_eq!(small_rows.answers.len(), 1);
    assert_eq!(large_rows.answers.len(), 1);
    let difference = large_bytes.abs_diff(small_bytes);
    assert!(
        difference < 64 * 1024,
        "a 1 KiB answer allocated {small_bytes} bytes, a 1 MiB answer {large_bytes} bytes (difference {difference})"
    );
}
