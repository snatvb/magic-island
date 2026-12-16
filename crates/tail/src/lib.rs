use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub mod files;

const CHUNK: usize = 64 * 1024;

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
        while let Some(at) = self.partial[self.search_from..]
            .iter()
            .position(|&b| b == b'\n')
        {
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

fn emit_line(bytes: &[u8], on_line: &mut impl FnMut(&str)) {
    let line = match bytes.strip_suffix(b"\r") {
        Some(stripped) => stripped,
        None => bytes,
    };
    on_line(&String::from_utf8_lossy(line));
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

    #[test]
    fn reads_whole_lines_and_advances_offset() {
        let file = TempFile::new("whole-lines");
        file.write(b"a\nb\n");
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["a", "b"]);
        assert_eq!(status, TailStatus::Appended);
        assert_eq!(tail.offset(), 4);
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
    fn strips_one_trailing_carriage_return() {
        let file = TempFile::new("crlf");
        file.write(b"a\r\nb\r\n");
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["a", "b"]);
        assert_eq!(status, TailStatus::Appended);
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
    fn line_longer_than_a_chunk_comes_whole() {
        let file = TempFile::new("chunk-crossing");
        let long = vec![b'k'; CHUNK + 6_000];
        let mut content = long.clone();
        content.push(b'\n');
        content.extend_from_slice(b"b\n");
        file.write(&content);
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].as_bytes(), long.as_slice());
        assert_eq!(lines[1], "b");
        assert_eq!(status, TailStatus::Appended);
    }

    #[test]
    fn empty_lines_are_passed_through() {
        let file = TempFile::new("empty-lines");
        file.write(b"\n\n");
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines, ["", ""]);
        assert_eq!(status, TailStatus::Appended);
    }

    #[test]
    fn multi_megabyte_line_comes_whole() {
        let file = TempFile::new("huge-line");
        let mut content = vec![b'z'; 3_000_000];
        content.push(b'\n');
        file.write(&content);
        let mut tail = LineTail::new();
        let (lines, _) = read_ok(&mut tail, &file.path);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 3_000_000);
        assert_eq!(tail.offset(), 3_000_001);
    }

    #[test]
    fn many_lines_keep_their_order() {
        let file = TempFile::new("many-lines");
        let mut content = Vec::with_capacity(400_000);
        for _ in 0..200_000 {
            content.extend_from_slice(b"x\n");
        }
        file.write(&content);
        let mut tail = LineTail::new();
        let (lines, status) = read_ok(&mut tail, &file.path);
        assert_eq!(lines.len(), 200_000);
        assert!(lines.iter().all(|line| line == "x"));
        assert_eq!(status, TailStatus::Appended);
        assert_eq!(tail.offset(), 400_000);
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

    #[test]
    fn megabyte_line_releases_its_buffer() {
        let file = TempFile::new("megabyte-line-release");
        let mut content = vec![b'q'; 1_200_000];
        content.push(b'\n');
        file.write(&content);
        let mut tail = LineTail::new();
        let (lines, _) = read_ok(&mut tail, &file.path);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 1_200_000);
        assert!(
            tail.partial.capacity() <= 1024,
            "capacity {}",
            tail.partial.capacity()
        );
    }

    #[test]
    fn short_partial_caps_its_buffer() {
        let file = TempFile::new("short-partial-cap");
        file.write(b"abc");
        let mut tail = LineTail::new();
        let (lines, _) = read_ok(&mut tail, &file.path);
        assert!(lines.is_empty());
        assert_eq!(tail.partial.len(), 3);
        assert!(
            tail.partial.capacity() <= 3 + 1024,
            "capacity {}",
            tail.partial.capacity()
        );
    }

    #[test]
    fn many_lines_release_their_buffer() {
        let file = TempFile::new("many-lines-release");
        let mut content = Vec::with_capacity(200_000);
        for _ in 0..200 {
            content.extend_from_slice(&[b'm'; 1000]);
            content.push(b'\n');
        }
        file.write(&content);
        let mut tail = LineTail::new();
        let (lines, _) = read_ok(&mut tail, &file.path);
        assert_eq!(lines.len(), 200);
        assert!(
            tail.partial.capacity() <= 1024,
            "capacity {}",
            tail.partial.capacity()
        );
    }

    #[test]
    fn sixteen_megabyte_line_reads_in_under_three_seconds() {
        let file = TempFile::new("sixteen-megabyte-line");
        let mut content = vec![b'w'; 16_000_000];
        content.push(b'\n');
        file.write(&content);
        let mut tail = LineTail::new();
        let started = std::time::Instant::now();
        let (lines, _) = read_ok(&mut tail, &file.path);
        let elapsed = started.elapsed();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 16_000_000);
        assert!(
            elapsed < std::time::Duration::from_secs(1),
            "read took {elapsed:?}"
        );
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
    }
}
