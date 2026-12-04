use std::ffi::c_void;
use std::io;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::PCWSTR;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

const VALUE_CAPACITY: usize = 32_768;

pub fn autostart_command(key: &str, name: &str) -> io::Result<Option<String>> {
    let key_buffer = wide(key);
    unsafe {
        let mut opened = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            Some(&PCWSTR(key_buffer.as_ptr())),
            None,
            KEY_READ,
            &mut opened,
        );
        if key_missing(status) {
            return Ok(None);
        }
        outcome(status)?;
        let value = read_string(opened, name);
        let _ = RegCloseKey(opened);
        value
    }
}

pub fn enable_autostart(key: &str, name: &str, command: &str) -> io::Result<()> {
    let key_buffer = wide(key);
    let name_buffer = wide(name);
    let value = wide(command);
    unsafe {
        let mut opened = HKEY::default();
        outcome(RegCreateKeyExW(
            HKEY_CURRENT_USER,
            Some(&PCWSTR(key_buffer.as_ptr())),
            None,
            None::<&PCWSTR>,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut opened,
            None,
        ))?;
        let status = RegSetValueExW(
            opened,
            Some(&PCWSTR(name_buffer.as_ptr())),
            None,
            REG_SZ,
            Some(u16_bytes(&value)),
        );
        let outcome = outcome(status);
        let _ = RegCloseKey(opened);
        outcome
    }
}

pub fn disable_autostart(key: &str, name: &str) -> io::Result<()> {
    let key_buffer = wide(key);
    let name_buffer = wide(name);
    unsafe {
        let mut opened = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            Some(&PCWSTR(key_buffer.as_ptr())),
            None,
            KEY_SET_VALUE,
            &mut opened,
        );
        if key_missing(status) {
            return Ok(());
        }
        outcome(status)?;
        let deleted = RegDeleteValueW(opened, Some(&PCWSTR(name_buffer.as_ptr())));
        let _ = RegCloseKey(opened);
        if deleted == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        outcome(deleted)
    }
}

pub fn carry_over_autostart(
    key: &str,
    old_name: &str,
    new_name: &str,
    command: &str,
) -> io::Result<bool> {
    if autostart_command(key, old_name)?.is_none() {
        return Ok(false);
    }
    enable_autostart(key, new_name, command)?;
    disable_autostart(key, old_name)?;
    Ok(true)
}

fn read_string(key: HKEY, name: &str) -> io::Result<Option<String>> {
    let name_buffer = wide(name);
    let mut value = vec![0u16; VALUE_CAPACITY];
    let mut size = (value.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            key,
            None::<&PCWSTR>,
            Some(&PCWSTR(name_buffer.as_ptr())),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    outcome(status)?;
    let units = up_to_nul(&value[..size as usize / 2]);
    String::from_utf16(units)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn up_to_nul(units: &[u16]) -> &[u16] {
    match units.iter().position(|unit| *unit == 0) {
        Some(end) => &units[..end],
        None => units,
    }
}

fn key_missing(status: WIN32_ERROR) -> bool {
    status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND
}

fn outcome(status: WIN32_ERROR) -> io::Result<()> {
    if status == WIN32_ERROR(0) {
        return Ok(());
    }
    Err(io::Error::from_raw_os_error(status.0 as i32))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn u16_bytes(units: &[u16]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(units.as_ptr() as *const u8, units.len() * 2) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    const NAME: &str = "magic-island";

    struct TestKey {
        tree: String,
    }

    impl TestKey {
        fn new(test: &str) -> TestKey {
            TestKey {
                tree: format!(r"Software\magic-island-test-{}-{test}", std::process::id()),
            }
        }

        fn run(&self) -> String {
            format!(r"{}\Run", self.tree)
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            let tree = wide(&self.tree);
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, Some(&PCWSTR(tree.as_ptr())));
            }
        }
    }

    #[test]
    fn a_string_ends_at_the_first_nul() {
        assert_eq!(up_to_nul(&[0x61, 0x62, 0, 0x63, 0]), [0x61, 0x62]);
        assert_eq!(up_to_nul(&[0x61, 0x62]), [0x61, 0x62]);
        assert!(up_to_nul(&[0]).is_empty());
    }

    #[test]
    fn a_missing_key_reads_no_command() {
        let key = TestKey::new("missing-key");
        assert_eq!(autostart_command(&key.run(), NAME).unwrap(), None);
    }

    #[test]
    fn a_missing_value_in_an_existing_key_reads_no_command() {
        let key = TestKey::new("missing-value");
        enable_autostart(&key.run(), NAME, "\"C:\\a\\magic-island.exe\"").unwrap();
        assert_eq!(autostart_command(&key.run(), "other").unwrap(), None);
    }

    #[test]
    fn a_written_command_round_trips_with_its_space() {
        let key = TestKey::new("round-trip");
        let command = "\"C:\\a b\\magic-island.exe\"";
        enable_autostart(&key.run(), NAME, command).unwrap();
        assert_eq!(
            autostart_command(&key.run(), NAME).unwrap(),
            Some(command.to_string())
        );
    }

    #[test]
    fn the_second_write_replaces_the_first() {
        let key = TestKey::new("second-write");
        enable_autostart(&key.run(), NAME, "\"C:\\first\\magic-island.exe\"").unwrap();
        enable_autostart(&key.run(), NAME, "\"C:\\second\\magic-island.exe\"").unwrap();
        assert_eq!(
            autostart_command(&key.run(), NAME).unwrap(),
            Some("\"C:\\second\\magic-island.exe\"".to_string())
        );
    }

    #[test]
    fn a_deleted_command_reads_no_command() {
        let key = TestKey::new("delete-read");
        enable_autostart(&key.run(), NAME, "\"C:\\a\\magic-island.exe\"").unwrap();
        disable_autostart(&key.run(), NAME).unwrap();
        assert_eq!(autostart_command(&key.run(), NAME).unwrap(), None);
    }

    #[test]
    fn deleting_under_a_missing_key_is_ok() {
        let key = TestKey::new("delete-missing-key");
        disable_autostart(&key.run(), NAME).unwrap();
    }

    #[test]
    fn deleting_a_missing_value_is_ok() {
        let key = TestKey::new("delete-missing-value");
        enable_autostart(&key.run(), NAME, "\"C:\\a\\magic-island.exe\"").unwrap();
        disable_autostart(&key.run(), "other").unwrap();
    }

    const OLD_NAME: &str = "agent-island";

    #[test]
    fn an_old_value_moves_to_the_new_name_with_the_new_command() {
        let key = TestKey::new("carry-over");
        enable_autostart(&key.run(), OLD_NAME, "\"C:\\a\\agent-island.exe\"").unwrap();
        let moved = carry_over_autostart(&key.run(), OLD_NAME, NAME, "\"C:\\a\\magic-island.exe\"")
            .unwrap();
        assert!(moved);
        assert_eq!(
            autostart_command(&key.run(), NAME).unwrap(),
            Some("\"C:\\a\\magic-island.exe\"".to_string())
        );
        assert_eq!(autostart_command(&key.run(), OLD_NAME).unwrap(), None);
    }

    #[test]
    fn no_old_value_leaves_autostart_off() {
        let key = TestKey::new("carry-over-none");
        enable_autostart(&key.run(), "other", "\"C:\\o.exe\"").unwrap();
        let moved = carry_over_autostart(&key.run(), OLD_NAME, NAME, "\"C:\\a\\magic-island.exe\"")
            .unwrap();
        assert!(!moved);
        assert_eq!(autostart_command(&key.run(), NAME).unwrap(), None);
    }

    #[test]
    fn no_run_key_leaves_autostart_off() {
        let key = TestKey::new("carry-over-no-key");
        let moved = carry_over_autostart(&key.run(), OLD_NAME, NAME, "\"C:\\a\\magic-island.exe\"")
            .unwrap();
        assert!(!moved);
        assert_eq!(autostart_command(&key.run(), NAME).unwrap(), None);
    }

    #[test]
    fn a_non_ascii_command_round_trips() {
        let key = TestKey::new("non-ascii");
        let command = "C:\\Пользователи\\magic-island.exe";
        enable_autostart(&key.run(), NAME, command).unwrap();
        assert_eq!(
            autostart_command(&key.run(), NAME).unwrap(),
            Some(command.to_string())
        );
    }
}
