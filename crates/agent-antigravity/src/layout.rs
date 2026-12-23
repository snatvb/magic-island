use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const DESKTOP_FOLDER: &str = "antigravity";
const CLI_FOLDER: &str = "antigravity-cli";
const CONVERSATIONS: &str = "conversations";
const DB_SUFFIX: &str = ".db";
const WAL_SUFFIX: &str = ".db-wal";
const BRAIN: &str = "brain";
const TRANSCRIPT_TAIL: [&str; 3] = [".system_generated", "logs", "transcript.jsonl"];
const SHM_HEADER_BYTES: usize = 48;

pub fn conversation_folders(home: &Path) -> [PathBuf; 2] {
    [DESKTOP_FOLDER, CLI_FOLDER].map(|product| home.join(product).join(CONVERSATIONS))
}

pub fn present(home: &Path) -> bool {
    conversation_folders(home)
        .iter()
        .any(|folder| folder.is_dir())
}

pub fn changed_database(path: &Path) -> Option<PathBuf> {
    if is_conversation_file(path) {
        return Some(database_of(path));
    }
    transcript_database(path)
}

fn transcript_database(path: &Path) -> Option<PathBuf> {
    let mut folder = path;
    for name in TRANSCRIPT_TAIL.iter().rev() {
        if folder.file_name() != Some(OsStr::new(name)) {
            return None;
        }
        folder = folder.parent()?;
    }
    let id = folder.file_name()?.to_str()?;
    let brain = folder.parent()?;
    let product = brain.parent()?;
    let db = product.join(CONVERSATIONS).join(format!("{id}{DB_SUFFIX}"));
    (brain.file_name() == Some(OsStr::new(BRAIN)) && is_conversation_file(&db)).then_some(db)
}

pub fn is_conversation_file(path: &Path) -> bool {
    has_conversation_name(path) && path.parent().is_some_and(is_conversation_folder)
}

fn has_conversation_name(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.ends_with(DB_SUFFIX) || name.ends_with(WAL_SUFFIX))
}

fn is_conversation_folder(folder: &Path) -> bool {
    folder.file_name() == Some(OsStr::new(CONVERSATIONS))
        && folder
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|product| {
                product == OsStr::new(DESKTOP_FOLDER) || product == OsStr::new(CLI_FOLDER)
            })
}

pub fn database_of(path: &Path) -> PathBuf {
    let db_name = path
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(|name| name.strip_suffix("-wal"));
    match db_name {
        Some(db_name) => path.with_file_name(db_name),
        None => path.to_path_buf(),
    }
}

pub fn wal_path(db: &Path) -> PathBuf {
    sidecar(db, "-wal")
}

pub fn shm_path(db: &Path) -> PathBuf {
    sidecar(db, "-shm")
}

fn sidecar(db: &Path, suffix: &str) -> PathBuf {
    let name = db.file_name().unwrap_or_default().to_string_lossy();
    db.with_file_name(format!("{name}{suffix}"))
}

pub fn conversation_id(db: &Path) -> Option<String> {
    db.file_stem().and_then(OsStr::to_str).map(str::to_owned)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    modified: SystemTime,
    len: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeStamp {
    db: FileStamp,
    wal: Option<FileStamp>,
    shm_header: Option<[u8; SHM_HEADER_BYTES]>,
}

impl ChangeStamp {
    pub fn of(db: &Path) -> io::Result<Option<ChangeStamp>> {
        let Some(db_stamp) = file_stamp(db)? else {
            return Ok(None);
        };
        let wal = file_stamp(&wal_path(db))?;
        Ok(Some(ChangeStamp {
            db: db_stamp,
            wal,
            shm_header: shm_header(&shm_path(db)),
        }))
    }

    pub fn modified(&self) -> SystemTime {
        self.wal
            .map_or(self.db.modified, |wal| wal.modified.max(self.db.modified))
    }
}

fn shm_header(path: &Path) -> Option<[u8; SHM_HEADER_BYTES]> {
    let mut header = [0; SHM_HEADER_BYTES];
    File::open(path).ok()?.read_exact(&mut header).ok()?;
    Some(header)
}

fn file_stamp(path: &Path) -> io::Result<Option<FileStamp>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(FileStamp {
            modified: metadata.modified()?,
            len: metadata.len(),
        })),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationFile {
    pub db: PathBuf,
    pub id: String,
    pub modified: SystemTime,
}

pub fn conversations(home: &Path) -> io::Result<Vec<ConversationFile>> {
    let mut databases = BTreeSet::new();
    for folder in conversation_folders(home) {
        databases.extend(folder_databases(&folder)?);
    }
    let mut files = Vec::new();
    for db in databases {
        if let Some(file) = conversation_file(db)? {
            files.push(file);
        }
    }
    Ok(files)
}

fn folder_databases(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_conversation_file(path))
        .map(|path| database_of(&path))
        .collect())
}

fn conversation_file(db: PathBuf) -> io::Result<Option<ConversationFile>> {
    let Some(stamp) = ChangeStamp::of(&db)? else {
        return Ok(None);
    };
    let Some(id) = conversation_id(&db) else {
        return Ok(None);
    };
    Ok(Some(ConversationFile {
        modified: stamp.modified(),
        db,
        id,
    }))
}

pub fn newest_per_id(mut files: Vec<ConversationFile>) -> Vec<ConversationFile> {
    files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.db.cmp(&b.db)));
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.id.clone()));
    files
}

#[cfg(test)]
mod tests;
