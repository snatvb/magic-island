pub fn format_usd(dollars: f64) -> String {
    format!("${dollars:.2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_has_two_decimals() {
        assert_eq!(format_usd(0.0), "$0.00");
    }

    #[test]
    fn pads_single_decimal() {
        assert_eq!(format_usd(1234.5), "$1234.50");
    }
}
