use magic_island_protocol::MachineCopy;
use magic_island_settings::{SharedParts, SyncSettings, is_same_machine};

use super::choices::options_model;
use crate::{MachineView, ShareQuestionView};

const NEVER_SHARED: &str = "The island's place, size and font stay as they are.";

pub(super) enum Question {
    Whose {
        parts: SharedParts,
        machines: Vec<MachineCopy>,
    },
    TakePrices(MachineCopy),
}

impl Question {
    pub(super) fn view(&self, own_name: &str) -> ShareQuestionView {
        let (title, note, options) = match self {
            Question::Whose { parts, machines } => {
                let own = match own_name {
                    "" => "This machine".to_string(),
                    name => format!("This machine, {name}"),
                };
                let others = machines.iter().map(|machine| machine.name.clone());
                let options = std::iter::once(own).chain(others);
                let (what, exception) = if parts.prices {
                    ("prices", "")
                } else {
                    ("settings", NEVER_SHARED)
                };
                (
                    format!("Whose {what} to start with?"),
                    format!(
                        "They replace the {what} of the others. After that the latest change wins. {exception}"
                    ),
                    options.collect(),
                )
            }
            Question::TakePrices(machine) => (
                format!("Take prices from {}?", machine.name),
                format!(
                    "Your prices and model groups here become the same as there. {}.",
                    capitalized(&differing_text(machine.differing_prices))
                ),
                vec!["Take prices".to_string()],
            ),
        };
        ShareQuestionView {
            title: title.into(),
            note: note.trim().into(),
            options: options_model(options),
        }
    }
}

pub(super) fn with_shared(
    mut view: MachineView,
    sync: &SyncSettings,
    copies: &[MachineCopy],
) -> MachineView {
    let Some(copy) = copies
        .iter()
        .find(|copy| is_same_machine(&copy.name, &view.title))
    else {
        return view;
    };
    let mut notes = Vec::new();
    if copy.differing_prices > 0 {
        notes.push(differing_text(copy.differing_prices));
    }
    let (own, theirs) = (SharedParts::of(sync), copy.shared.parts);
    match (
        own.settings && !theirs.settings,
        own.prices && !theirs.prices,
    ) {
        (true, true) => notes.push("settings and prices are not synced there".to_string()),
        (true, false) => notes.push("settings are not synced there".to_string()),
        (false, true) => notes.push("prices are not synced there".to_string()),
        (false, false) => {}
    }
    for note in notes {
        view.state = format!("{} · {note}", view.state).into();
    }
    view.prices_differ = copy.differing_prices > 0;
    view
}

fn differing_text(count: usize) -> String {
    match count {
        1 => "1 price differs".to_string(),
        count => format!("{count} prices differ"),
    }
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}
