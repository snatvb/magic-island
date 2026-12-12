use magic_island_domain::limits::LimitKind;

use crate::bridge::capitalised;

pub(super) fn limit_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5 h".to_string(),
        LimitKind::SevenDay => "Week".to_string(),
        LimitKind::SevenDayModel(name) => format!("Week · {}", capitalised(name)),
        LimitKind::Month => "Month".to_string(),
    }
}
