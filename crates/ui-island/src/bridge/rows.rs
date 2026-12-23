use chrono::{DateTime, TimeDelta, Utc};
use magic_island_island::{IslandSnapshot, SeenMachine, SessionRow};
use magic_island_pricing::money::format_usd;
use magic_island_settings::ShareWindow;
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
    fn hovered(&self, row: &SessionRow) -> bool {
        self.hovered_row == Some(row.id.as_str())
    }

    fn share_window_of(&self, row: &SessionRow) -> ShareWindow {
        if self.hovered(row) {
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

const MAX_SUB_ROWS: usize = 3;

pub(super) fn panel_rows(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    options: RowOptions<'_>,
) -> Vec<RowView> {
    let Some((own, others)) = snapshot.machines.split_first() else {
        return session_views(&snapshot.rows, now, options);
    };
    let rows_on = |machine: Option<&str>| {
        let rows = snapshot.rows.iter();
        session_views(
            rows.filter(move |row| row.machine.as_deref() == machine),
            now,
            options,
        )
    };
    let mut views = vec![machine_header(own, &own_note(own))];
    views.extend(rows_on(None));
    for other in others {
        views.push(machine_header(other, &other_note(other, now)));
        views.extend(rows_on(Some(&other.name)));
    }
    views
}

fn session_views<'a>(
    rows: impl IntoIterator<Item = &'a SessionRow>,
    now: DateTime<Utc>,
    options: RowOptions<'_>,
) -> Vec<RowView> {
    rows.into_iter()
        .flat_map(|row| {
            let children = row.children.iter().take(MAX_SUB_ROWS);
            std::iter::once(row_view(row, false, now, options))
                .chain(children.map(move |child| row_view(child, true, now, options)))
        })
        .collect()
}

fn machine_header(machine: &SeenMachine, note: &str) -> RowView {
    RowView {
        id: format!("/{}", machine.name).into(),
        name: machine.name.as_str().into(),
        note: note.into(),
        cost: format_usd(machine.today_usd).into(),
        running: machine.gone_at.is_none(),
        header: true,
        ..RowView::default()
    }
}

fn own_note(machine: &SeenMachine) -> String {
    format!("this machine · {}", work_note(machine))
}

fn other_note(machine: &SeenMachine, now: DateTime<Utc>) -> String {
    machine
        .gone_at
        .map_or_else(|| work_note(machine), |gone_at| offline_note(now - gone_at))
}

fn work_note(machine: &SeenMachine) -> String {
    match machine.running {
        0 => "idle".to_string(),
        running => format!("{running} running"),
    }
}

fn offline_note(passed: TimeDelta) -> String {
    match passed.num_minutes() {
        ..1 => "offline".to_string(),
        minutes @ 1..60 => format!("offline {minutes} min"),
        minutes => format!("offline {} h", minutes / 60),
    }
}

pub fn row_view(
    row: &SessionRow,
    sub: bool,
    now: DateTime<Utc>,
    options: RowOptions<'_>,
) -> RowView {
    let timer = row
        .running_since
        .map_or_else(String::new, |since| format_turn(now - since));
    let cost = if options.hovered(row) {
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
        limit_share: limit_share_text(row.limit_share.of(options.share_window_of(row)))
            .as_str()
            .into(),
        running: sub || row.running_since.is_some(),
        provider: row.provider.key().into(),
        sub,
        header: false,
        note: SharedString::default(),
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
