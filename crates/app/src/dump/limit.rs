use magic_island_core::limits::LimitKind;

pub(super) fn kind_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "five-hour".to_string(),
        LimitKind::SevenDay => "seven-day".to_string(),
        LimitKind::SevenDayModel(model) => format!("seven-day:{model}"),
        LimitKind::Month => "month".to_string(),
    }
}
