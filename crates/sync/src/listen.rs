use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;

use magic_island_log::log_line;

use crate::hub::{Station, Trouble, reason, spawn};
use crate::registry::OpenedBy;

const MAX_INCOMING: usize = 16;
const INCOMING_THREAD: &str = "sync-incoming";

pub(crate) fn keep_listening(station: &Arc<Station>) {
    let listener = wait_for_listener(station);
    log_line!("sync: listening on port {}", station.settings.port);
    let open = Arc::new(());
    let mut trouble = Trouble::default();
    let mut refusals = Trouble::default();
    loop {
        match listener.accept() {
            Ok((stream, from)) => {
                trouble.over();
                if Arc::strong_count(&open) > MAX_INCOMING {
                    continue;
                }
                if is_accepted(station, from) {
                    serve(station, stream, Arc::clone(&open));
                    continue;
                }
                let refusal = format!("refused {}: not in accept", from.ip());
                if refusals.is_news(&refusal) {
                    log_line!("sync: {refusal}");
                }
            }
            Err(error) => {
                let reason = reason(&error);
                if trouble.is_news(&reason) {
                    log_line!("sync: cannot accept connections: {reason}");
                }
                thread::sleep(station.timings.retry[0]);
            }
        }
    }
}

fn wait_for_listener(station: &Station) -> TcpListener {
    let port = station.settings.port;
    let mut trouble = Trouble::default();
    loop {
        let reason = match station.network.listen_on(port).map(TcpListener::bind) {
            Some(Ok(listener)) => return listener,
            Some(Err(error)) => reason(&error),
            None => "no tailnet address".to_string(),
        };
        if trouble.is_news(&reason) {
            log_line!("sync: cannot listen on port {port}: {reason}");
        }
        thread::sleep(station.timings.refused);
    }
}

fn is_accepted(station: &Station, from: SocketAddr) -> bool {
    station.network.accepts(from.ip(), &station.settings.accept)
}

fn serve(station: &Arc<Station>, stream: TcpStream, slot: Arc<()>) {
    let station = Arc::clone(station);
    spawn(INCOMING_THREAD, move || {
        if let Ok(link) = station.greet(stream)
            && let Some(member) = station.registry.join(link.peer(), OpenedBy::Them)
        {
            station.talk(link, &member);
        }
        drop(slot);
    });
}
