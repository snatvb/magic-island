use std::borrow::Cow;
use std::collections::BTreeMap;

use chrono::TimeZone;

use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::Ledger;

use super::DataSource;

impl<Tz: TimeZone> DataSource<Tz> {
    pub(super) fn shown_sessions(&self) -> impl Iterator<Item = &Session> {
        self.sessions()
            .filter(|session| self.speed.sessions_shown(session.provider()))
    }

    pub(super) fn shown_ledger<'a>(&self, ledger: Cow<'a, Ledger>) -> Cow<'a, Ledger> {
        if self.speed.agents().sessions_off.is_empty() {
            return ledger;
        }
        Cow::Owned(ledger.only(|provider| self.speed.sessions_shown(provider)))
    }

    pub(super) fn shown_limits<V: Clone>(
        &self,
        by_provider: &BTreeMap<Provider, V>,
    ) -> BTreeMap<Provider, V> {
        by_provider
            .iter()
            .filter(|(provider, _)| self.speed.limits_shown(**provider))
            .map(|(provider, value)| (*provider, value.clone()))
            .collect()
    }
}
