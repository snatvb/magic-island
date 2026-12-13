use slint::ComponentHandle;

use magic_island_ui_kit::test_platform::{BUNDLED_FAMILY, install};

use crate::{AppFont, IslandWindow};

pub fn island_in_bundled_font() -> IslandWindow {
    install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.global::<AppFont>().set_family(BUNDLED_FAMILY.into());
    island
}
