use magic_island_shared::menu::MenuCommand;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSString};

pub struct MainMenu {
    _target: Retained<MenuTarget>,
}

pub struct MenuTargetIvars {
    on_command: Box<dyn Fn(MenuCommand)>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MagicIslandMenuTarget"]
    #[ivars = MenuTargetIvars]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(showAbout:))]
        fn show_about(&self, _sender: Option<&AnyObject>) {
            self.send(MenuCommand::About);
        }

        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: Option<&AnyObject>) {
            self.send(MenuCommand::Settings);
        }

        #[unsafe(method(closeWindow:))]
        fn close_window(&self, _sender: Option<&AnyObject>) {
            self.send(MenuCommand::CloseWindow);
        }

        #[unsafe(method(quitApp:))]
        fn quit_app(&self, _sender: Option<&AnyObject>) {
            self.send(MenuCommand::Quit);
        }
    }
);

impl MenuTarget {
    fn new(main_thread: MainThreadMarker, on_command: Box<dyn Fn(MenuCommand)>) -> Retained<Self> {
        let this = main_thread
            .alloc::<Self>()
            .set_ivars(MenuTargetIvars { on_command });
        unsafe { msg_send![super(this), init] }
    }

    fn send(&self, command: MenuCommand) {
        (self.ivars().on_command)(command);
    }
}

pub fn install_main_menu(on_command: Box<dyn Fn(MenuCommand)>) -> Option<MainMenu> {
    let main_thread = MainThreadMarker::new()?;
    let target = MenuTarget::new(main_thread, on_command);
    let target_object: &AnyObject = target.as_ref();
    let menubar = NSMenu::new(main_thread);
    menubar.addItem(&top_level_item(
        main_thread,
        &app_menu(main_thread, target_object),
    ));
    menubar.addItem(&top_level_item(main_thread, &edit_menu(main_thread)));
    menubar.addItem(&top_level_item(
        main_thread,
        &window_menu(main_thread, target_object),
    ));
    NSApplication::sharedApplication(main_thread).setMainMenu(Some(&menubar));
    Some(MainMenu { _target: target })
}

fn app_menu(main_thread: MainThreadMarker, target: &AnyObject) -> Retained<NSMenu> {
    let menu = new_menu(main_thread, "Magic Island");
    menu.addItem(&item(
        main_thread,
        "About Magic Island",
        sel!(showAbout:),
        "",
        Some(target),
    ));
    menu.addItem(&NSMenuItem::separatorItem(main_thread));
    menu.addItem(&item(
        main_thread,
        "Settings…",
        sel!(showSettings:),
        ",",
        Some(target),
    ));
    menu.addItem(&NSMenuItem::separatorItem(main_thread));
    menu.addItem(&item(
        main_thread,
        "Hide Magic Island",
        sel!(hide:),
        "h",
        None,
    ));
    let hide_others = item(
        main_thread,
        "Hide Others",
        sel!(hideOtherApplications:),
        "h",
        None,
    );
    hide_others
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Option | NSEventModifierFlags::Command);
    menu.addItem(&hide_others);
    menu.addItem(&item(
        main_thread,
        "Show All",
        sel!(unhideAllApplications:),
        "",
        None,
    ));
    menu.addItem(&NSMenuItem::separatorItem(main_thread));
    menu.addItem(&item(
        main_thread,
        "Quit Magic Island",
        sel!(quitApp:),
        "q",
        Some(target),
    ));
    menu
}

fn edit_menu(main_thread: MainThreadMarker) -> Retained<NSMenu> {
    let menu = new_menu(main_thread, "Edit");
    menu.addItem(&item(main_thread, "Undo", sel!(undo:), "z", None));
    let redo = item(main_thread, "Redo", sel!(redo:), "z", None);
    redo.setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Shift);
    menu.addItem(&redo);
    menu.addItem(&NSMenuItem::separatorItem(main_thread));
    menu.addItem(&item(main_thread, "Cut", sel!(cut:), "x", None));
    menu.addItem(&item(main_thread, "Copy", sel!(copy:), "c", None));
    menu.addItem(&item(main_thread, "Paste", sel!(paste:), "v", None));
    menu.addItem(&item(
        main_thread,
        "Select All",
        sel!(selectAll:),
        "a",
        None,
    ));
    menu
}

fn window_menu(main_thread: MainThreadMarker, target: &AnyObject) -> Retained<NSMenu> {
    let menu = new_menu(main_thread, "Window");
    menu.addItem(&item(
        main_thread,
        "Minimize",
        sel!(performMiniaturize:),
        "m",
        None,
    ));
    menu.addItem(&item(
        main_thread,
        "Close",
        sel!(closeWindow:),
        "w",
        Some(target),
    ));
    menu
}

fn new_menu(main_thread: MainThreadMarker, title: &str) -> Retained<NSMenu> {
    NSMenu::initWithTitle(main_thread.alloc(), &NSString::from_str(title))
}

fn top_level_item(main_thread: MainThreadMarker, submenu: &NSMenu) -> Retained<NSMenuItem> {
    let item = NSMenuItem::new(main_thread);
    item.setSubmenu(Some(submenu));
    item
}

fn item(
    main_thread: MainThreadMarker,
    title: &str,
    action: Sel,
    key: &str,
    target: Option<&AnyObject>,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            main_thread.alloc(),
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        )
    };
    unsafe { item.setTarget(target) };
    item
}
