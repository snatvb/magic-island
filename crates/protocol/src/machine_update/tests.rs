use magic_island_update::UpdateFailure::{Download, NoAnswer};
use magic_island_update::UpdateStep::{Downloading, Failed, Installing};

use super::*;

const V13: Version = version(13);
const V14: Version = version(14);
const V15: Version = version(15);

const fn version(minor: u64) -> Version {
    Version {
        major: 0,
        minor,
        patch: 0,
    }
}

fn linked() -> LinkStatus {
    LinkStatus::Connected {
        name: "pc".to_string(),
        icon: Default::default(),
        takes_icon: true,
        takes_name: true,
        renaming_to: None,
        last_change: None,
    }
}

fn away() -> LinkStatus {
    LinkStatus::Failed {
        reason: "asleep".to_string(),
    }
}

fn old_build() -> PeerBuild {
    PeerBuild {
        version: V13,
        takes_update: true,
        speaks_other_protocol: false,
        progress: None,
        asked: None,
    }
}

fn told(version: Version, step: UpdateStep) -> Option<UpdateProgress> {
    Some(UpdateProgress { version, step })
}

fn running(version: Version, step: Option<UpdateStep>) -> Option<MachineUpdate> {
    Some(MachineUpdate::Running { version, step })
}

fn failed(version: Version, failure: UpdateFailure) -> Option<MachineUpdate> {
    Some(MachineUpdate::Failed { version, failure })
}

#[test]
fn an_update_is_offered_to_an_older_machine_that_can_hear_the_wish() {
    let offered = Some(MachineUpdate::Offered(V14));
    let other_protocol = PeerBuild {
        speaks_other_protocol: true,
        ..old_build()
    };
    let deaf = PeerBuild {
        takes_update: false,
        progress: told(V14, Downloading),
        ..old_build()
    };
    let version = |version| PeerBuild {
        version,
        ..old_build()
    };
    for (what, link, build, expected) in [
        ("linked", linked(), Some(old_build()), offered),
        ("away", away(), Some(old_build()), None),
        ("waiting", LinkStatus::Waiting, Some(old_build()), None),
        ("other protocol", away(), Some(other_protocol), offered),
        ("unknown build", linked(), None, None),
        ("takes no updates", linked(), Some(deaf), None),
        ("the newest", linked(), Some(version(V14)), None),
        ("newer than all", linked(), Some(version(V15)), None),
    ] {
        let update = machine_update(&link, build.as_ref(), V14);
        assert_eq!(update, expected, "{what}");
    }
}

#[test]
fn what_we_asked_for_runs_until_it_is_answered_or_overdue() {
    let (in_time, overdue) = (false, true);
    for (what, is_overdue, progress, newest, expected) in [
        ("no word yet", in_time, None, V14, running(V14, None)),
        (
            "it works",
            in_time,
            told(V14, Installing),
            V14,
            running(V14, Some(Installing)),
        ),
        (
            "a word about another version",
            in_time,
            told(V15, Downloading),
            V14,
            running(V14, None),
        ),
        (
            "a failure of another version",
            in_time,
            told(V15, Failed(Download)),
            V14,
            running(V14, None),
        ),
        (
            "it failed",
            in_time,
            told(V14, Failed(Download)),
            V14,
            failed(V14, Download),
        ),
        (
            "it failed long ago",
            overdue,
            told(V14, Failed(Download)),
            V14,
            failed(V14, Download),
        ),
        (
            "it failed and something newer is known",
            overdue,
            told(V14, Failed(Download)),
            V15,
            Some(MachineUpdate::Offered(V15)),
        ),
        ("silence", overdue, None, V14, failed(V14, NoAnswer)),
        (
            "stuck",
            overdue,
            told(V14, Downloading),
            V14,
            failed(V14, NoAnswer),
        ),
    ] {
        let build = PeerBuild {
            progress,
            asked: Some(AskedUpdate {
                version: V14,
                is_overdue,
            }),
            ..old_build()
        };
        for link in [linked(), away()] {
            let link_shown = format!("{what}, {link:?}");
            let expected = match (&link, expected) {
                (LinkStatus::Failed { .. }, Some(MachineUpdate::Offered(_))) => None,
                _ => expected,
            };
            assert_eq!(
                machine_update(&link, Some(&build), newest),
                expected,
                "{link_shown}"
            );
        }
    }
}

#[test]
fn an_update_somebody_else_started_is_shown_until_something_newer_is_known() {
    for (what, progress, newest, expected) in [
        (
            "it works",
            told(V14, Downloading),
            V15,
            running(V14, Some(Downloading)),
        ),
        (
            "it failed",
            told(V14, Failed(Download)),
            V14,
            failed(V14, Download),
        ),
        (
            "it failed with more than we know",
            told(V15, Failed(Download)),
            V14,
            failed(V15, Download),
        ),
        (
            "it failed and something newer is known",
            told(V14, Failed(Download)),
            V15,
            Some(MachineUpdate::Offered(V15)),
        ),
        (
            "it is that version already",
            told(V13, Installing),
            V13,
            None,
        ),
        (
            "an old failure",
            told(V13, Failed(Download)),
            V14,
            Some(MachineUpdate::Offered(V14)),
        ),
    ] {
        let build = PeerBuild {
            progress,
            ..old_build()
        };
        let update = machine_update(&linked(), Some(&build), newest);
        assert_eq!(update, expected, "{what}");
    }
}
