use magic_island_protocol::MachineCopy;
use magic_island_settings::{SharedBook, SharedNews};
use magic_island_ui_app::settings_window::ShareControl;

use super::{BridgeControl, SyncBridge, lock};

impl ShareControl for BridgeControl {
    fn now(&self) -> i64 {
        lock(&self.0.screen).moment().utc.timestamp_millis()
    }

    fn stored_book(&self) -> SharedBook {
        let file = self.0.book_file.get();
        file.map(|path| magic_island_store::load_shared_book(path))
            .unwrap_or_default()
    }

    fn store_book(&self, book: &SharedBook) {
        if let Some(path) = self.0.book_file.get()
            && let Err(error) = magic_island_store::save_shared_book(path, book)
        {
            log_line!("sync: shared settings are not written: {error}");
        }
    }

    fn share(&self, news: SharedNews) {
        self.0.share(news);
    }

    fn take_news(&self) -> bool {
        lock(&self.0.copies).take_news()
    }

    fn copies(&self) -> Vec<MachineCopy> {
        lock(&self.0.copies).all()
    }
}

impl SyncBridge {
    fn share(&self, news: SharedNews) {
        lock(&self.copies).share(news.clone());
        if let Some(hub) = self.hub() {
            hub.own_shared(news);
        }
    }
}
