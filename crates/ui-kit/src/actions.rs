use std::sync::mpsc::Sender;

pub fn request_refresh(wake: &Sender<()>) {
    let _ = wake.send(());
}

pub fn quit_app() {
    let _ = slint::quit_event_loop();
}
