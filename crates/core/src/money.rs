pub fn format_usd(dollars: f64) -> String {
    let rounds_to_zero_cents = (dollars * 100.0).round() == 0.0;
    let shown = if rounds_to_zero_cents { 0.0 } else { dollars };
    format!("${shown:.2}")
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
}
