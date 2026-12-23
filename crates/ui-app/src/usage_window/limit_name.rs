use magic_island_domain::limits::LimitKind;

use magic_island_ui_kit::limit_text::capitalised;

pub(super) fn limit_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5 h".to_string(),
        LimitKind::SevenDay => "Week".to_string(),
        LimitKind::FiveHourModel(name) => format!("5 h · {}", capitalised(name)),
        LimitKind::SevenDayModel(name) => format!("Week · {}", capitalised(name)),
        LimitKind::Month => "Month".to_string(),
        LimitKind::MonthPool(pool) => format!("Month · {}", capitalised(pool)),
    }
}
