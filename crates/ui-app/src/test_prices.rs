use magic_island_pricing::PriceTable;

const TABLE: &str = r#"{
  "models": {
    "acme-large":     { "input": 4.0,  "output": 20.0, "cache_read": 0.20,  "cache_write_5m": 5.0,   "cache_write_1h": 8.0,  "fast_multiplier": 2.0 },
    "acme-large-old": { "input": 5.0,  "output": 25.0, "cache_read": 0.50,  "cache_write_5m": 6.25,  "cache_write_1h": 10.0 },
    "acme-medium":    { "input": 2.0,  "output": 10.0, "cache_read": 0.10,  "cache_write_5m": 2.5,   "cache_write_1h": 4.0 },
    "acme-small":     { "input": 0.10, "output": 0.50, "cache_read": 0.01,  "cache_write_5m": 0.125, "cache_write_1h": 0.20,
                        "long_context": { "above_prompt_tokens": 100000, "input": 0.50, "output": 2.50,
                                          "cache_read": 0.05, "cache_write_5m": 0.625, "cache_write_1h": 1.0 } }
  },
  "families": { "large": "acme-large", "medium": "acme-medium", "small": "acme-small" },
  "free": ["<synthetic>"]
}"#;

pub fn test_prices() -> PriceTable {
    PriceTable::from_json(TABLE).expect("the test price table parses")
}
