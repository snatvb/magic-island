use magic_island_pricing::money::round_to_cents;

const TOKEN_UNITS: [(u64, char); 3] = [(1_000, 'k'), (1_000_000, 'M'), (1_000_000_000, 'B')];

pub(crate) fn token_count(tokens: u64) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    let (unit, suffix) = TOKEN_UNITS
        .into_iter()
        .find(|(unit, _)| rounded_division(tokens, *unit) < 1_000)
        .unwrap_or(TOKEN_UNITS[2]);
    let tenths = rounded_division(tokens.saturating_mul(10), unit);
    if tenths >= 1_000 {
        return format!("{}{suffix}", rounded_division(tokens, unit));
    }
    match tenths % 10 {
        0 => format!("{}{suffix}", tenths / 10),
        digit => format!("{}.{digit}{suffix}", tenths / 10),
    }
}

fn rounded_division(value: u64, by: u64) -> u64 {
    value / by + u64::from(value % by >= by - by / 2)
}

pub(super) fn axis_amount(value: f64, tokens: bool) -> String {
    if tokens {
        token_count(value.max(0.0).round() as u64)
    } else if value == 0.0 {
        "$0".to_string()
    } else if value >= 1.0 && value.fract() == 0.0 {
        format!("${}", thousands(value as u64))
    } else {
        usd(value)
    }
}

pub(super) fn share_value(part: u64, total: u64) -> f64 {
    if total > 0 {
        part as f64 / total as f64 * 100.0
    } else {
        0.0
    }
}

const SMALLEST_SHOWN_PERCENT: f64 = 0.05;

pub(super) fn percent(value: f64) -> String {
    if value > 0.0 && value < SMALLEST_SHOWN_PERCENT {
        return "<0.1 %".to_string();
    }
    format!("{value:.1} %")
}

pub(crate) fn usd(dollars: f64) -> String {
    let rounded = round_to_cents(dollars);
    let sign = if rounded.negative { "-" } else { "" };
    format!("{sign}${}.{:02}", thousands(rounded.whole), rounded.cents)
}

fn thousands(whole: u64) -> String {
    let digits = whole.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
