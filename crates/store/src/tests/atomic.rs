use super::*;

#[test]
fn write_atomically_writes_the_given_text_verbatim() {
    let dir = TempDir::new("write-atomically");
    let file = dir.path.join("settings.toml");
    write_atomically(&file, "start_hidden = true\n").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "start_hidden = true\n");
}
