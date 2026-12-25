use std::cmp::Reverse;

use super::machines::MachineShare;
use super::rows::amounts;
use super::share_value;
use crate::UsageAgent;
use magic_island_settings::Choice;

#[cfg(test)]
mod tests;

const MOST_FOLDED_CELLS: usize = 4;

pub(super) struct MachineCells {
    pub(super) machines: Vec<UsageAgent>,
    pub(super) rest: Option<UsageAgent>,
    pub(super) can_be_folded: bool,
}

pub(super) fn machine_cells(
    mut shares: Vec<MachineShare>,
    tokens: bool,
    is_unfolded: bool,
) -> MachineCells {
    if tokens {
        shares.sort_by_key(|share| Reverse(share.processed_tokens));
    } else {
        shares.sort_by(|one, other| other.usd.total_cmp(&one.usd));
    }
    let all = Sum::of(&shares);
    let is_foldable = shares.len() > MOST_FOLDED_CELLS;
    let shown = if is_foldable && !is_unfolded {
        MOST_FOLDED_CELLS - 1
    } else {
        shares.len()
    };
    let (shown, rest) = shares.split_at(shown);
    MachineCells {
        machines: shown
            .iter()
            .map(|share| machine_cell(share, &all, tokens))
            .collect(),
        rest: (!rest.is_empty()).then(|| UsageAgent {
            name: slint::format!("{} more", rest.len()),
            ..Sum::of(rest).amounts_in(&all, tokens)
        }),
        can_be_folded: is_foldable && is_unfolded,
    }
}

fn machine_cell(share: &MachineShare, all: &Sum, tokens: bool) -> UsageAgent {
    UsageAgent {
        name: share.machine.name.as_str().into(),
        machine_icon: share.machine.icon.word().into(),
        ..Sum::of(std::slice::from_ref(share)).amounts_in(all, tokens)
    }
}

struct Sum {
    usd: f64,
    processed_tokens: u64,
}

impl Sum {
    fn of(shares: &[MachineShare]) -> Sum {
        Sum {
            usd: shares.iter().map(|share| share.usd).sum(),
            processed_tokens: shares
                .iter()
                .map(|share| share.processed_tokens)
                .fold(0, u64::saturating_add),
        }
    }

    fn amounts_in(&self, all: &Sum, tokens: bool) -> UsageAgent {
        let percent = if tokens {
            share_value(self.processed_tokens, all.processed_tokens)
        } else if all.usd > 0.0 {
            self.usd / all.usd * 100.0
        } else {
            0.0
        };
        amounts(self.usd, self.processed_tokens, percent, tokens)
    }
}
