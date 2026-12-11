use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::island::SessionRow;
use magic_island_core::money::format_usd;
use magic_island_core::settings::ShareWindow;
use slint::{ModelRc, SharedString};

use crate::RowView;

use super::expanded::{speed_amount, token_amount};

#[cfg(test)]
mod tests;

const MIN_SHOWN_LIMIT_SHARE: f64 = 0.1;
const WHOLE_LIMIT_SHARE_FROM: f64 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowOptions<'a> {
    pub show_speed: bool,
    pub share_window: ShareWindow,
    pub hovered_row: Option<&'a str>,
}

impl RowOptions<'_> {
    fn hovered(&self, row: &SessionRow, sub: bool) -> bool {
        !sub && self.hovered_row == Some(row.id.as_str())
    }

    fn share_window_of(&self, row: &SessionRow, sub: bool) -> ShareWindow {
        if self.hovered(row, sub) {
            self.share_window.other()
        } else {
            self.share_window
        }
    }
}

pub fn format_turn(elapsed: TimeDelta) -> String {
    let seconds = elapsed.num_seconds().max(0);
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub(super) const MAX_SUB_ROWS: usize = 3;

pub fn row_view(
    row: &SessionRow,
    sub: bool,
    now: DateTime<Utc>,
    options: RowOptions<'_>,
) -> RowView {
    let timer = row
        .running_since
        .map_or_else(String::new, |since| format_turn(now - since));
    let cost = if options.hovered(row, sub) {
        token_amount(row.tokens)
    } else {
        format_usd(row.cost_usd)
    };
    RowView {
        id: row.id.as_str().into(),
        name: row.name.as_str().into(),
        model: row.model.as_str().into(),
        cost: cost.as_str().into(),
        speed: if options.show_speed {
            row.tokens_per_second
                .map_or_else(String::new, speed_amount)
                .as_str()
                .into()
        } else {
            SharedString::default()
        },
        timer: timer.as_str().into(),
        limit_share: limit_share_text(row.limit_share.of(options.share_window_of(row, sub)))
            .as_str()
            .into(),
        running: sub || row.running_since.is_some(),
        provider: row.provider.key().into(),
        sub,
        cost_glyphs: ModelRc::default(),
        speed_glyphs: ModelRc::default(),
        share_glyphs: ModelRc::default(),
    }
}

fn limit_share_text(percent: Option<f64>) -> String {
    let Some(percent) = percent.filter(|percent| *percent >= MIN_SHOWN_LIMIT_SHARE) else {
        return String::new();
    };
    let tenths = (percent * 10.0).round() / 10.0;
    if tenths < WHOLE_LIMIT_SHARE_FROM {
        format!("{tenths:.1}%")
    } else {
        format!("{percent:.0}%")
    }
}
