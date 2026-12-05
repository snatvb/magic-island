use slint::{ComponentHandle, SharedString};

use crate::platform::{DEFAULT_FONT_FAMILY, font_families};
use crate::{AppFont, IslandWindow};

pub const DEFAULT_LABEL: &str = "Default";

pub fn resolved(saved: Option<&str>, installed: &[String]) -> Option<String> {
    resolve_against(saved, installed, DEFAULT_FONT_FAMILY)
}

fn resolve_against(
    saved: Option<&str>,
    installed: &[String],
    default: Option<&str>,
) -> Option<String> {
    saved
        .filter(|name| !name.is_empty())
        .and_then(|name| installed_spelling(name, installed))
        .or_else(|| default.and_then(|name| installed_spelling(name, installed)))
}

fn installed_spelling(name: &str, installed: &[String]) -> Option<String> {
    installed
        .iter()
        .find(|family| family.eq_ignore_ascii_case(name))
        .cloned()
}

pub fn option_labels(installed: &[String]) -> Vec<String> {
    std::iter::once(DEFAULT_LABEL.to_string())
        .chain(installed.iter().cloned())
        .collect()
}

pub fn installed(options: &[String]) -> &[String] {
    options.get(1..).unwrap_or(&[])
}

pub fn saved_for_choice(index: i32, options: &[String]) -> Option<Option<String>> {
    let position = usize::try_from(index).ok()?;
    if position == 0 {
        return Some(None);
    }
    options.get(position).map(|family| Some(family.clone()))
}

pub fn selected_index(saved: Option<&str>, installed: &[String]) -> i32 {
    let Some(name) = saved.filter(|name| !name.is_empty()) else {
        return 0;
    };
    installed
        .iter()
        .position(|family| family.eq_ignore_ascii_case(name))
        .and_then(|position| i32::try_from(position + 1).ok())
        .unwrap_or(0)
}

pub fn slint_text(family: Option<&str>) -> SharedString {
    family.unwrap_or_default().into()
}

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
    use crate::AppWindow;
    use std::cell::Cell;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_saved_font_resolves_to_its_installed_spelling_or_the_default() {
        type ResolveCase<'a> = (
            Option<&'a str>,
            &'a [&'a str],
            Option<&'a str>,
            Option<&'a str>,
        );
        let cases: [ResolveCase; 6] = [
            (
                Some("Inter"),
                &["Inter", "Bahnschrift"],
                Some("Bahnschrift"),
                Some("Inter"),
            ),
            (
                Some("inter"),
                &["Inter"],
                Some("Bahnschrift"),
                Some("Inter"),
            ),
            (
                Some("Gone"),
                &["Bahnschrift"],
                Some("Bahnschrift"),
                Some("Bahnschrift"),
            ),
            (None, &["Arial"], Some("Bahnschrift"), None),
            (
                Some(""),
                &["Bahnschrift"],
                Some("Bahnschrift"),
                Some("Bahnschrift"),
            ),
            (
                None,
                &["Bahnschrift"],
                Some("Bahnschrift"),
                Some("Bahnschrift"),
            ),
        ];
        for (saved, installed, default, expected) in cases {
            assert_eq!(
                resolve_against(saved, &names(installed), default),
                expected.map(str::to_string),
                "saved {saved:?}"
            );
        }
    }

    #[test]
    fn the_default_option_saves_none_and_option_k_saves_its_family() {
        let options = option_labels(&names(&["Inter", "Arial"]));
        assert_eq!(saved_for_choice(0, &options), Some(None));
        assert_eq!(
            saved_for_choice(1, &options),
            Some(Some("Inter".to_string()))
        );
        assert_eq!(
            saved_for_choice(2, &options),
            Some(Some("Arial".to_string()))
        );
        assert_eq!(saved_for_choice(3, &options), None);
        assert_eq!(saved_for_choice(-1, &options), None);
    }

    #[test]
    fn an_empty_family_draws_text_in_the_slint_default_font() {
        crate::test_platform::install();
        let window = AppWindow::new().expect("app window on the software platform");
        window.set_page(crate::app_window::Page::Appearance as i32);
        let draw = |family: &str| {
            window.global::<AppFont>().set_family(family.into());
            crate::test_platform::render_last_window_to_buffer(880, 660)
        };
        let empty = draw("");
        let unknown = draw("No Such Family Anywhere");
        let first = empty[0];
        assert!(
            empty.iter().any(|pixel| *pixel != first),
            "no text was drawn"
        );
        assert!(empty == unknown, "an empty family is not the default font");
    }

    #[test]
    fn an_unsaved_font_does_not_list_the_installed_families() {
        crate::test_platform::install();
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

    #[test]
    fn the_control_selects_the_saved_family_and_falls_back_to_default() {
        let installed = names(&["Inter", "Arial"]);
        assert_eq!(selected_index(None, &installed), 0);
        assert_eq!(selected_index(Some(""), &installed), 0);
        assert_eq!(selected_index(Some("arial"), &installed), 2);
        assert_eq!(selected_index(Some("Gone"), &installed), 0);
    }
}
