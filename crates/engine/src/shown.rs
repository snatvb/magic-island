use std::borrow::Cow;
use std::collections::BTreeMap;

use chrono::TimeZone;

use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::Ledger;
use magic_island_protocol::SpeedWindowSwitches;

use super::DataSource;

impl<Tz: TimeZone> DataSource<Tz> {
    pub(super) fn shown_sessions(
        &self,
        switches: &SpeedWindowSwitches,
    ) -> impl Iterator<Item = &Session> {
        self.sessions()
            .filter(|session| switches.sessions_shown(session.provider()))
    }
}

pub(super) fn shown_ledger<'a>(
    ledger: Cow<'a, Ledger>,
    switches: &SpeedWindowSwitches,
) -> Cow<'a, Ledger> {
    if switches.agents().sessions_off.is_empty() {
        return ledger;
    }
    Cow::Owned(ledger.only(|provider| switches.sessions_shown(provider)))
}

pub(super) fn shown_limits<V: Clone>(
    by_provider: &BTreeMap<Provider, V>,
    switches: &SpeedWindowSwitches,
) -> BTreeMap<Provider, V> {
    by_provider
        .iter()
        .filter(|(provider, _)| switches.limits_shown(**provider))
        .map(|(provider, value)| (*provider, value.clone()))
        .collect()
}
