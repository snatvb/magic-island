use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const RUN_KEY: &str = "Library/LaunchAgents";

pub fn autostart_command(key: &str, name: &str) -> io::Result<Option<String>> {
    read_command(&launch_agents_dir(key)?, name)
}

pub fn enable_autostart(key: &str, name: &str, command: &str) -> io::Result<()> {
    write_agent(&launch_agents_dir(key)?, name, command)
}

pub fn disable_autostart(key: &str, name: &str) -> io::Result<()> {
    remove_agent(&launch_agents_dir(key)?, name)
}

pub fn carry_over_autostart(
    key: &str,
    old_name: &str,
    new_name: &str,
    command: &str,
) -> io::Result<bool> {
    carry_over_in(&launch_agents_dir(key)?, old_name, new_name, command)
}

fn carry_over_in(dir: &Path, old_name: &str, new_name: &str, command: &str) -> io::Result<bool> {
    if read_command(dir, old_name)?.is_none() {
        return Ok(false);
    }
    write_agent(dir, new_name, command)?;
    remove_agent(dir, old_name)?;
    Ok(true)
}

fn launch_agents_dir(key: &str) -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
    Ok(Path::new(&home).join(key))
}

fn agent_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.plist"))
}

fn read_command(dir: &Path, name: &str) -> io::Result<Option<String>> {
    match fs::read_to_string(agent_path(dir, name)) {
        Ok(text) => Ok(first_argument(&text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write_agent(dir: &Path, name: &str, command: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(agent_path(dir, name), agent_document(name, command))
}

fn remove_agent(dir: &Path, name: &str) -> io::Result<()> {
    match fs::remove_file(agent_path(dir, name)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn agent_document(label: &str, command: &str) -> String {
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" ",
            "\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
            "<plist version=\"1.0\">\n",
            "<dict>\n",
            "\t<key>Label</key>\n",
            "\t<string>{label}</string>\n",
            "\t<key>ProgramArguments</key>\n",
            "\t<array>\n",
            "\t\t<string>{command}</string>\n",
            "\t</array>\n",
            "\t<key>RunAtLoad</key>\n",
            "\t<true/>\n",
            "</dict>\n",
            "</plist>\n",
        ),
        label = escape(label),
        command = escape(command),
    )
}

fn first_argument(document: &str) -> Option<String> {
    let after_key = document.split_once("<key>ProgramArguments</key>")?.1;
    let after_open = after_key.split_once("<string>")?.1;
    let value = after_open.split_once("</string>")?.0;
    Some(unescape(value))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "magic-island";

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(case: &str) -> TestDir {
            let path = std::env::temp_dir().join(format!(
                "magic-island-autostart-test-{}-{case}",
                std::process::id()
            ));
            TestDir { path }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn a_missing_agent_reads_no_command() {
        let dir = TestDir::new("missing");
        assert_eq!(read_command(&dir.path, NAME).unwrap(), None);
    }

    #[test]
    fn a_written_command_round_trips_with_its_space() {
        let dir = TestDir::new("round-trip");
        write_agent(&dir.path, NAME, "/Applications/a b/magic-island").unwrap();
        assert_eq!(
            read_command(&dir.path, NAME).unwrap(),
            Some("/Applications/a b/magic-island".to_string())
        );
    }

    #[test]
    fn markup_characters_in_the_command_round_trip() {
        let dir = TestDir::new("markup");
        let command = "/Users/a&b/<x> \"q\" 'p'/magic-island";
        write_agent(&dir.path, NAME, command).unwrap();
        assert_eq!(
            read_command(&dir.path, NAME).unwrap(),
            Some(command.to_string())
        );
    }

    #[test]
    fn the_second_write_replaces_the_first() {
        let dir = TestDir::new("second-write");
        write_agent(&dir.path, NAME, "/first/magic-island").unwrap();
        write_agent(&dir.path, NAME, "/second/magic-island").unwrap();
        assert_eq!(
            read_command(&dir.path, NAME).unwrap(),
            Some("/second/magic-island".to_string())
        );
    }

    #[test]
    fn a_removed_agent_reads_no_command() {
        let dir = TestDir::new("removed");
        write_agent(&dir.path, NAME, "/a/magic-island").unwrap();
        remove_agent(&dir.path, NAME).unwrap();
        assert_eq!(read_command(&dir.path, NAME).unwrap(), None);
    }

    #[test]
    fn removing_a_missing_agent_is_ok() {
        let dir = TestDir::new("remove-missing");
        remove_agent(&dir.path, NAME).unwrap();
    }

    #[test]
    fn an_agent_file_is_a_plist_named_after_its_label() {
        let dir = TestDir::new("file-name");
        write_agent(&dir.path, NAME, "/a/magic-island").unwrap();
        assert!(dir.path.join("magic-island.plist").is_file());
    }

    #[test]
    fn a_written_agent_is_valid_property_list_xml() {
        let dir = TestDir::new("plutil");
        write_agent(&dir.path, NAME, "/Users/a&b/magic-island").unwrap();
        let status = std::process::Command::new("plutil")
            .arg("-lint")
            .arg(agent_path(&dir.path, NAME))
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn an_old_agent_moves_to_the_new_name_with_the_new_command() {
        let dir = TestDir::new("carry-over");
        write_agent(&dir.path, "agent-island", "/a/agent-island").unwrap();
        let moved = carry_over_in(&dir.path, "agent-island", NAME, "/a/magic-island").unwrap();
        assert!(moved);
        assert_eq!(
            read_command(&dir.path, NAME).unwrap(),
            Some("/a/magic-island".to_string())
        );
        assert_eq!(read_command(&dir.path, "agent-island").unwrap(), None);
    }

    #[test]
    fn no_old_agent_leaves_autostart_off() {
        let dir = TestDir::new("carry-over-none");
        let moved = carry_over_in(&dir.path, "agent-island", NAME, "/a/magic-island").unwrap();
        assert!(!moved);
        assert_eq!(read_command(&dir.path, NAME).unwrap(), None);
    }
}
