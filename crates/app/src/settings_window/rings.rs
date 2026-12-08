use std::rc::Rc;

use magic_island_core::color::Rgb;
use magic_island_core::settings::{Choice, DEFAULT_LIMIT_COLORS, LimitColors, RingStyle, labels};
use slint::{Color, SharedString};

use super::choices::options_model;
use super::{SettingsPanel, state};
use crate::config;
use crate::ring_palette;
use crate::{AppWindow, SettingsState};

#[derive(Clone, Copy)]
pub(super) enum RingSlot {
    OnPace,
    LittleLeft,
    OverPace,
    AlmostOut,
}

impl RingSlot {
    const ALL: [RingSlot; 4] = [
        RingSlot::OnPace,
        RingSlot::LittleLeft,
        RingSlot::OverPace,
        RingSlot::AlmostOut,
    ];

    fn from_index(index: i32) -> Option<RingSlot> {
        let position = usize::try_from(index).ok()?;
        Self::ALL.get(position).copied()
    }

    fn field(self, colors: &mut LimitColors) -> &mut Rgb {
        match self {
            RingSlot::OnPace => &mut colors.on_pace,
            RingSlot::LittleLeft => &mut colors.little_left,
            RingSlot::OverPace => &mut colors.over_pace,
            RingSlot::AlmostOut => &mut colors.almost_out,
        }
    }
}

fn style_at(index: i32) -> RingStyle {
    u8::try_from(index).map_or(RingStyle::default(), |known| {
        RingStyle::from_index_or(known, RingStyle::default())
    })
}

fn slot_view(rgb: Rgb) -> (Color, SharedString) {
    (ring_palette::to_slint(rgb), rgb.to_hex().into())
}

fn show_colors(state: &SettingsState<'_>, colors: LimitColors) {
    let (color, hex) = slot_view(colors.on_pace);
    state.set_limit_on_pace(color);
    state.set_limit_on_pace_hex(hex);
    let (color, hex) = slot_view(colors.little_left);
    state.set_limit_little_left(color);
    state.set_limit_little_left_hex(hex);
    let (color, hex) = slot_view(colors.over_pace);
    state.set_limit_over_pace(color);
    state.set_limit_over_pace_hex(hex);
    let (color, hex) = slot_view(colors.almost_out);
    state.set_limit_almost_out(color);
    state.set_limit_almost_out_hex(hex);
}

impl SettingsPanel {
    pub(super) fn bind_rings(self: &Rc<Self>, window: &AppWindow) {
        state(window).set_ring_style_options(options_model(labels::<RingStyle>()));
        self.show_rings(window);
        let for_style = Rc::clone(self);
        state(window).on_ring_style_chosen(move |index| {
            for_style.choose_ring_style(style_at(index));
        });
        let for_edit = Rc::clone(self);
        state(window).on_ring_edited(move |index, color| {
            for_edit.ring_edited(index, color);
        });
        let for_hex = Rc::clone(self);
        state(window).on_ring_hex_entered(move |index, text| {
            for_hex.ring_hex_entered(index, &text);
        });
    }

    fn choose_ring_style(&self, style: RingStyle) {
        {
            let mut settings = self.settings.borrow_mut();
            settings.ring_style = Some(style);
            if style == RingStyle::Custom && settings.limit_colors.is_none() {
                settings.limit_colors = Some(DEFAULT_LIMIT_COLORS);
            }
        }
        self.commit_rings();
    }

    fn ring_edited(&self, index: i32, color: Color) {
        let Some(slot) = RingSlot::from_index(index) else {
            return;
        };
        self.edit_limit(slot, ring_palette::from_slint(color));
    }

    fn ring_hex_entered(&self, index: i32, text: &str) {
        let (Some(slot), Some(rgb)) = (RingSlot::from_index(index), Rgb::from_hex(text)) else {
            return;
        };
        self.edit_limit(slot, rgb);
    }

    fn edit_limit(&self, slot: RingSlot, rgb: Rgb) {
        {
            let mut settings = self.settings.borrow_mut();
            let colors = settings.limit_colors.get_or_insert(DEFAULT_LIMIT_COLORS);
            *slot.field(colors) = rgb;
        }
        self.commit_rings();
    }

    fn commit_rings(&self) {
        let settings = self.settings.borrow();
        let style = settings.ring_style.unwrap_or_default();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_rings(path, style, settings.limit_colors.as_ref()));
        match saved {
            Some(Err(error)) => self.set_status(&format!("Not saved: {error}"), false),
            _ => self.set_status("✓ Saved", true),
        }
        let palette = ring_palette::for_settings(&settings);
        if let Some(island) = self.island.upgrade() {
            ring_palette::apply(&island, &palette);
        }
        if let Some(window) = self.shown() {
            self.show_rings(&window);
        }
    }

    fn show_rings(&self, window: &AppWindow) {
        let settings = self.settings.borrow();
        let style = settings.ring_style.unwrap_or_default();
        let state = state(window);
        state.set_ring_style(i32::from(style.index()));
        state.set_ring_custom(style == RingStyle::Custom);
        show_colors(
            &state,
            settings.limit_colors.unwrap_or(DEFAULT_LIMIT_COLORS),
        );
        ring_palette::apply_to_app(window, &ring_palette::for_settings(&settings));
    }
}

#[cfg(test)]
mod tests {
    use super::RingSlot;

    #[test]
    fn a_color_index_selects_a_slot_only_inside_the_four_slots() {
        let cases = [(-1, false), (0, true), (3, true), (4, false), (99, false)];
        for (index, has_slot) in cases {
            assert_eq!(
                RingSlot::from_index(index).is_some(),
                has_slot,
                "index {index}",
            );
        }
    }
}
