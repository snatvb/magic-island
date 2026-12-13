use slint::ComponentHandle;

use magic_island_ui_kit::font_choice::{resolved, slint_text};
use magic_island_ui_kit::platform::{DEFAULT_FONT_FAMILY, font_families};

use crate::{AppFont, IslandWindow};

pub fn apply_saved(island: &IslandWindow, saved: Option<&str>) {
    apply_saved_with(island, saved, font_families);
}

fn apply_saved_with(
    island: &IslandWindow,
    saved: Option<&str>,
    installed: impl FnOnce() -> Vec<String>,
) {
    let family = match saved.filter(|name| !name.is_empty()) {
        Some(_) => resolved(saved, &installed()),
        None => DEFAULT_FONT_FAMILY.map(str::to_string),
    };
    island
        .global::<AppFont>()
        .set_family(slint_text(family.as_deref()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn an_unsaved_font_does_not_list_the_installed_families() {
        magic_island_ui_kit::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let calls = Cell::new(0);
        let listing = || {
            calls.set(calls.get() + 1);
            names(&["Inter"])
        };
        apply_saved_with(&island, None, listing);
        assert_eq!(
            calls.get(),
            0,
            "the families were listed without a saved font"
        );
        apply_saved_with(&island, Some("Inter"), listing);
        assert_eq!(calls.get(), 1, "the saved font was not resolved");
    }
}
