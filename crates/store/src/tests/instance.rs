use super::*;

#[test]
fn fnv1a_matches_the_reference_values() {
    assert_eq!(fnv1a(b""), 0xcbf29ce484222325);
    assert_eq!(fnv1a(b"a"), 0xaf63dc4c8601ec8c);
}

#[test]
fn instance_name_of_no_file_hashes_default() {
    assert_eq!(
        instance_name(None),
        format!("Local\\magic-island-{:016x}", fnv1a(b"default"))
    );
}

#[test]
fn instance_name_ignores_the_case_of_the_path() {
    assert_eq!(
        instance_name(Some(Path::new("D:\\S.Toml"))),
        instance_name(Some(Path::new("d:\\s.toml")))
    );
}

#[cfg(windows)]
#[test]
fn instance_name_is_the_same_for_every_spelling_of_one_file() {
    let plain = instance_name(Some(Path::new(r"D:\a\settings.toml")));
    assert_eq!(instance_name(Some(Path::new("D:/a/settings.toml"))), plain);
    assert_eq!(
        instance_name(Some(Path::new(r"D:\a\b\..\settings.toml"))),
        plain
    );
}

#[test]
fn instance_name_of_a_relative_path_depends_on_the_current_folder() {
    let relative = instance_name(Some(Path::new("settings.toml")));
    let here = std::env::current_dir().unwrap().join("settings.toml");
    assert_eq!(relative, instance_name(Some(&here)));
}

#[test]
fn instance_name_separates_different_paths() {
    assert_ne!(
        instance_name(Some(Path::new("D:\\a\\settings.toml"))),
        instance_name(Some(Path::new("D:\\b\\settings.toml")))
    );
}

#[test]
fn instance_name_is_a_local_mutex_with_sixteen_hex_digits() {
    let name = instance_name(Some(Path::new("D:\\s.toml")));
    let digits = name
        .strip_prefix("Local\\magic-island-")
        .expect("the name is a local mutex");
    assert_eq!(digits.len(), 16, "{digits}");
    assert!(
        digits
            .chars()
            .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase()),
        "{digits}"
    );
}
