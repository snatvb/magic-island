use std::rc::Rc;

use magic_island_core::color::Rgb;
use magic_island_core::settings::{
    Choice, DEFAULT_LIMIT_COLORS, DEFAULT_OVERRUN_COLOR, LimitColors, RingStyle, Settings, labels,
};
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
    Overrun,
}

impl RingSlot {
    const ALL: [RingSlot; 5] = [
        RingSlot::OnPace,
        RingSlot::LittleLeft,
        RingSlot::OverPace,
        RingSlot::AlmostOut,
        RingSlot::Overrun,
    ];

    fn from_index(index: i32) -> Option<RingSlot> {
        let position = usize::try_from(index).ok()?;
        Self::ALL.get(position).copied()
    }

    fn field(self, settings: &mut Settings) -> &mut Rgb {
        match self {
            RingSlot::OnPace => &mut risk_colors(settings).on_pace,
            RingSlot::LittleLeft => &mut risk_colors(settings).little_left,
            RingSlot::OverPace => &mut risk_colors(settings).over_pace,
            RingSlot::AlmostOut => &mut risk_colors(settings).almost_out,
            RingSlot::Overrun => settings.overrun_color.get_or_insert(DEFAULT_OVERRUN_COLOR),
        }
    }
}

fn risk_colors(settings: &mut Settings) -> &mut LimitColors {
    settings.limit_colors.get_or_insert(DEFAULT_LIMIT_COLORS)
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
    state.set_limit_colors_changed(colors != DEFAULT_LIMIT_COLORS);
}

fn show_overrun(state: &SettingsState<'_>, overrun: Option<Rgb>) {
    let (color, hex) = slot_view(overrun.unwrap_or(DEFAULT_OVERRUN_COLOR));
    state.set_limit_overrun(color);
    state.set_limit_overrun_hex(hex);
    state.set_overrun_changed(overrun.is_some_and(|color| color != DEFAULT_OVERRUN_COLOR));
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
        let for_colors_reset = Rc::clone(self);
        state(window).on_limit_colors_reset(move || {
            for_colors_reset.reset_limit_colors();
        });
        let for_overrun_reset = Rc::clone(self);
        state(window).on_overrun_reset(move || {
            for_overrun_reset.reset_overrun();
        });
    }

    fn reset_limit_colors(&self) {
        self.settings.borrow_mut().limit_colors = Some(DEFAULT_LIMIT_COLORS);
        self.commit_rings();
    }

    fn reset_overrun(&self) {
        self.settings.borrow_mut().overrun_color = None;
        self.commit_rings();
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
        *slot.field(&mut self.settings.borrow_mut()) = rgb;
        self.commit_rings();
    }

    fn commit_rings(&self) {
        let settings = self.settings.borrow();
        let saved = self
            .settings_file
            .as_deref()
            .map(|path| config::save_rings(path, &settings));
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
        show_overrun(&state, settings.overrun_color);
        ring_palette::apply_to_app(window, &ring_palette::for_settings(&settings));
    }
}

#[cfg(test)]
mod tests {
    use super::RingSlot;

    #[test]
    fn a_color_index_selects_a_slot_only_inside_the_five_slots() {
        let cases = [(-1, false), (0, true), (4, true), (5, false), (99, false)];
        for (index, has_slot) in cases {
            assert_eq!(
                RingSlot::from_index(index).is_some(),
                has_slot,
                "index {index}",
            );
        }
    }
}
