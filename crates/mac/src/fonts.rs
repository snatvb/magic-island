use objc2::MainThreadMarker;
use objc2_app_kit::NSFontManager;

pub fn font_families() -> Vec<String> {
    let Some(main_thread) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let manager = NSFontManager::sharedFontManager(main_thread);
    tidy(
        manager
            .availableFontFamilies()
            .iter()
            .map(|family| family.to_string()),
    )
}

fn tidy(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut families: Vec<String> = names.filter(|family| !family.starts_with('.')).collect();
    families.sort_by_key(|family| family.to_lowercase());
    families.dedup_by(|later, earlier| later.eq_ignore_ascii_case(earlier));
    families
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_sorts_case_insensitively_and_drops_duplicates_and_hidden_names() {
        let names = ["Zapf", ".SF NS", "helvetica", "Helvetica", "arial"].map(str::to_string);
        assert_eq!(tidy(names.into_iter()), ["arial", "helvetica", "Zapf"]);
    }

    #[test]
    fn font_families_is_empty_off_the_main_thread() {
        if MainThreadMarker::new().is_none() {
            assert!(font_families().is_empty());
        }
    }
}
