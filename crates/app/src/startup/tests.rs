use std::path::Path;

use magic_island_store::cli;

use super::*;

#[test]
fn the_arguments_of_the_supervisor_are_a_flag_of_the_app() {
    let version = update_hub::UpdateHub::new().newest();
    let program = Path::new("Magic Island.exe");
    let command = update_hub::supervisor_command(program, program, version);
    let arguments = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned());
    let options = cli::parse(arguments).unwrap();
    let expected = FinishUpdate {
        old_app: std::process::id(),
        version: version.to_string(),
    };
    assert_eq!(options.finish_update, Some(expected));
}

#[test]
fn a_supervisor_nobody_can_use_is_an_error_of_the_command_line() {
    let cases = [
        ("newest", "--finish-update: not a version: newest"),
        ("0.14.1", "--finish-update is only for the app itself"),
    ];
    for (version, error) in cases {
        let finish = FinishUpdate {
            old_app: 0,
            version: version.to_string(),
        };
        assert_eq!(finish_update(&finish), Err(error.to_string()));
    }
}
