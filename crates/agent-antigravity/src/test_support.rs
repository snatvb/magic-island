use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

const WIRE_VARINT: u64 = 0;
const WIRE_FIXED64: u64 = 1;
const WIRE_BYTES: u64 = 2;
const WIRE_FIXED32: u64 = 5;

#[derive(Default)]
pub struct ProtoWriter {
    bytes: Vec<u8>,
}

impl ProtoWriter {
    pub fn varint(mut self, field: u32, value: u64) -> Self {
        push_key(&mut self.bytes, field, WIRE_VARINT);
        push_varint(&mut self.bytes, value);
        self
    }

    pub fn fixed64(mut self, field: u32, value: u64) -> Self {
        push_key(&mut self.bytes, field, WIRE_FIXED64);
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn fixed32(mut self, field: u32, value: u32) -> Self {
        push_key(&mut self.bytes, field, WIRE_FIXED32);
        self.bytes.extend_from_slice(&value.to_le_bytes());
        self
    }

    pub fn bytes(mut self, field: u32, data: &[u8]) -> Self {
        push_key(&mut self.bytes, field, WIRE_BYTES);
        push_varint(&mut self.bytes, data.len() as u64);
        self.bytes.extend_from_slice(data);
        self
    }

    pub fn string(self, field: u32, text: &str) -> Self {
        self.bytes(field, text.as_bytes())
    }

    pub fn message(self, field: u32, inner: ProtoWriter) -> Self {
        self.bytes(field, &inner.finish())
    }

    pub fn packed(self, field: u32, values: &[u64]) -> Self {
        let mut data = Vec::new();
        for value in values {
            push_varint(&mut data, *value);
        }
        self.bytes(field, &data)
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

fn push_key(out: &mut Vec<u8>, field: u32, wire_type: u64) {
    push_varint(out, (u64::from(field) << 3) | wire_type);
}

fn push_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(low);
            return;
        }
        out.push(low | 0x80);
    }
}

pub fn clock(seconds: u64, nanos: u64) -> ProtoWriter {
    ProtoWriter::default().varint(1, seconds).varint(2, nanos)
}

pub fn step_metadata(created: Option<u64>, finished: Option<u64>) -> Vec<u8> {
    let mut writer = ProtoWriter::default();
    if let Some(created) = created {
        writer = writer.message(1, clock(created, 0));
    }
    if let Some(finished) = finished {
        writer = writer.message(8, clock(finished, 0));
    }
    writer.finish()
}

pub struct CallSpec<'a> {
    pub steps: &'a [u64],
    pub model: Option<&'a str>,
    pub label: Option<&'a str>,
    pub usage: Option<[u64; 4]>,
}

pub fn call_data(spec: CallSpec) -> Vec<u8> {
    let mut inner = ProtoWriter::default();
    if let Some(model) = spec.model {
        inner = inner.string(19, model);
    }
    if let Some(label) = spec.label {
        inner = inner.string(21, label);
    }
    if let Some([input, output, cache_write, cache_read]) = spec.usage {
        let usage = ProtoWriter::default()
            .varint(2, input)
            .varint(3, output)
            .varint(4, cache_write)
            .varint(5, cache_read);
        inner = inner.message(4, usage);
    }
    ProtoWriter::default()
        .message(1, inner)
        .packed(2, spec.steps)
        .finish()
}

pub fn workspace_data(uri: &str) -> Vec<u8> {
    ProtoWriter::default()
        .message(1, ProtoWriter::default().string(1, uri))
        .finish()
}

#[derive(Default)]
pub struct DbFixture {
    steps: Vec<(i64, i64, i64, Option<Vec<u8>>)>,
    calls: Vec<(i64, Vec<u8>)>,
    workspace: Option<Vec<u8>>,
}

impl DbFixture {
    pub fn step(mut self, idx: i64, kind: i64, status: i64, metadata: Vec<u8>) -> Self {
        self.steps.push((idx, kind, status, Some(metadata)));
        self
    }

    pub fn call(mut self, idx: i64, data: Vec<u8>) -> Self {
        self.calls.push((idx, data));
        self
    }

    pub fn workspace(mut self, data: Vec<u8>) -> Self {
        self.workspace = Some(data);
        self
    }

    pub fn write(&self, path: &Path, wal: bool) -> Connection {
        let connection = Connection::open(path).unwrap();
        if wal {
            connection
                .pragma_update(None, "journal_mode", "WAL")
                .unwrap();
        }
        connection
            .execute_batch(
                "create table steps (idx integer primary key, step_type integer, status integer, metadata blob);
                 create table gen_metadata (idx integer primary key, data blob);
                 create table trajectory_metadata_blob (data blob);",
            )
            .unwrap();
        for (idx, kind, status, metadata) in &self.steps {
            connection
                .execute(
                    "insert into steps values (?1, ?2, ?3, ?4)",
                    rusqlite::params![idx, kind, status, metadata],
                )
                .unwrap();
        }
        for (idx, data) in &self.calls {
            connection
                .execute(
                    "insert into gen_metadata values (?1, ?2)",
                    rusqlite::params![idx, data],
                )
                .unwrap();
        }
        if let Some(data) = &self.workspace {
            connection
                .execute(
                    "insert into trajectory_metadata_blob values (?1)",
                    rusqlite::params![data],
                )
                .unwrap();
        }
        connection
    }
}

pub struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    pub fn new(name: &str) -> TempRoot {
        let path =
            std::env::temp_dir().join(format!("magic-island-antigravity-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempRoot { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn conversations(&self, product: &str) -> PathBuf {
        let folder = self.path.join(product).join("conversations");
        fs::create_dir_all(&folder).unwrap();
        folder
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn set_modified(path: &Path, seconds: u64) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
        .unwrap();
}

pub fn modified_at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}
