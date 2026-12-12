use super::*;

#[derive(Clone, Copy, Debug)]
enum Read {
    Ok,
    Missing,
    Denied,
}

fn outcome(read: Read) -> io::Result<bool> {
    match read {
        Read::Ok => Ok(true),
        Read::Missing => Err(io::Error::from(io::ErrorKind::NotFound)),
        Read::Denied => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
    }
}

#[test]
fn a_read_failure_other_than_a_missing_file_waits_for_a_retry() {
    let rows: [(&[Read], bool); 6] = [
        (&[Read::Ok], true),
        (&[Read::Missing], true),
        (&[Read::Denied], false),
        (&[Read::Denied, Read::Ok], true),
        (&[Read::Denied, Read::Missing], true),
        (&[Read::Ok, Read::Denied], false),
    ];
    let path = Path::new("s1.jsonl");
    for (reads, complete) in rows {
        let mut file_reads = FileReads::default();
        for read in reads {
            file_reads.note(path, &outcome(*read));
        }
        assert_eq!(file_reads.complete(), complete, "{reads:?}");
        let expected: Vec<PathBuf> = match complete {
            true => Vec::new(),
            false => vec![path.to_path_buf()],
        };
        assert_eq!(file_reads.to_retry(), expected, "{reads:?}");
    }
}

#[test]
fn clear_forgets_every_failed_read() {
    let mut file_reads = FileReads::default();
    file_reads.note(Path::new("a.jsonl"), &outcome(Read::Denied));
    file_reads.note(Path::new("b.jsonl"), &outcome(Read::Denied));
    file_reads.clear();
    assert!(file_reads.complete());
    assert!(file_reads.to_retry().is_empty());
}
