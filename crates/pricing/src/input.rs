#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceInputError {
    Negative,
    NotANumber,
    TooLarge,
}

pub const MAX_PRICE: f64 = 10_000.0;

pub const DEFAULT_TIER_THRESHOLD: u64 = 200_000;

pub fn parse_threshold(text: &str) -> Result<u64, PriceInputError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_TIER_THRESHOLD);
    }
    let digits = trimmed.replace(',', "");
    let value = digits
        .parse::<u64>()
        .map_err(|_| PriceInputError::NotANumber)?;
    if value > i64::MAX as u64 {
        return Err(PriceInputError::TooLarge);
    }
    Ok(value)
}

pub fn parse_price_input(text: &str) -> Result<f64, PriceInputError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(0.0);
    }
    let body = trimmed.strip_prefix('$').unwrap_or(trimmed);
    if body.matches(['.', ',']).count() > 1 {
        return Err(PriceInputError::NotANumber);
    }
    let value = body
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| PriceInputError::NotANumber)?;
    if !value.is_finite() {
        return Err(PriceInputError::NotANumber);
    }
    if value < 0.0 {
        return Err(PriceInputError::Negative);
    }
    if value > MAX_PRICE {
        return Err(PriceInputError::TooLarge);
    }
    Ok(value + 0.0)
}

pub fn format_price(value: f64) -> String {
    let text = format!("{value:.4}");
    let without_zeros = text.trim_end_matches('0');
    without_zeros
        .strip_suffix('.')
        .unwrap_or(without_zeros)
        .to_string()
}
