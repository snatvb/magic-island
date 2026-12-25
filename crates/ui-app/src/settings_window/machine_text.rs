use std::time::{Duration, Instant};

use magic_island_protocol::{LinkStatus, ListenerStatus, WishRefusal};
use magic_island_settings::{AddMachineError, Choice, SyncSettings, is_same_machine};
use magic_island_update::Version;

use crate::{MachineTone, MachineView};

#[cfg(test)]
mod tests;

const INCOMING_HINT: &str =
    "Turn it on on one machine of each pair. The system may ask about the firewall.";

pub const NOT_CONNECTED: &str = "This machine is not connected";

pub struct IncomingNote {
    pub text: String,
    pub failed: bool,
}

pub fn machine_view(
    host: &str,
    we_connect: bool,
    link: Option<&LinkStatus>,
    outdated: Option<Version>,
    now: Instant,
) -> MachineView {
    let mut title = host;
    let mut shown_icon = "";
    let mut can_take_icon = false;
    let mut can_take_name = false;
    let (state, tone) = match link {
        None => (String::new(), MachineTone::Quiet),
        Some(LinkStatus::Waiting) if we_connect => ("Connecting…".to_string(), MachineTone::Quiet),
        Some(LinkStatus::Waiting) => ("Waiting for it to connect".to_string(), MachineTone::Quiet),
        Some(LinkStatus::Failed { reason }) => {
            (format!("Cannot connect · {reason}"), MachineTone::Bad)
        }
        Some(LinkStatus::Connected {
            name,
            icon,
            takes_icon,
            takes_name,
            renaming_to,
            last_change,
        }) => {
            title = name;
            shown_icon = icon.word();
            can_take_icon = *takes_icon;
            can_take_name = *takes_name;
            let quiet_for = last_change.map(|change| now.saturating_duration_since(change));
            match renaming_to {
                Some(new_name) => (format!("Renaming to {new_name}…"), MachineTone::Quiet),
                None => (
                    connected_text(host, name, outdated, quiet_for),
                    MachineTone::Good,
                ),
            }
        }
    };
    MachineView {
        host: host.into(),
        title: title.into(),
        state: state.into(),
        tone,
        icon: shown_icon.into(),
        takes_icon: can_take_icon,
        takes_name: can_take_name,
        prices_differ: false,
        update: Default::default(),
    }
}

fn connected_text(
    host: &str,
    name: &str,
    outdated: Option<Version>,
    quiet_for: Option<Duration>,
) -> String {
    let mut text = "Connected".to_string();
    if let Some(version) = outdated {
        text.push_str(&format!(" · {version}"));
    }
    if let Some(quiet_for) = quiet_for {
        text.push_str(&format!(" · last change {}", ago(quiet_for)));
    }
    if !is_same_machine(host, name) {
        text.push_str(&format!(" · {host}"));
    }
    text
}

fn ago(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    match seconds {
        0..60 => format!("{seconds} s ago"),
        60..3600 => format!("{} min ago", seconds / 60),
        _ => format!("{} h ago", seconds / 3600),
    }
}

pub fn incoming_note(sync: &SyncSettings, listener: Option<&ListenerStatus>) -> IncomingNote {
    let port = sync.port();
    if !sync.accepts_incoming() {
        return IncomingNote {
            text: INCOMING_HINT.to_string(),
            failed: false,
        };
    }
    let (text, failed) = match listener {
        None => (
            format!("It will listen on port {port} once sync is on"),
            false,
        ),
        Some(ListenerStatus::Listening) => (format!("Listening on port {port}"), false),
        Some(ListenerStatus::Failed { reason }) => {
            (format!("Cannot open port {port} · {reason}"), true)
        }
        Some(ListenerStatus::Off | ListenerStatus::Waiting) => {
            (format!("Opening port {port}"), false)
        }
    };
    IncomingNote { text, failed }
}

pub fn name_warning(sync: &SyncSettings) -> &'static str {
    if sync.is_on() && sync.usable_name().is_none() {
        "Needed to connect"
    } else {
        ""
    }
}

pub fn rename_refusal_text(name: &str, refusal: WishRefusal) -> String {
    match refusal {
        WishRefusal::Taken => format!("{name} is already the name of another machine"),
        WishRefusal::NotReachable => NOT_CONNECTED.to_string(),
    }
}

pub fn refusal_text(text: &str, error: AddMachineError) -> String {
    let text = text.trim();
    match error {
        AddMachineError::Empty => "Type a name".to_string(),
        AddMachineError::NotAMachineName => format!("Not a machine name: {text}"),
        AddMachineError::AlreadyListed => format!("{text} is already in the list"),
    }
}
