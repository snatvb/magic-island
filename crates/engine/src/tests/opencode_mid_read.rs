use super::*;
use rusqlite::ffi;
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};

const ANSWERS_TABLE: &[u8] = b"from session_message";

type Interruption = Box<dyn FnOnce()>;

thread_local! {
    static AT_NEXT_ANSWER_READ: RefCell<Option<Interruption>> = const { RefCell::new(None) };
}

struct TracedConnections;

impl TracedConnections {
    fn start() -> TracedConnections {
        let registered = unsafe { ffi::sqlite3_auto_extension(Some(trace_rows)) };
        assert_eq!(registered, ffi::SQLITE_OK);
        TracedConnections
    }

    fn during_the_next_answer_read(&self, interruption: impl FnOnce() + 'static) {
        AT_NEXT_ANSWER_READ.set(Some(Box::new(interruption)));
    }
}

impl Drop for TracedConnections {
    fn drop(&mut self) {
        unsafe { ffi::sqlite3_cancel_auto_extension(Some(trace_rows)) };
    }
}

unsafe extern "C" fn trace_rows(
    connection: *mut ffi::sqlite3,
    _error: *mut *mut c_char,
    _api: *const ffi::sqlite3_api_routines,
) -> c_int {
    let rows = ffi::SQLITE_TRACE_ROW as c_uint;
    unsafe { ffi::sqlite3_trace_v2(connection, rows, Some(row_is_read), std::ptr::null_mut()) }
}

unsafe extern "C" fn row_is_read(
    _event: c_uint,
    _context: *mut c_void,
    statement: *mut c_void,
    _detail: *mut c_void,
) -> c_int {
    if unsafe { reads_answers(statement.cast()) }
        && let Some(interruption) = AT_NEXT_ANSWER_READ.take()
    {
        interruption();
    }
    ffi::SQLITE_OK
}

unsafe fn reads_answers(statement: *mut ffi::sqlite3_stmt) -> bool {
    let sql = unsafe { ffi::sqlite3_sql(statement) };
    if sql.is_null() {
        return false;
    }
    let sql = unsafe { CStr::from_ptr(sql) }.to_bytes();
    sql.windows(ANSWERS_TABLE.len())
        .any(|part| part == ANSWERS_TABLE)
}

#[test]
fn a_commit_landing_during_an_opencode_read_is_picked_up_by_the_next_poll() {
    let root = TempRoot::new("opencode-poll-mid-read");
    let db = opencode_db_in(&root);
    let writer = magic_island_agent_opencode::fixtures::create_fixture_db(&db, false);
    magic_island_agent_opencode::fixtures::insert_session(
        &writer,
        "s0",
        ms("2026-11-25T10:00:00Z"),
        Some(ms("2026-11-25T10:01:00Z")),
        ms("2026-11-25T10:01:00Z"),
    );
    numbered_answer(&writer, "s0", 0);
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    let connections = TracedConnections::start();
    let commit_during_the_next_read = |number: i64| {
        let late_writer = rusqlite::Connection::open(&db).expect("the late writer opens");
        connections.during_the_next_answer_read(move || {
            numbered_answer(&late_writer, "s0", number);
        });
    };
    let assert_answers_seen = |source: &DataSource<Utc>, answers: u32| {
        let week = source.snapshot().week_usd;
        assert!(
            within(week, 4.0 * f64::from(answers)),
            "{week}, not {answers} answers"
        );
    };

    commit_during_the_next_read(1);
    source.cold_scan().expect("the scan succeeds");
    assert_answers_seen(&source, 1);

    commit_during_the_next_read(2);
    poll_agents(&mut source, poll_timings(50), &RealTime);
    assert_answers_seen(&source, 2);

    poll_agents(&mut source, poll_timings(50), &RealTime);
    assert_answers_seen(&source, 3);
}
