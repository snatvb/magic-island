use magic_island_protocol::{AskedUpdate, LinkStatus, ListenerStatus, PeerBuild};
use magic_island_settings::MachineIcon;
use magic_island_update::{UpdateFailure, UpdateProgress};

use super::*;

const OLD: Version = version(13);
const NEWEST: Version = version(14);
const NEWER_STILL: Version = version(15);

const fn version(minor: u64) -> Version {
    Version {
        major: 0,
        minor,
        patch: 0,
    }
}

fn failed(version: Version) -> UpdateProgress {
    UpdateProgress {
        version,
        step: UpdateStep::Failed(UpdateFailure::Download),
    }
}

fn build_of(version: Version) -> PeerBuild {
    PeerBuild {
        version,
        takes_update: true,
        speaks_other_protocol: false,
        progress: None,
        asked: None,
    }
}

fn connected(host: &str, build: Option<PeerBuild>) -> MachineStatus {
    MachineStatus {
        host: host.to_string(),
        link: LinkStatus::Connected {
            name: host.to_string(),
            icon: MachineIcon::Server,
            takes_icon: true,
            takes_name: true,
            renaming_to: None,
            last_change: None,
        },
        build,
    }
}

#[test]
fn the_update_of_a_machine_takes_the_state_line_and_the_link() {
    use MachineTone::{Bad, Good, Quiet};
    let running = |step| MachineUpdate::Running {
        version: NEWEST,
        step,
    };
    let failure = |failure| MachineUpdate::Failed {
        version: NEWEST,
        failure,
    };
    for (update, state, tone, link) in [
        (None, "as before", Good, ""),
        (
            Some(MachineUpdate::Offered(NEWEST)),
            "as before",
            Good,
            "Update to 0.14.0",
        ),
        (Some(running(None)), "Updating to 0.14.0…", Quiet, ""),
        (
            Some(running(Some(UpdateStep::Downloading))),
            "Updating to 0.14.0 · downloading…",
            Quiet,
            "",
        ),
        (
            Some(running(Some(UpdateStep::Installing))),
            "Updating to 0.14.0 · installing…",
            Quiet,
            "",
        ),
        (
            Some(failure(UpdateFailure::Signature)),
            "Update to 0.14.0 failed: its signature is wrong",
            Bad,
            "Try again",
        ),
        (
            Some(failure(UpdateFailure::NoAnswer)),
            "Update to 0.14.0 failed: no answer",
            Bad,
            "Try again",
        ),
    ] {
        let view = MachineView {
            state: "as before".into(),
            tone: Good,
            ..MachineView::default()
        };
        let shown = with_update(view, update);
        let shown = (shown.state.as_str(), shown.tone, shown.update.as_str());
        assert_eq!(shown, (state, tone, link), "{update:?}");
    }
}

#[test]
fn a_machine_is_asked_for_the_newest_version_it_does_not_have() {
    let told = |present, progress| PeerBuild {
        progress: Some(progress),
        ..build_of(present)
    };
    let asked = PeerBuild {
        asked: Some(AskedUpdate {
            version: NEWEST,
            is_overdue: false,
        }),
        ..build_of(OLD)
    };
    for (what, build, wanted) in [
        ("older", Some(build_of(OLD)), Some(NEWEST)),
        ("up to date", Some(build_of(NEWEST)), None),
        ("ahead", Some(build_of(NEWER_STILL)), None),
        ("already asked", Some(asked), None),
        ("failed", Some(told(OLD, failed(NEWEST))), Some(NEWEST)),
        (
            "failed on a version not known here",
            Some(told(NEWEST, failed(NEWER_STILL))),
            Some(NEWER_STILL),
        ),
        ("says no version", None, Some(NEWEST)),
    ] {
        let machine = connected("mac", build);
        assert_eq!(version_to_ask_for(Some(&machine), NEWEST), wanted, "{what}");
    }
    assert_eq!(version_to_ask_for(None, NEWEST), Some(NEWEST));
}

#[test]
fn one_link_for_all_is_offered_from_two_older_machines_of_the_list() {
    let row = |title: &str| UpdateAllView {
        title: title.into(),
        note: "Magic Island 0.14.0 is out".into(),
    };
    let sync = SyncSettings {
        connect: ["a", "b", "c"].map(str::to_string).to_vec(),
        ..SyncSettings::default()
    };
    let failed_on_the_newest = PeerBuild {
        progress: Some(failed(NEWEST)),
        ..build_of(OLD)
    };
    for (builds, shown) in [
        (vec![], UpdateAllView::default()),
        (
            vec![("a", build_of(OLD)), ("b", build_of(NEWEST))],
            UpdateAllView::default(),
        ),
        (
            vec![("a", build_of(OLD)), ("b", failed_on_the_newest)],
            UpdateAllView::default(),
        ),
        (
            vec![("a", build_of(OLD)), ("not listed", build_of(OLD))],
            UpdateAllView::default(),
        ),
        (
            vec![("a", build_of(OLD)), ("c", build_of(OLD))],
            row("2 machines have an older version"),
        ),
        (
            ["a", "b", "c"].map(|host| (host, build_of(OLD))).to_vec(),
            row("3 machines have an older version"),
        ),
    ] {
        let machines = builds.into_iter();
        let status = HubStatus {
            machines: machines
                .map(|(host, build)| connected(host, Some(build)))
                .collect(),
            listener: ListenerStatus::Off,
        };
        let view = update_all_view(&sync, Some(&status), NEWEST);
        assert_eq!(view, shown, "{status:?}");
    }
    assert_eq!(
        update_all_view(&sync, None, NEWEST),
        UpdateAllView::default()
    );
}
