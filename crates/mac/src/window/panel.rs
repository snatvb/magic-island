use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadOnly, define_class};
use objc2_app_kit::{NSPanel, NSResponder, NSWindow, NSWindowStyleMask};
use objc2_foundation::NSObject;

define_class!(
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MagicIslandPanel"]
    struct IslandPanel;

    impl IslandPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            false
        }
    }
);

pub fn become_panel(window: &NSWindow) {
    let object: &AnyObject = window.as_ref();
    let current_size = object.class().instance_size();
    let panel_size = IslandPanel::class().instance_size();
    if current_size != panel_size {
        eprintln!(
            "island window stays a regular window: {current_size}-byte instance, panel needs {panel_size}"
        );
        return;
    }
    // AppKit honours the non-activating style only on an NSPanel, and winit creates a plain NSWindow.
    unsafe { AnyObject::set_class(object, IslandPanel::class()) };
    window.setStyleMask(window.styleMask() | NSWindowStyleMask::NonactivatingPanel);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_class_has_the_layout_of_a_plain_window() {
        assert_eq!(
            IslandPanel::class().instance_size(),
            NSWindow::class().instance_size()
        );
    }
}
