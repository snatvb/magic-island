use crate::PriceTable;

pub fn short_model(prices: &PriceTable, model_id: &str) -> String {
    if let Some(family) = prices.family_of(model_id) {
        return family.to_string();
    }
    model_id
        .rsplit_once('/')
        .map_or_else(|| model_id.to_string(), |(_, tail)| tail.to_string())
}

pub fn model_label(prices: &PriceTable, model_id: &str) -> String {
    match prices.group_of(model_id) {
        Some(name) => name.to_string(),
        None => short_model(prices, model_id),
    }
}

#[cfg(test)]
mod tests;
