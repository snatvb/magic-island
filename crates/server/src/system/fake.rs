use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{fs, io};

use magic_island_domain::session::Provider;
use magic_island_platform::HOME_VAR;
use magic_island_settings::{Settings, SyncSettings};

use super::{LimitProgram, Places, Reply, System};

pub const ADDRESS: Ipv4Addr = Ipv4Addr::new(100, 64, 1, 2);
pub const PEER: Ipv4Addr = Ipv4Addr::new(100, 64, 1, 3);

pub struct Fake {
    pub root: PathBuf,
    pub variables: BTreeMap<&'static str, OsString>,
    pub running: PathBuf,
    pub host: Option<&'static str>,
    pub tailnet: Option<Ipv4Addr>,
    pub addresses: BTreeMap<&'static str, Ipv4Addr>,
    pub programs: Vec<LimitProgram>,
    pub absent: Vec<&'static str>,
    pub failing: BTreeMap<&'static str, &'static str>,
    pub lingers: bool,
    pub journal: &'static str,
    pub main_pid: &'static str,
    pub program_link: &'static str,
    pub environment: String,
    pub tailscale_status: &'static str,
    pub said: RefCell<Vec<String>>,
    pub states: RefCell<VecDeque<&'static str>>,
    pub calls: RefCell<Vec<String>>,
    pub waited: Cell<Duration>,
}

impl Fake {
    pub fn new() -> Fake {
        static FOLDERS: AtomicUsize = AtomicUsize::new(0);
        let number = FOLDERS.fetch_add(1, Ordering::Relaxed);
        let folder = format!("magic-island-server-{}-{number}", std::process::id());
        let root = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let running = root.join("downloaded");
        fs::write(&running, "the program").unwrap();
        let home = root.clone().into_os_string();
        Fake {
            variables: BTreeMap::from([
                (HOME_VAR, home.clone()),
                ("APPDATA", home.clone()),
                ("LOCALAPPDATA", home),
                ("PATH", "/usr/bin".into()),
                ("USER", "ann".into()),
            ]),
            root,
            running,
            host: Some("mini\n"),
            tailnet: Some(ADDRESS),
            addresses: BTreeMap::from([("macbook-pro", PEER)]),
            programs: Vec::new(),
            absent: Vec::new(),
            failing: BTreeMap::new(),
            lingers: false,
            journal: "",
            main_pid: "42",
            program_link: "/home/ann/.local/bin/magic-island-server",
            environment: String::new(),
            tailscale_status: r#"{"Self":{"DNSName":"sn-machine.tail1a2b3c.ts.net."}}"#,
            said: RefCell::default(),
            states: RefCell::new(VecDeque::from(["active"])),
            calls: RefCell::default(),
            waited: Cell::default(),
        }
    }

    pub fn places(&self) -> Places {
        Places::find(self).unwrap()
    }

    pub fn write(&self, file: &std::path::Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    pub fn stored(&self) -> SyncSettings {
        let text = fs::read_to_string(self.places().settings).unwrap();
        Settings::from_toml(&text).unwrap().sync
    }

    pub fn answer_states(&self, words: &[&'static str]) {
        *self.states.borrow_mut() = words.iter().copied().collect();
    }

    pub fn has_program(&mut self, provider: Provider, name: &str, found: bool) {
        self.programs.push(LimitProgram {
            provider,
            name: name.to_string(),
            program: found.then(|| PathBuf::from("/runtime").join(name)),
        });
    }

    fn next_state(&self) -> &'static str {
        let mut states = self.states.borrow_mut();
        if states.len() > 1 {
            states.pop_front().unwrap()
        } else {
            states[0]
        }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl System for Fake {
    fn run(&self, program: &str, arguments: &[&str]) -> io::Result<Reply> {
        let call = format!("{program} {}", arguments.join(" "));
        self.calls.borrow_mut().push(call.clone());
        if self.absent.contains(&program) {
            return Err(io::ErrorKind::NotFound.into());
        }
        if let Some((_, error)) = self.failing.iter().find(|(part, _)| call.contains(*part)) {
            return Ok(Reply {
                error: format!("{error}\n"),
                ..Reply::default()
            });
        }
        let output = if call.contains("is-active") {
            self.next_state()
        } else if call.contains("show-user") && self.lingers {
            "Linger=yes"
        } else if call.contains("MainPID") {
            self.main_pid
        } else if program == "readlink" {
            self.program_link
        } else if program == "cat" {
            &self.environment
        } else if program == "journalctl" {
            self.journal
        } else if program == "tailscale" {
            self.tailscale_status
        } else {
            ""
        };
        Ok(Reply {
            succeeded: !call.contains("is-active") || output == "active",
            output: format!("{output}\n"),
            error: String::new(),
        })
    }

    fn pause(&self, duration: Duration) {
        self.waited.set(self.waited.get() + duration);
    }

    fn say(&self, line: &str) {
        self.said.borrow_mut().push(line.to_string());
    }

    fn variable(&self, name: &str) -> Option<OsString> {
        self.variables.get(name).cloned()
    }

    fn running_file(&self) -> io::Result<PathBuf> {
        Ok(self.running.clone())
    }

    fn host_name(&self) -> Option<String> {
        self.host.map(str::to_string)
    }

    fn tailnet_address(&self) -> Option<Ipv4Addr> {
        self.tailnet
    }

    fn address_of(&self, machine: &str) -> Option<IpAddr> {
        self.addresses.get(machine).copied().map(IpAddr::from)
    }

    fn limit_programs(&self, _settings: &Settings) -> Vec<LimitProgram> {
        self.programs.clone()
    }
}
