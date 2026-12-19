use slint::SharedString;

use crate::UsageType;
use crate::usage_window::breakdown::SourceRow;
use crate::usage_window::palette::Palette;

use super::rows::split_rows;
use super::{token_count, usd};

#[derive(Debug, PartialEq)]
pub(super) struct RowTip {
    pub(super) label: SharedString,
    pub(super) amount: SharedString,
    pub(super) types: Vec<UsageType>,
}

pub(super) fn row_tip(row: &SourceRow, tokens: bool, palette: &Palette) -> Option<RowTip> {
    let types = split_rows(&row.split, tokens, palette);
    if types.is_empty() {
        return None;
    }
    let amount = if tokens {
        token_count(row.processed_tokens)
    } else {
        usd(row.usd)
    };
    Some(RowTip {
        label: SharedString::from(row.label.as_str()),
        amount: SharedString::from(amount.as_str()),
        types,
    })
}
