use magic_island_core::limits::LimitKind;

pub(super) fn limit_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5 h".to_string(),
        LimitKind::SevenDay => "Week".to_string(),
        LimitKind::SevenDayModel(name) => format!("Week · {}", capitalised(name)),
        LimitKind::Month => "Month".to_string(),
    }
}

fn capitalised(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}
