use super::content::{Block, Content};

struct IdMarker {
    result_start: &'static str,
    id_marker: &'static str,
    id_ends: &'static [char],
}

const LAUNCHES: [IdMarker; 3] = [
    IdMarker {
        result_start: "Command running in background with ID: ",
        id_marker: "with ID: ",
        id_ends: &['.', ' '],
    },
    IdMarker {
        result_start: "Monitor started (task ",
        id_marker: "(task ",
        id_ends: &[',', ')', ' '],
    },
    IdMarker {
        result_start: "Async agent launched",
        id_marker: "\nagentId: ",
        id_ends: &[' ', '\n'],
    },
];

const STOPS: [IdMarker; 2] = [
    IdMarker {
        result_start: "{\"message\":\"Successfully stopped task: ",
        id_marker: "stopped task: ",
        id_ends: &[' ', '"'],
    },
    IdMarker {
        result_start: "<tool_use_error>No task found with ID: ",
        id_marker: "with ID: ",
        id_ends: &['<', ' '],
    },
];
const NOTIFICATION_PREFIX: &str = "<task-notification>";
const MONITOR_EXPIRED: &str = "<event>[Monitor expired";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskChanges {
    pub started: Vec<String>,
    pub ended: Vec<String>,
}

pub(super) fn user_task_changes(content: &Content<'_>) -> TaskChanges {
    let mut changes = TaskChanges::default();
    match content {
        Content::Text(text) => changes.ended.extend(ended_task(text)),
        Content::Blocks(blocks) => {
            for block in blocks {
                read_block(block, &mut changes);
            }
        }
        Content::Other => {}
    }
    changes
}

pub(super) fn queued_task_changes(operation: Option<&str>, content: &Content<'_>) -> TaskChanges {
    let ended = match (operation, content) {
        (Some("enqueue"), Content::Text(text)) => ended_task(text).into_iter().collect(),
        _ => Vec::new(),
    };
    TaskChanges {
        started: Vec::new(),
        ended,
    }
}

fn read_block(block: &Block<'_>, changes: &mut TaskChanges) {
    if block.is("text") {
        changes
            .ended
            .extend(block.text().and_then(|text| ended_task(&text)));
        return;
    }
    if !block.is("tool_result") {
        return;
    }
    let Some(text) = block.first_result_text(may_name_a_task) else {
        return;
    };
    if !block.failed() {
        changes.started.extend(marked_task(&LAUNCHES, &text));
    }
    changes.ended.extend(marked_task(&STOPS, &text));
}

fn may_name_a_task(json: &str) -> bool {
    LAUNCHES
        .iter()
        .chain(&STOPS)
        .any(|marker| may_start_with(json, marker.result_start))
}

fn may_start_with(json: &str, start: &str) -> bool {
    json.strip_prefix('"').is_some_and(|written| {
        written
            .bytes()
            .zip(start.bytes())
            .take_while(|(written, _)| *written != b'\\')
            .all(|(written, wanted)| written == wanted)
    })
}

fn marked_task(markers: &[IdMarker], result: &str) -> Option<String> {
    let marker = markers
        .iter()
        .find(|marker| result.starts_with(marker.result_start))?;
    let (_, rest) = result.split_once(marker.id_marker)?;
    let id = rest.split(marker.id_ends).next()?;
    (!id.is_empty()).then(|| id.to_string())
}

fn ended_task(text: &str) -> Option<String> {
    let notification = text.strip_prefix(NOTIFICATION_PREFIX)?;
    let finished = notification.contains("<status>") || notification.contains(MONITOR_EXPIRED);
    if !finished {
        return None;
    }
    let id = notification
        .split_once("<task-id>")?
        .1
        .split_once("</task-id>")?
        .0;
    Some(id.trim().to_string())
}

#[cfg(test)]
mod tests;
