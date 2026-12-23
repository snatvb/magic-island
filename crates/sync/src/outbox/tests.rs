use magic_island_domain::session::Provider;
use magic_island_protocol::ViewSettings;

use super::Outbox;
use crate::fixtures::{idle_snapshot, week_limits};
use crate::{MachineState, Message};

#[test]
fn the_newest_limits_go_after_the_view_and_before_the_state() {
    let outbox = Outbox::default();
    let state = MachineState::of(&idle_snapshot());
    let newest = vec![week_limits(Provider::Codex, 2)];
    outbox.state(state.clone());
    outbox.limits(&[week_limits(Provider::Claude, 1)]);
    outbox.limits(&newest);
    outbox.view(&ViewSettings::default());

    let mut contents = outbox.contents();
    let sent: Vec<Message> = std::iter::from_fn(|| contents.take_next()).collect();
    let expected = [
        Message::View(Box::default()),
        Message::Limits(newest),
        Message::State(Box::new(state)),
    ];
    assert_eq!(sent, expected);
}
