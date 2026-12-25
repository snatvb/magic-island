use std::fs::File;
use std::io::{self, BufRead, Read, Seek, SeekFrom};
use std::path::Path;

pub mod files;

const CHUNK: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TailStatus {
    Appended,
    Restarted,
    Unchanged,
}

#[derive(Debug, Default)]
pub struct LineTail {
    offset: u64,
    partial: Vec<u8>,
    search_from: usize,
    scanned_bytes: u64,
}

impl LineTail {
    pub fn new() -> LineTail {
        LineTail::default()
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    pub fn read_new_lines(
        &mut self,
        path: &Path,
        mut on_line: impl FnMut(&str),
    ) -> io::Result<TailStatus> {
        let status = self.read(path, &mut on_line);
        self.shrink_partial();
        status
    }

    fn read(&mut self, path: &Path, on_line: &mut impl FnMut(&str)) -> io::Result<TailStatus> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut restarted = false;
        if len < self.offset {
            self.offset = 0;
            self.partial.clear();
            self.search_from = 0;
            restarted = true;
        }
        let mut left = len.saturating_sub(self.offset);
        if left == 0 {
            return Ok(if restarted {
                TailStatus::Restarted
            } else {
                TailStatus::Unchanged
            });
        }

        file.seek(SeekFrom::Start(self.offset))?;
        let mut buffer = vec![0u8; CHUNK.min(left as usize)];
        loop {
            let want = CHUNK.min(left as usize);
            match file.read(&mut buffer[..want]) {
                Ok(0) => break,
                Ok(got) => {
                    self.absorb(&buffer[..got], on_line);
                    left -= got as u64;
                }
                Err(err) => {
                    self.offset = len - left;
                    return Err(err);
                }
            }
            if left == 0 {
                break;
            }
        }
        self.offset = len - left;
        Ok(if restarted {
            TailStatus::Restarted
        } else {
            TailStatus::Appended
        })
    }

    fn absorb(&mut self, bytes: &[u8], on_line: &mut impl FnMut(&str)) {
        self.partial.extend_from_slice(bytes);
        let mut start = 0;
        while let Some(at) = newline_in(&self.partial[self.search_from..]) {
            let newline = self.search_from + at;
            self.scanned_bytes += (at + 1) as u64;
            emit_line(&self.partial[start..newline], on_line);
            start = newline + 1;
            self.search_from = start;
        }
        self.scanned_bytes += (self.partial.len() - self.search_from) as u64;
        if start > 0 {
            self.partial.drain(..start);
        }
        self.search_from = self.partial.len();
    }

    fn shrink_partial(&mut self) {
        if self.partial.capacity() > self.partial.len() + 1024 {
            self.partial = self.partial.clone();
        }
    }
}

fn newline_in(bytes: &[u8]) -> Option<usize> {
    let mut rest = bytes;
    let read = rest.skip_until(b'\n').ok()?;
    read.checked_sub(1).filter(|&last| bytes[last] == b'\n')
}

fn emit_line(bytes: &[u8], on_line: &mut impl FnMut(&str)) {
    let line = match bytes.strip_suffix(b"\r") {
        Some(stripped) => stripped,
        None => bytes,
    };
    match std::str::from_utf8(line) {
        Ok(text) => on_line(text),
        Err(_) => on_line(&String::from_utf8_lossy(line)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;

    struct TempFile {
        path: PathBuf,
    }

    impl TempFile {
        fn new(name: &str) -> TempFile {
            let path = std::env::temp_dir().join(format!(
                "magic-island-tail-{}-{name}.log",
                std::process::id()
            ));
            let _ = fs::remove_file(&path);
            TempFile { path }
        }

        fn write(&self, bytes: &[u8]) {
            fs::write(&self.path, bytes).unwrap();
        }

        fn append(&self, bytes: &[u8]) {
            let mut file = fs::OpenOptions::new()
                .append(true)
                .open(&self.path)
                .unwrap();
            file.write_all(bytes).unwrap();
            file.flush().unwrap();
        }

        fn delete(&self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    fn read(tail: &mut LineTail, path: &Path) -> io::Result<(Vec<String>, TailStatus)> {
        let mut lines = Vec::new();
        let status = tail.read_new_lines(path, |line| lines.push(line.to_owned()))?;
        Ok((lines, status))
    }

    fn read_ok(tail: &mut LineTail, path: &Path) -> (Vec<String>, TailStatus) {
        read(tail, path).unwrap()
    }

    struct ReadCase {
        name: &'static str,
        content: Vec<u8>,
        lines: Vec<String>,
        offset: u64,
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    fn single_read_cases() -> Vec<ReadCase> {
        let chunk_but_a_byte = "k".repeat(CHUNK - 1);
        vec![
            ReadCase {
                name: "whole-lines",
                content: b"a\nb\n".to_vec(),
                lines: strings(&["a", "b"]),
                offset: 4,
            },
            ReadCase {
                name: "crlf",
                content: b"a\r\nb\r\n".to_vec(),
                lines: strings(&["a", "b"]),
                offset: 6,
            },
            ReadCase {
                name: "chunk-crossing",
                content: [vec![b'k'; CHUNK + 6_000], b"\nb\n".to_vec()].concat(),
                lines: vec!["k".repeat(CHUNK + 6_000), "b".to_string()],
                offset: (CHUNK + 6_000 + 1 + 2) as u64,
            },
            ReadCase {
                name: "empty-lines",
                content: b"\n\n".to_vec(),
                lines: strings(&["", ""]),
                offset: 2,
            },
            ReadCase {
                name: "huge-line",
                content: [vec![b'z'; 3_000_000], b"\n".to_vec()].concat(),
                lines: vec!["z".repeat(3_000_000)],
                offset: 3_000_001,
            },
            ReadCase {
                name: "many-lines",
                content: "x\n".repeat(200_000).into_bytes(),
                lines: vec!["x".to_string(); 200_000],
                offset: 400_000,
            },
            ReadCase {
                name: "character-cut-by-a-chunk-border",
                content: format!("{chunk_but_a_byte}дa\nb\n").into_bytes(),
                lines: vec![format!("{chunk_but_a_byte}дa"), "b".to_string()],
                offset: (CHUNK + 5) as u64,
            },
            ReadCase {
                name: "crlf-cut-by-a-chunk-border",
                content: format!("{chunk_but_a_byte}\r\n\nb\n").into_bytes(),
                lines: vec![chunk_but_a_byte.clone(), String::new(), "b".to_string()],
                offset: (CHUNK + 4) as u64,
            },
            ReadCase {
                name: "invalid-byte-inside-a-line-and-a-byte-order-mark",
                content: b"\xef\xbb\xbfa\nb\xffc\nd\n".to_vec(),
                lines: strings(&["\u{feff}a", "b\u{fffd}c", "d"]),
                offset: 11,
            },
        ]
    }

    #[test]
    fn a_single_read_yields_its_lines_and_offset() {
        for case in single_read_cases() {
            let file = TempFile::new(case.name);
            file.write(&case.content);
            let mut tail = LineTail::new();
            let (lines, status) = read_ok(&mut tail, &file.path);
            assert_eq!(lines, case.lines, "{}", case.name);
            assert_eq!(status, TailStatus::Appended, "{}", case.name);
            assert_eq!(tail.offset(), case.offset, "{}", case.name);
        }
    }

    #[test]
    fn truncation_to_empty_restarts() {
        let file = TempFile::new("truncate-empty");
        file.write(b"a\n");
        let mut tail = LineTail::new();
        read_ok(&mut tail, &file.path);
        file.write(b"");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert!(lines.is_empty());
        assert_eq!(status, TailStatus::Restarted);
        assert_eq!(tail.offset(), 0);
    }

    #[test]
    fn unchanged_without_new_bytes() {
        let file = TempFile::new("unchanged");
        file.write(b"a\nb\n");
        let mut tail = LineTail::new();
        read_ok(&mut tail, &file.path);
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert!(lines.is_empty());
        assert_eq!(status, TailStatus::Unchanged);
        assert_eq!(tail.offset(), 4);
    }

    #[test]
    fn half_line_waits_for_its_newline() {
        let file = TempFile::new("half-line");
        file.write(b"a\nb");
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["a"]);
        assert_eq!(status, TailStatus::Appended);
        file.append(b"c\n");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["bc"]);
        assert_eq!(status, TailStatus::Appended);
        assert_eq!(tail.offset(), 5);
    }

    #[test]
    fn keeps_extra_carriage_returns() {
        let file = TempFile::new("extra-cr");
        file.write(b"a\r\r\n");
        let mut tail = LineTail::new();
        let (lines, _) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["a\r"]);
    }

    #[test]
    fn shorter_overwrite_restarts_and_reads_from_start() {
        let file = TempFile::new("restart");
        file.write(b"a\nb\n");
        let mut tail = LineTail::new();
        read_ok(&mut tail, &file.path);
        file.write(b"c\n");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["c"]);
        assert_eq!(status, TailStatus::Restarted);
        assert_eq!(tail.offset(), 2);
    }

    #[test]
    fn restart_reports_even_without_a_complete_line_and_keeps_partial() {
        let file = TempFile::new("restart-partial");
        file.write(b"abc\ndef");
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["abc"]);
        assert_eq!(status, TailStatus::Appended);
        file.write(b"x");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert!(lines.is_empty());
        assert_eq!(status, TailStatus::Restarted);
        assert_eq!(tail.offset(), 1);
        file.append(b"\n");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["x"]);
        assert_eq!(status, TailStatus::Appended);
    }

    #[test]
    fn invalid_utf8_is_lossy_and_does_not_fail() {
        let file = TempFile::new("lossy");
        file.write(&[0xff, 0xfe, 0x0a]);
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["\u{FFFD}\u{FFFD}"]);
        assert_eq!(status, TailStatus::Appended);
    }

    #[test]
    fn missing_file_is_an_error_and_a_later_read_starts_at_zero() {
        let file = TempFile::new("missing");
        let mut tail = LineTail::new();
        let error = read(&mut tail, &file.path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(tail.offset(), 0);
        file.write(b"a\nb\n");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["a", "b"]);
        assert_eq!(status, TailStatus::Appended);
    }

    #[test]
    fn deleted_file_keeps_the_previous_state() {
        let file = TempFile::new("deleted");
        file.write(b"a\n");
        let mut tail = LineTail::new();
        read_ok(&mut tail, &file.path);
        assert_eq!(tail.offset(), 2);
        file.delete();
        let error = read(&mut tail, &file.path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(tail.offset(), 2);
        file.write(b"a\nb\n");
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["b"]);
        assert_eq!(status, TailStatus::Appended);
    }

    #[test]
    fn reading_a_file_another_handle_writes_to() {
        let file = TempFile::new("shared-write");
        let mut writer = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file.path)
            .unwrap();
        writer.write_all(b"a\n").unwrap();
        writer.flush().unwrap();
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["a"]);
        assert_eq!(status, TailStatus::Appended);
        writer.write_all(b"b\n").unwrap();
        writer.flush().unwrap();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["b"]);
        assert_eq!(status, TailStatus::Appended);
        drop(writer);
    }

    struct BufferCase {
        name: &'static str,
        content: Vec<u8>,
        line_lengths: Vec<usize>,
        partial_len: usize,
        max_capacity: usize,
    }

    fn buffer_cases() -> Vec<BufferCase> {
        vec![
            BufferCase {
                name: "megabyte-line-release",
                content: [vec![b'q'; 1_200_000], b"\n".to_vec()].concat(),
                line_lengths: vec![1_200_000],
                partial_len: 0,
                max_capacity: 1024,
            },
            BufferCase {
                name: "short-partial-cap",
                content: b"abc".to_vec(),
                line_lengths: Vec::new(),
                partial_len: 3,
                max_capacity: 3 + 1024,
            },
            BufferCase {
                name: "many-lines-release",
                content: [vec![b'm'; 1000], b"\n".to_vec()].concat().repeat(200),
                line_lengths: vec![1000; 200],
                partial_len: 0,
                max_capacity: 1024,
            },
        ]
    }

    #[test]
    fn a_read_leaves_a_small_buffer_behind() {
        for case in buffer_cases() {
            let file = TempFile::new(case.name);
            file.write(&case.content);
            let mut tail = LineTail::new();
            let (lines, _) = read_ok(&mut tail, &file.path);
            let line_lengths: Vec<usize> = lines.iter().map(String::len).collect();
            assert_eq!(line_lengths, case.line_lengths, "{}", case.name);
            assert_eq!(tail.partial.len(), case.partial_len, "{}", case.name);
            assert!(
                tail.partial.capacity() <= case.max_capacity,
                "{}: capacity {}",
                case.name,
                tail.partial.capacity()
            );
        }
    }

    #[test]
    fn line_growing_across_reads_never_rescans() {
        let file = TempFile::new("growing-line");
        file.write(b"");
        let mut tail = LineTail::new();
        for _ in 0..4 {
            file.append(&[b'v'; 50_000]);
            let (lines, _) = read_ok(&mut tail, &file.path);
            assert!(lines.is_empty());
        }
        file.append(b"\n");
        let (lines, _) = read_ok(&mut tail, &file.path);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 200_000);
        assert_eq!(tail.scanned_bytes, 200_001);
    }
}
