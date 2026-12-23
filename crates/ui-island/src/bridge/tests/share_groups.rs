use super::share_flip::{NOW, hovered, labels};
use super::*;

#[test]
fn models_take_shades_of_their_agent_and_stand_in_the_order_of_the_agent_ring() {
    let mut snapshot = ring_snapshot(&[], &[("Claude", 60.0), ("OpenCode", 40.0)]);
    snapshot.week_models = vec![
        model_share(Provider::OpenCode, "qwen", 40.0, 0),
        claude_share("opus", 35.0, 0),
        claude_share("haiku", 25.0, 0),
    ];
    let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    let legend: Vec<(&str, (u8, u8, u8))> = view
        .model_legend
        .iter()
        .map(|entry| (entry.label.as_str(), entry.colour))
        .collect();
    assert_eq!(
        legend,
        [
            ("opus", (0xe0, 0x7a, 0x4f)),
            ("haiku", (0xfe, 0xab, 0x8a)),
            ("qwen", (0x0a, 0x84, 0xff)),
        ]
    );
}

#[test]
fn the_smallest_named_row_becomes_other_in_its_own_place() {
    let mut snapshot = ring_snapshot(&[], &[]);
    snapshot.week_models = vec![
        claude_share("opus", 9.0, 10),
        model_share(Provider::OpenCode, "qwen", 4.0, 10),
        model_share(Provider::OpenCode, "glm", 3.0, 10),
        claude_share("haiku", 1.0, 10),
        model_share(Provider::OpenCode, "free", 0.0, 1000),
    ];
    let plain = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
    assert_eq!(
        labels(&plain.model_legend),
        ["opus", "haiku", "qwen", "glm"]
    );
    let view = hovered(ShareRings::Money).expanded(&snapshot, utc(NOW));
    assert_eq!(labels(&view.model_legend), ["opus", "Other", "qwen", "glm"]);
    assert_eq!(view.model_legend[1].amount, "1.0k");
    assert_eq!(view.model_legend[1].colour, OTHER_COLOUR);
}
