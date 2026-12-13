use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use crate::platform::{colorref, paint_title_bar, window_handle};

pub fn show_in_front<C: ComponentHandle + 'static>(component: &C) {
    let _ = component.window().show();
    let weak = component.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(component) = weak.upgrade() else {
            return;
        };
        let Ok(winit_window) = component.window().winit_window().await else {
            return;
        };
        winit_window.focus_window();
    });
}

pub fn paint_title_bar_once_created<C: ComponentHandle + 'static>(
    component: &C,
    caption: slint::Color,
    text: slint::Color,
    border: slint::Color,
) {
    let weak = component.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(component) = weak.upgrade() else {
            return;
        };
        let Ok(winit_window) = component.window().winit_window().await else {
            return;
        };
        if let Some(handle) = window_handle(&winit_window) {
            paint_title_bar(handle, rgb(caption), rgb(text), rgb(border));
        }
    });
}

fn rgb(color: slint::Color) -> u32 {
    colorref(color.red(), color.green(), color.blue())
}
