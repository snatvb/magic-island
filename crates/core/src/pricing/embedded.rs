use super::PriceTable;

impl PriceTable {
    pub fn embedded() -> PriceTable {
        Self::from_json(include_str!("../../prices/claude.json"))
            .expect("prices/claude.json must be valid")
    }
}
