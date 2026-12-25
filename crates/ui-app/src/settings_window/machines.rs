use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use magic_island_protocol::{HubStatus, MachineCopy, MachineWish, WishRefusal, Wishes};
use magic_island_settings::{Choice, MachineIcon, SyncSettings, is_machine_name};
use magic_island_update::Version;
use slint::{Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use super::groups::SettingsFile;
use super::machine_text::{
    incoming_note, machine_view, name_warning, refusal_text, rename_refusal_text,
};
use super::machine_updates::{
    machine_of, outdated_version, update_all_view, update_of, with_update,
};
use super::share_question::with_shared;
pub use super::sharing::ShareControl;
use super::sharing::Sharing;
use super::{SettingsPanel, state};
use crate::{AppWindow, MachineIconView, MachineView, SyncView};

const NOT_A_NAME: &str = "This name cannot be used";
const REFRESH_EVERY: Duration = Duration::from_secs(1);

pub trait MachinesControl: ShareControl {
    fn apply(&self, sync: &SyncSettings);
    fn status(&self) -> Option<HubStatus>;
    fn recount(&self);
    fn want(&self, host: &str, wish: MachineWish) -> Result<(), WishRefusal>;
    fn take_wishes(&self) -> Wishes;
    fn newest_version(&self) -> Version;
}

pub struct MachinesCard {
    pub(super) control: Rc<dyn MachinesControl>,
    pub(super) sharing: Sharing,
    views: Rc<VecModel<MachineView>>,
    last_icons: RefCell<BTreeMap<SharedString, SharedString>>,
    refresh: Timer,
}

impl MachinesCard {
    pub fn new(control: Rc<dyn MachinesControl>) -> MachinesCard {
        MachinesCard {
            control,
            sharing: Sharing::default(),
            views: Rc::default(),
            last_icons: RefCell::default(),
            refresh: Timer::default(),
        }
    }

    fn with_last_icon(&self, mut machine: MachineView) -> MachineView {
        let mut last_icons = self.last_icons.borrow_mut();
        if machine.icon.is_empty() {
            machine.icon = last_icons.get(&machine.host).cloned().unwrap_or_default();
        } else {
            last_icons.insert(machine.host.clone(), machine.icon.clone());
        }
        machine
    }

    fn show(&self, machines: Vec<MachineView>) {
        while self.views.row_count() > machines.len() {
            self.views.remove(self.views.row_count() - 1);
        }
        let machines = machines.into_iter();
        let machines = machines.map(|machine| self.with_last_icon(machine));
        for (index, machine) in machines.enumerate() {
            match self.views.row_data(index) {
                None => self.views.push(machine),
                Some(shown) if shown != machine => self.views.set_row_data(index, machine),
                Some(_) => {}
            }
        }
    }
}

fn machine_views(
    sync: &SyncSettings,
    status: Option<&HubStatus>,
    copies: &[MachineCopy],
    newest: Version,
    now: Instant,
) -> Vec<MachineView> {
    sync.machines()
        .iter()
        .map(|host| {
            let machine = machine_of(status, host);
            let link = machine.map(|machine| &machine.link);
            let outdated = outdated_version(machine, newest);
            let view = machine_view(host, sync.connects_to(host), link, outdated, now);
            with_update(with_shared(view, sync, copies), update_of(machine, newest))
        })
        .collect()
}

fn icon_views() -> ModelRc<MachineIconView> {
    let views = MachineIcon::ALL.iter().map(|icon| MachineIconView {
        word: icon.word().into(),
        label: icon.label().into(),
    });
    ModelRc::from(Rc::new(views.collect::<VecModel<MachineIconView>>()))
}

fn sync_view(sync: &SyncSettings, status: Option<&HubStatus>) -> SyncView {
    let note = incoming_note(sync, status.map(|status| &status.listener));
    SyncView {
        enabled: sync.enabled,
        name: sync.name.as_deref().unwrap_or_default().into(),
        name_warning: name_warning(sync).into(),
        icon: sync.shown_icon().word().into(),
        incoming: sync.accepts_incoming(),
        incoming_note: note.text.into(),
        incoming_failed: note.failed,
        share_settings: sync.share_settings,
        share_prices: sync.share_prices,
    }
}

impl SettingsPanel {
    pub(super) fn bind_machines(self: &Rc<Self>, window: &AppWindow) {
        state(window).set_machines(ModelRc::from(self.machines.views.clone()));
        self.bind_sharing(window);
        let for_switch = Rc::clone(self);
        state(window).on_sync_toggled(move |on| {
            for_switch.change_sync(|sync| sync.enabled = on);
        });
        let for_name = Rc::clone(self);
        state(window).on_machine_name_committed(move |text| for_name.rename_machine(&text));
        state(window).set_machine_icons(icon_views());
        let for_icon = Rc::clone(self);
        state(window).on_machine_icon_chosen(move |word| {
            if let Some(icon) = MachineIcon::of_word(&word) {
                for_icon.change_sync(|sync| sync.icon = Some(icon));
            }
        });
        let for_other_icon = Rc::clone(self);
        state(window).on_other_machine_icon_chosen(move |host, word| {
            if let Some(icon) = MachineIcon::of_word(&word) {
                let control = &for_other_icon.machines.control;
                let _ = control.want(&host, MachineWish::Icon(icon));
                for_other_icon.refresh_machines();
            }
        });
        let for_other_name = Rc::clone(self);
        state(window).on_other_machine_renamed(move |host, text| {
            for_other_name.rename_other_machine(&host, &text)
        });
        let for_update = Rc::clone(self);
        state(window).on_machine_update_wanted(move |host| for_update.update_machine(&host));
        let for_all = Rc::clone(self);
        state(window).on_all_updates_wanted(move || for_all.update_all_machines());
        let for_add = Rc::clone(self);
        state(window).on_add_machine(move |text| for_add.add_machine(&text));
        let for_remove = Rc::clone(self);
        state(window).on_machine_removed(move |host| {
            for_remove.change_sync(|sync| sync.remove_machine(&host));
        });
        let for_incoming = Rc::clone(self);
        state(window).on_incoming_toggled(move |on| {
            for_incoming.change_sync(|sync| sync.set_incoming(on));
        });
    }

    pub(super) fn take_wishes(&self) {
        let wishes = self.machines.control.take_wishes();
        self.change_sync(|sync| wishes.apply_to(sync));
    }

    pub(super) fn recount_machines(&self) {
        self.machines.control.recount();
    }

    pub fn watch_machines(&self, page_shown: bool) {
        if !page_shown {
            self.machines.refresh.stop();
            self.forget_question();
            return;
        }
        self.refresh_machines();
        let me = self.me.borrow().clone();
        self.machines
            .refresh
            .start(TimerMode::Repeated, REFRESH_EVERY, move || {
                if let Some(panel) = me.upgrade() {
                    panel.refresh_machines();
                }
            });
    }

    pub(super) fn refresh_machines(&self) {
        let Some(window) = self.shown() else {
            return;
        };
        let status = self.machines.control.status();
        let newest = self.machines.control.newest_version();
        let sync = self.settings.borrow().sync.clone();
        state(&window).set_sync(sync_view(&sync, status.as_ref()));
        state(&window).set_update_all(update_all_view(&sync, status.as_ref(), newest));
        self.machines.show(machine_views(
            &sync,
            status.as_ref(),
            &self.machines.control.copies(),
            newest,
            Instant::now(),
        ));
    }

    fn rename_machine(&self, text: &str) {
        let name = text.trim();
        if self
            .settings
            .borrow()
            .sync
            .name
            .as_deref()
            .unwrap_or_default()
            == name
        {
            return;
        }
        if !is_machine_name(name) {
            self.set_status(NOT_A_NAME, false);
            return;
        }
        self.change_sync(|sync| sync.name = Some(name.to_string()));
    }

    fn rename_other_machine(&self, host: &str, text: &str) -> bool {
        let name = text.trim();
        if !is_machine_name(name) {
            self.set_status(NOT_A_NAME, false);
            return false;
        }
        let wish = MachineWish::Name(name.to_string());
        if let Err(refusal) = self.machines.control.want(host, wish) {
            self.set_status(&rename_refusal_text(name, refusal), false);
            return false;
        }
        self.set_status("", true);
        self.refresh_machines();
        true
    }

    fn add_machine(&self, text: &str) {
        let mut sync = self.settings.borrow().sync.clone();
        if let Err(error) = sync.add_machine(text) {
            self.set_status(&refusal_text(text, error), false);
            return;
        }
        self.commit_sync(sync);
        if let Some(window) = self.shown() {
            state(&window).set_new_machine(slint::SharedString::default());
        }
    }

    pub(super) fn change_sync(&self, change: impl FnOnce(&mut SyncSettings)) {
        let mut sync = self.settings.borrow().sync.clone();
        change(&mut sync);
        if sync != self.settings.borrow().sync {
            self.commit_sync(sync);
        }
    }

    fn commit_sync(&self, sync: SyncSettings) {
        let is_lost = matches!(self.read_settings_file(), SettingsFile::Lost);
        if is_lost {
            self.note_a_lost_file();
        }
        self.settings.borrow_mut().sync = sync.clone();
        let saved = self.settings_file.as_deref().map(|path| {
            if is_lost {
                magic_island_store::save_whole(path, &self.settings.borrow())
            } else {
                magic_island_store::save_sync(path, &sync)
            }
        });
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
        self.machines.control.apply(&sync);
        self.refresh_machines();
    }
}
