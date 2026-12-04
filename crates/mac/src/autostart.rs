use std::io;

pub const RUN_KEY: &str = "Library/LaunchAgents";

pub fn autostart_command(_key: &str, _name: &str) -> io::Result<Option<String>> {
    Ok(None)
}

pub fn enable_autostart(_key: &str, _name: &str, _command: &str) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "autostart is not implemented on macOS yet",
    ))
}

pub fn disable_autostart(_key: &str, _name: &str) -> io::Result<()> {
    Ok(())
}

pub fn carry_over_autostart(
    _key: &str,
    _old_name: &str,
    _new_name: &str,
    _command: &str,
) -> io::Result<bool> {
    Ok(false)
}
