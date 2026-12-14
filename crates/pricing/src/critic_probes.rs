use crate::groups::{ModelGroups, PriceSettings};
use crate::{PriceLookup, PriceTable, TokenUsage};

fn table() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"gpt-a":{"input":1.0,"output":2.0},"gpt-b":{"input":3.0,"output":4.0,"long_context":{"above_prompt_tokens":100000,"input":5.0}}},"families":{},"free":["free-model"]}"#,
    )
    .unwrap()
}

fn grouped(groups: &[(&str, &[&str])]) -> PriceSettings {
    PriceSettings {
        groups: groups
            .iter()
            .map(|(name, members)| {
                (
                    (*name).to_string(),
                    members.iter().map(|id| id.to_string()).collect(),
                )
            })
            .collect(),
        ..PriceSettings::default()
    }
}

fn local_group() -> PriceSettings {
    let mut settings = grouped(&[("local", &["gpt-a", "gpt-b"])]);
    settings.prices.insert(
        "local".to_string(),
        crate::ModelPrice {
            input: 10.0,
            output: 20.0,
            ..crate::ModelPrice::default()
        }
        .into(),
    );
    settings
}

#[test]
fn critic_invalid_group_names_are_rejected() {
    let mut table = table();
    table.set_price_settings(grouped(&[("", &["m"]), ("a/b", &["n"]), ("ok", &["o"])]));
    assert_eq!(
        table.group_of("m"),
        None,
        "an empty name must not own a member"
    );
    assert_eq!(
        table.group_of("n"),
        None,
        "a name with a slash must not own a member"
    );
    assert_eq!(table.group_of("o"), Some("ok"));
}

#[test]
fn critic_group_names_are_offered_models() {
    let mut table = table();
    table.set_price_settings(grouped(&[("local", &["gpt-a"])]));
    let offered = table.offered_models(Vec::<String>::new());
    assert!(offered.contains("local"), "{offered:?}");
}

#[test]
fn critic_a_group_of_only_broken_members_has_no_name() {
    let mut table = table();
    table.set_price_settings(grouped(&[("g", &["", "free-model"])]));
    assert_eq!(
        table.group_names().count(),
        0,
        "a dead group must not be named"
    );
    assert!(table.group_members("g").next().is_none());
}

#[test]
fn critic_a_broken_member_leaves_the_rest_priced() {
    let mut table = table();
    let mut settings = local_group();
    settings
        .groups
        .get_mut("local")
        .unwrap()
        .extend(["".to_string(), "free-model".to_string()]);
    table.set_price_settings(settings);
    match table.lookup("gpt-a", &TokenUsage::default()) {
        PriceLookup::Priced { price, .. } => {
            assert!((price.input - 10.0).abs() < 1e-9, "{price:?}");
        }
        other => panic!("expected a price, got {other:?}"),
    }
    assert_eq!(table.group_of("gpt-b"), Some("local"));
    let _ = ModelGroups::default();
}
