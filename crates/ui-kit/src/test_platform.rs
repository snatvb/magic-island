use std::cell::Cell;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use slint::fontique_012::fontique;
use slint::fontique_012::fontique::ScriptExt;
use slint::platform::software_renderer::RepaintBufferType;

use magic_island_shared::screen::ScreenRect;

use crate::platform::Monitor;

pub use crate::offscreen::{last_window, redraw_into};

pub const BUNDLED_FAMILY: &str = "Barlow";

const BUNDLED_FONTS: [&[u8]; 3] = [
    include_bytes!("../tests/fixtures/fonts/Barlow-Regular.ttf"),
    include_bytes!("../tests/fixtures/fonts/Barlow-SemiBold.ttf"),
    include_bytes!("../tests/fixtures/fonts/Barlow-Bold.ttf"),
];

const BUNDLED_BOLT_FONT: &[u8] =
    include_bytes!("../tests/fixtures/fonts/NotoSansSymbols2-Bolt.ttf");

thread_local! {
    static NEXT_REPAINT: Cell<RepaintBufferType> = const { Cell::new(RepaintBufferType::NewBuffer) };
}

fn next_repaint() -> RepaintBufferType {
    NEXT_REPAINT.with(|next| next.replace(RepaintBufferType::NewBuffer))
}

static TEST_FONTS: OnceLock<fontique::Collection> = OnceLock::new();

pub fn install() {
    let fonts = TEST_FONTS.get_or_init(bundled_fonts_only).clone();
    if slint::fontique_012::set_shared_collection(fonts).is_ok() {
        crate::offscreen::install(next_repaint);
    }
}

fn bundled_fonts_only() -> fontique::Collection {
    let mut collection = fontique::Collection::new(fontique::CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let text_families: Vec<fontique::FamilyId> = BUNDLED_FONTS
        .into_iter()
        .flat_map(|font| collection.register_fonts(fontique::Blob::new(Arc::new(font)), None))
        .map(|(family, _)| family)
        .collect();
    for (script, _) in fontique::Script::all_samples() {
        collection.append_fallbacks(
            fontique::FallbackKey::new(*script, None),
            text_families.iter().copied(),
        );
    }
    for generic in [
        fontique::GenericFamily::SansSerif,
        fontique::GenericFamily::SystemUi,
        fontique::GenericFamily::UiSansSerif,
    ] {
        collection.append_generic_families(generic, text_families.iter().copied());
    }
    let bolt_families = collection
        .register_fonts(fontique::Blob::new(Arc::new(BUNDLED_BOLT_FONT)), None)
        .into_iter()
        .map(|(family, _)| family);
    collection.set_generic_families(fontique::GenericFamily::Emoji, bolt_families);
    collection
}

pub fn reuse_the_buffer_of_the_next_window() {
    NEXT_REPAINT.with(|next| next.set(RepaintBufferType::ReusedBuffer));
}

pub fn monitor(name: &str, area: ScreenRect, primary: bool) -> Monitor {
    Monitor {
        name: name.to_string(),
        frame: area,
        work_area: area,
        camera: None,
        primary,
    }
}

pub fn render_last_window(width: u32, height: u32) {
    let _ = render_last_window_to_buffer(width, height);
}

pub fn render_last_window_to_buffer(width: u32, height: u32) -> Vec<slint::Rgb8Pixel> {
    let mut buffer = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
    if let Some(window) = last_window() {
        redraw_into(&window, &mut buffer, width, height);
    }
    buffer
}

pub fn advance_time(by: Duration) {
    crate::offscreen::set_virtual_time(crate::offscreen::now() + by);
    slint::platform::update_timers_and_animations();
}

pub fn finish_animations() {
    advance_time(Duration::from_secs(1));
}
