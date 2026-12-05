use crate::pricing::PriceTable;

pub fn short_model(prices: &PriceTable, model_id: &str) -> String {
    if let Some(family) = prices.family_of(model_id) {
        return family.to_string();
    }
    model_id
        .rsplit_once('/')
        .map_or_else(|| model_id.to_string(), |(_, tail)| tail.to_string())
}

#[cfg(test)]
mod tests;
