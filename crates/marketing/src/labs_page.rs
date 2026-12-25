use std::rc::Rc;

use magic_island_settings::{Choice, MachineIcon};
use magic_island_ui_app::app_window::Page;
use magic_island_ui_app::usage_window::new_usage_window;
use magic_island_ui_app::{
    AppWindow, MachineIconView, MachineTone, MachineView, SettingsState, SyncView,
};
use magic_island_ui_kit::offscreen;
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, ModelRc, VecModel};

use super::canvas::Canvas;
use super::usage_page::window_picture;

pub const LABS_LOGICAL_HEIGHT: f32 = 456.0;
const ICON_BUTTON_OF_THE_OTHER_MACHINE: LogicalPosition = LogicalPosition { x: 222.0, y: 272.0 };

pub fn labs_page(own_name: &str, other_name: &str, scale: f32) -> Canvas {
    let window = new_usage_window().expect("settings window on the offscreen platform");
    let surface = offscreen::last_window().expect("settings window adapter");
    window
        .window()
        .dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
    fill(&window, own_name, other_name);
    window.set_page(Page::Labs);
    window_picture(&surface, LABS_LOGICAL_HEIGHT, scale);
    open_the_icons(&window);
    window_picture(&surface, LABS_LOGICAL_HEIGHT, scale)
}

fn fill(window: &AppWindow, own_name: &str, other_name: &str) {
    let state = window.global::<SettingsState>();
    let icons = MachineIcon::ALL.iter().map(|icon| MachineIconView {
        word: icon.word().into(),
        label: icon.label().into(),
    });
    state.set_machine_icons(ModelRc::from(Rc::new(icons.collect::<VecModel<_>>())));
    state.set_sync(SyncView {
        enabled: true,
        name: own_name.into(),
        icon: MachineIcon::Desktop.word().into(),
        incoming: true,
        incoming_note: "Listening on port 47615".into(),
        ..SyncView::default()
    });
    state.set_machines(ModelRc::from([MachineView {
        host: other_name.into(),
        title: other_name.into(),
        state: "Connected · last change 1 s ago".into(),
        tone: MachineTone::Good,
        icon: MachineIcon::Laptop.word().into(),
        takes_icon: true,
        takes_name: true,
        prices_differ: false,
        update: Default::default(),
    }]));
}

fn open_the_icons(window: &AppWindow) {
    let position = ICON_BUTTON_OF_THE_OTHER_MACHINE;
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
        WindowEvent::PointerExited,
    ] {
        window.window().dispatch_event(event);
    }
    slint::platform::update_timers_and_animations();
}
