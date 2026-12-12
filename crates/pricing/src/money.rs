pub struct Cents {
    pub negative: bool,
    pub whole: u64,
    pub cents: u64,
}

const FLOAT_NOISE_DIGITS: f64 = 1e6;

pub fn round_to_cents(dollars: f64) -> Cents {
    let scaled = (dollars * 100.0 * FLOAT_NOISE_DIGITS).round() / FLOAT_NOISE_DIGITS;
    let total = scaled.round();
    let magnitude = total.abs() as u64;
    Cents {
        negative: total < 0.0,
        whole: magnitude / 100,
        cents: magnitude % 100,
    }
}

pub fn format_usd(dollars: f64) -> String {
    let rounded = round_to_cents(dollars);
    let sign = if rounded.negative { "-" } else { "" };
    format!("{sign}${}.{:02}", rounded.whole, rounded.cents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_has_two_decimals() {
        assert_eq!(format_usd(0.0), "$0.00");
    }

    #[test]
    fn negative_zero_from_an_empty_sum_has_no_sign() {
        let empty: f64 = std::iter::empty::<f64>().sum();
        assert_eq!(format_usd(empty), "$0.00");
    }

    #[test]
    fn a_tiny_negative_amount_shows_zero_without_sign() {
        assert_eq!(format_usd(-0.004), "$0.00");
    }

    #[test]
    fn pads_single_decimal() {
        assert_eq!(format_usd(1234.5), "$1234.50");
    }

    #[test]
    fn half_a_cent_rounds_away_from_zero_as_written_in_decimal() {
        for (dollars, shown) in [
            (0.005, "$0.01"),
            (2.675, "$2.68"),
            (1.005, "$1.01"),
            (1000.005, "$1000.01"),
            (5610.205, "$5610.21"),
            (999.995, "$1000.00"),
            (-0.005, "-$0.01"),
            (-2.675, "-$2.68"),
            (0.0049999, "$0.00"),
        ] {
            assert_eq!(format_usd(dollars), shown, "{dollars}");
        }
    }
}
