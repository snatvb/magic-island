use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use magic_island_settings::Settings;
use slint::ComponentHandle;

use crate::IslandWindow;
use magic_island_store::save_drag_hint_seen;
use magic_island_ui_kit::platform::DRAG_KEYS;

pub fn wire(island: &IslandWindow, settings: Rc<RefCell<Settings>>, save_to: Option<PathBuf>) {
    island.set_drag_keys(DRAG_KEYS.into());
    island.set_drag_hint_shown(!settings.borrow().drag_hint_seen);
    let weak = island.as_weak();
    island.on_panel_closed(move |hint_shown| {
        let Some(island) = weak.upgrade() else {
            return;
        };
        let seen = settings.borrow().drag_hint_seen;
        if marks_seen(seen, hint_shown) {
            mark_seen(&island, &settings, save_to.as_deref());
        }
    });
}

pub fn mark_seen(island: &IslandWindow, settings: &RefCell<Settings>, save_to: Option<&Path>) {
    if settings.borrow().drag_hint_seen {
        return;
    }
    settings.borrow_mut().drag_hint_seen = true;
    island.set_drag_hint_shown(false);
    if let Some(path) = save_to
        && let Err(error) = save_drag_hint_seen(path)
    {
        log_line!("settings {}: {error}", path.display());
    }
}

fn marks_seen(seen: bool, shown_while_open: bool) -> bool {
    !seen && shown_while_open
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_becomes_seen_only_when_it_was_shown_before_the_panel_closed() {
        for (seen, shown, marks) in [
            (false, true, true),
            (false, false, false),
            (true, true, false),
            (true, false, false),
        ] {
            assert_eq!(marks_seen(seen, shown), marks, "seen {seen}, shown {shown}");
        }
    }
}
