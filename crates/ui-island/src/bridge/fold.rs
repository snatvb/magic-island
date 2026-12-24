use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use magic_island_island::{IslandSnapshot, SeenMachine, SessionRow};
use magic_island_pricing::money::format_usd;
use magic_island_settings::{Choice, MachinesLook};
use slint::SharedString;

use crate::RowView;

use super::expanded::token_amount;
use super::rows::{RowOptions, icon_of, machine_header, other_note, own_note, row_view};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Folds<'a> {
    flipped: Option<&'a BTreeSet<String>>,
}

impl<'a> Folds<'a> {
    pub fn flipped(rows: &'a BTreeSet<String>) -> Folds<'a> {
        Folds {
            flipped: Some(rows),
        }
    }

    fn is_flipped(self, id: &str) -> bool {
        self.flipped.is_some_and(|rows| rows.contains(id))
    }
}

fn works(row: &SessionRow) -> bool {
    row.running_since.is_some()
}

pub(super) fn working_agents(row: &SessionRow) -> &[SessionRow] {
    if works(row) { &row.children } else { &[] }
}

pub(super) fn working_rows(rows: &[SessionRow]) -> impl Iterator<Item = &SessionRow> {
    rows.iter()
        .filter(|row| works(row))
        .flat_map(|row| std::iter::once(row).chain(&row.children))
}

pub(super) struct PanelRows<'a> {
    pub(super) snapshot: &'a IslandSnapshot,
    pub(super) now: DateTime<Utc>,
    pub(super) options: RowOptions<'a>,
}

impl PanelRows<'_> {
    pub(super) fn views(&self) -> Vec<RowView> {
        let machines = &self.snapshot.machines;
        match machines.split_first() {
            Some((own, others)) if self.options.look == MachinesLook::Groups => {
                let mut views = self.machine_views(None, own, &own_note(own));
                for other in others {
                    let note = other_note(other, self.now);
                    views.extend(self.machine_views(Some(&other.name), other, &note));
                }
                views
            }
            _ => self.folded("", &self.snapshot.rows.iter().collect::<Vec<_>>()),
        }
    }

    fn machine_views(&self, name: Option<&str>, seen: &SeenMachine, note: &str) -> Vec<RowView> {
        let on_machine = |row: &&SessionRow| row.machine.as_deref() == name;
        let rows: Vec<&SessionRow> = self.snapshot.rows.iter().filter(on_machine).collect();
        let header = machine_header(seen, note);
        let open = !self.options.folds.is_flipped(&header.id);
        let mut views = vec![RowView {
            foldable: !rows.is_empty(),
            open,
            ..header
        }];
        if open {
            views.extend(self.folded(&seen.name, &rows));
        }
        views
    }

    fn folded(&self, group: &str, rows: &[&SessionRow]) -> Vec<RowView> {
        if !self.snapshot.rows.iter().any(works) {
            return self.sessions(rows);
        }
        let (working, quiet): (Vec<&SessionRow>, Vec<&SessionRow>) =
            rows.iter().partition(|row| works(row));
        let mut views = self.sessions(&working);
        if quiet.len() < 2 {
            views.extend(self.sessions(&quiet));
            return views;
        }
        let recent = self.recent(format!("//recent/{group}"), &quiet);
        let open = recent.open;
        views.push(recent);
        if open {
            views.extend(self.sessions(&quiet));
        }
        views
    }

    fn sessions(&self, rows: &[&SessionRow]) -> Vec<RowView> {
        rows.iter().flat_map(|row| self.session(row)).collect()
    }

    fn session(&self, row: &SessionRow) -> Vec<RowView> {
        let machine_icon = self.machine_icon(row);
        let open = self.options.folds.is_flipped(&row.id);
        let agents = working_agents(row);
        let has_agents = !agents.is_empty();
        let mut views = vec![RowView {
            machine_icon: machine_icon.clone(),
            foldable: has_agents,
            open: has_agents && open,
            agents: if has_agents {
                format!("+{}", agents.len()).into()
            } else {
                SharedString::default()
            },
            ..row_view(row, false, self.now, self.options)
        }];
        if open {
            views.extend(agents.iter().map(|agent| RowView {
                machine_icon: machine_icon.clone(),
                ..row_view(agent, true, self.now, self.options)
            }));
        }
        views
    }

    fn machine_icon(&self, row: &SessionRow) -> SharedString {
        let machines = &self.snapshot.machines;
        if machines.is_empty() || self.options.look == MachinesLook::Groups {
            return SharedString::default();
        }
        icon_of(row, machines).word().into()
    }

    fn recent(&self, id: String, quiet: &[&SessionRow]) -> RowView {
        let total = if self.options.hovered_row == Some(id.as_str()) {
            token_amount(quiet.iter().map(|row| row.tokens).sum())
        } else {
            format_usd(quiet.iter().map(|row| row.cost_usd).sum())
        };
        RowView {
            name: format!("{} recent", quiet.len()).into(),
            cost: total.into(),
            recent: true,
            foldable: true,
            open: self.options.folds.is_flipped(&id),
            id: id.into(),
            ..RowView::default()
        }
    }
}
