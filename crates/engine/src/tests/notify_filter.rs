use super::*;
use notify::event::{AccessKind, CreateKind, DataChange, ModifyKind, RemoveKind, RenameMode};

fn notify_event(kind: notify::EventKind, names: &[&str]) -> notify::Event {
    let mut event = notify::Event::new(kind);
    for name in names {
        event = event.add_path(PathBuf::from(name));
    }
    event
}

#[test]
fn notify_events_keep_the_log_paths_their_kind_reports() {
    let rows = [
        (
            notify::EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            "a.jsonl",
            true,
        ),
        (
            notify::EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            "b.txt",
            false,
        ),
        (
            notify::EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            "p/s1/subagents/agent-a1.meta.json",
            true,
        ),
        (notify::EventKind::Create(CreateKind::File), "a.jsonl", true),
        (
            notify::EventKind::Modify(ModifyKind::Name(RenameMode::To)),
            "a.jsonl",
            true,
        ),
        (
            notify::EventKind::Remove(RemoveKind::File),
            "a.jsonl",
            false,
        ),
        (notify::EventKind::Access(AccessKind::Any), "a.jsonl", false),
        (notify::EventKind::Any, "a.jsonl", false),
        (notify::EventKind::Other, "a.jsonl", false),
    ];
    for (kind, path, expected) in rows {
        let event = notify_event(kind, &[path]);
        let kept = !claude_kept_paths(&event).is_empty();
        assert_eq!(kept, expected, "{kind:?} {path}");
    }
}

#[test]
fn an_any_modify_keeps_the_event_path_order() {
    let event = notify_event(
        notify::EventKind::Modify(ModifyKind::Any),
        &["b.jsonl", "a.jsonl"],
    );
    assert_eq!(
        claude_kept_paths(&event),
        [PathBuf::from("b.jsonl"), PathBuf::from("a.jsonl")]
    );
}
