use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use magic_island_domain::session::Provider;
use magic_island_protocol::DataEvent;
use magic_island_settings::AgentSwitches;
use slint::{ModelRc, VecModel};

use super::{SettingsPanel, state};
use crate::{AgentSwitchView, AppWindow};

#[derive(Default)]
pub struct AgentCard {
    views: Rc<VecModel<AgentSwitchView>>,
    wake: RefCell<Option<Sender<()>>>,
}

fn switch_view(provider: Provider, switches: &AgentSwitches) -> AgentSwitchView {
    AgentSwitchView {
        provider: provider.key().into(),
        name: provider.name().into(),
        has_sessions: provider.has_sessions(),
        has_limits: provider.has_limits(),
        sessions_on: switches.sessions_shown(provider),
        limits_on: switches.limits_shown(provider),
    }
}

fn views_of(switches: &AgentSwitches) -> Vec<AgentSwitchView> {
    Provider::ALL
        .into_iter()
        .map(|provider| switch_view(provider, switches))
        .collect()
}

fn provider_of(key: &str) -> Option<Provider> {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.key() == key)
}

impl SettingsPanel {
    pub fn attach_wake(&self, wake: Sender<()>) {
        *self.agents.wake.borrow_mut() = Some(wake);
    }

    pub(super) fn bind_agents(self: &Rc<Self>, window: &AppWindow) {
        self.agents
            .views
            .set_vec(views_of(&self.settings.borrow().agents));
        state(window).set_agent_switch_rows(ModelRc::from(self.agents.views.clone()));
        let for_sessions = Rc::clone(self);
        state(window).on_agent_sessions_toggled(move |key| {
            for_sessions.toggle_agent_sessions(&key);
        });
        let for_limits = Rc::clone(self);
        state(window).on_agent_limits_toggled(move |key| {
            for_limits.toggle_agent_limits(&key);
        });
    }

    fn toggle_agent_sessions(&self, key: &str) {
        if provider_of(key).is_none() {
            return;
        }
        self.settings.borrow_mut().agents.toggle_sessions(key);
        self.commit_agents();
    }

    fn toggle_agent_limits(&self, key: &str) {
        let Some(provider) = provider_of(key) else {
            return;
        };
        self.settings.borrow_mut().agents.toggle_limits(key);
        self.commit_agents();
        if self.settings.borrow().agents.limits_shown(provider) {
            self.request_limits_refresh();
        }
    }

    fn commit_agents(&self) {
        let agents = self.settings.borrow().agents.clone();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| magic_island_store::save_agent_switches(path, &agents));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
        self.speed.set_agents(agents.clone());
        let _ = self.data_events.send(DataEvent::ViewChanged);
        self.agents.views.set_vec(views_of(&agents));
    }

    fn request_limits_refresh(&self) {
        if let Some(wake) = self.agents.wake.borrow().as_ref() {
            magic_island_ui_kit::actions::request_refresh(wake);
        }
    }
}
