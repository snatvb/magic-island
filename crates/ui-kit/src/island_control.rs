use magic_island_settings::{GrokName, HiddenLimits, LimitPalette, Position, Settings};
use slint::SharedString;

pub trait IslandControl {
    fn set_font_family(&self, family: SharedString);
    fn font_family(&self) -> Option<SharedString>;
    fn apply_size(&self, settings: &Settings);
    fn place(&self, position: &Position);
    fn set_hidden_limits(&self, hidden: HiddenLimits);
    fn redraw_collapsed(&self);
    fn redraw_rings(&self);
    fn apply_palette(&self, palette: &LimitPalette);
    fn apply_grok_name(&self, grok_name: GrokName);
}
