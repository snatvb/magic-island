use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use magic_island_domain::session::Provider;
use magic_island_protocol::DataEvent;
use magic_island_settings::{AgentSwitches, GrokName};
use slint::{Model, ModelRc, VecModel};

use super::{SettingsPanel, state};
use crate::{AppWindow, SessionSwitchView};

#[derive(Default)]
pub struct AgentCard {
    session_views: Rc<VecModel<SessionSwitchView>>,
    wake: RefCell<Option<Sender<()>>>,
}

fn session_views(switches: &AgentSwitches, grok_name: GrokName) -> Vec<SessionSwitchView> {
    Provider::ALL
        .into_iter()
        .filter(|provider| provider.has_sessions())
        .map(|provider| SessionSwitchView {
            provider: provider.key().into(),
            name: grok_name.agent_name(provider).into(),
            on: switches.sessions_shown(provider),
        })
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
        self.agents.session_views.set_vec(self.session_views());
        state(window).set_session_switch_rows(ModelRc::from(self.agents.session_views.clone()));
        crate::agent_look::apply_to_app(window, self.settings.borrow().grok_name);
        let for_sessions = Rc::clone(self);
        state(window).on_agent_sessions_toggled(move |key| {
            for_sessions.toggle_agent_sessions(&key);
        });
        let for_limits = Rc::clone(self);
        state(window).on_agent_limits_toggled(move |key| {
            for_limits.toggle_agent_limits(&key);
        });
    }

    pub(super) fn show_grok_name(&self) {
        let grok_name = self.settings.borrow().grok_name;
        self.island.apply_grok_name(grok_name);
        if let Some(window) = self.shown() {
            crate::agent_look::apply_to_app(&window, grok_name);
        }
        self.show_session_switches();
    }

    fn session_views(&self) -> Vec<SessionSwitchView> {
        let settings = self.settings.borrow();
        session_views(&settings.agents, settings.grok_name)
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
        self.show_session_switches();
        self.refresh_limit_switches();
    }

    fn show_session_switches(&self) {
        let shown = &self.agents.session_views;
        for (index, view) in self.session_views().into_iter().enumerate() {
            if shown.row_data(index).as_ref() != Some(&view) {
                shown.set_row_data(index, view);
            }
        }
    }

    pub(super) fn request_limits_refresh(&self) {
        if let Some(wake) = self.agents.wake.borrow().as_ref() {
            magic_island_ui_kit::actions::request_refresh(wake);
        }
    }
}
