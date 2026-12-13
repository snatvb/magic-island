use super::link_grid::*;
use super::*;

const LINKED_OPUS: &str = "[prices.\"m\"]\nsame_as = \"claude-opus-5-5\"\n";
const COPY_OPUS: &str = "[prices.\"m\"]\ninput = 5.0\noutput = 20.0\ncache_read = 0.2\ncache_write_5m = 5.0\ncache_write_1h = 8.0\nbased_on = \"claude-opus-5-5\"\n";
const M_LINKED_X: &str = "[prices.\"m\"]\nsame_as = \"x\"\n[prices.\"x\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n";
const CHAIN_M_B_C: &str = "[prices.\"m\"]\nsame_as = \"b\"\n[prices.\"b\"]\nsame_as = \"c\"\n[prices.\"c\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n";

pub(super) struct Cell {
    pub(super) name: &'static str,
    pub(super) file: &'static str,
    pub(super) models: &'static [&'static str],
    pub(super) run: fn(&mut Case),
}

pub(super) fn cells() -> Vec<Cell> {
    vec![
        Cell {
            name: "linked-valid-edit",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.edit("m", 0, "5");
                case.expect_disk("m", &custb(price(5.0, 20.0, 0.2, 5.0, 8.0), OPUS));
                case.expect_tag("m", "custom");
                case.expect_tone("m", TagTone::Own);
                case.expect_relink("m", true);
                case.expect_fields("m", ["5", "20", "0.2", "5", "8"]);
                case.expect_line("m", "My price: $5 input · $20 output");
            },
        },
        Cell {
            name: "linked-valid-edit-last-field",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.edit("m", 4, "10");
                case.expect_disk("m", &custb(price(4.0, 20.0, 0.2, 5.0, 10.0), OPUS));
            },
        },
        Cell {
            name: "linked-invalid-edit-breaks-on-disk",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.edit("m", 0, "abc");
                case.expect_disk("m", &custb(price(4.0, 20.0, 0.2, 5.0, 8.0), OPUS));
                case.expect_tag("m", "custom");
                case.expect_tone("m", TagTone::Own);
                case.expect_relink("m", true);
                case.expect_fields("m", ["abc", "20", "0.2", "5", "8"]);
                case.expect_error(
                    "m",
                    "Input: not a number; the last valid price stays in use",
                );
            },
        },
        Cell {
            name: "linked-invalid-plus-valid-edit",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.edit("m", 4, "10");
                case.edit("m", 0, "abc");
                case.expect_disk("m", &custb(price(4.0, 20.0, 0.2, 5.0, 10.0), OPUS));
                case.expect_error(
                    "m",
                    "Input: not a number; the last valid price stays in use",
                );
            },
        },
        Cell {
            name: "linked-tier-on",
            file: "[prices.\"m\"]\nsame_as = \"claude-haiku-5-5\"\n",
            models: &["m"],
            run: |case| {
                case.panel.tier_toggle(case.index("m") as i32, true);
                case.expect_disk("m", &haiku_copy(100_000, 0.5));
                case.expect_tag("m", "custom");
                case.expect_tone("m", TagTone::Own);
            },
        },
        Cell {
            name: "linked-tier-off",
            file: "[prices.\"m\"]\nsame_as = \"claude-haiku-5-5\"\n",
            models: &["m"],
            run: |case| {
                case.panel.tier_toggle(case.index("m") as i32, false);
                case.expect_disk("m", &custb(price(0.1, 0.5, 0.01, 0.125, 0.2), HAIKU));
            },
        },
        Cell {
            name: "linked-threshold-edit",
            file: "[prices.\"m\"]\nsame_as = \"claude-haiku-5-5\"\n",
            models: &["m"],
            run: |case| {
                case.tier_edit("m", 0, "150000");
                case.expect_disk("m", &haiku_copy(150_000, 0.5));
            },
        },
        Cell {
            name: "linked-tier-field-edit",
            file: "[prices.\"m\"]\nsame_as = \"claude-haiku-5-5\"\n",
            models: &["m"],
            run: |case| {
                case.tier_edit("m", 1, "9");
                case.expect_disk("m", &haiku_copy(100_000, 9.0));
            },
        },
        Cell {
            name: "linked-source-builtin",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.source("m", PriceSource::BuiltIn);
                case.expect_disk_gone("m");
                case.expect_source("m", PriceSource::BuiltIn);
            },
        },
        Cell {
            name: "linked-off-on-again",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.source("m", PriceSource::BuiltIn);
                case.source("m", PriceSource::Custom);
                case.expect_disk("m", &cust(0.0, 0.0, 0.0, 0.0, 0.0));
                case.expect_source("m", PriceSource::Custom);
                case.expect_tag("m", "custom");
                case.expect_fields("m", ["0"; FIELDS]);
            },
        },
        Cell {
            name: "copy-edited-off-on-again",
            file: COPY_OPUS,
            models: &["m"],
            run: |case| {
                case.source("m", PriceSource::BuiltIn);
                case.source("m", PriceSource::Custom);
                case.expect_disk("m", &cust(0.0, 0.0, 0.0, 0.0, 0.0));
                case.expect_source("m", PriceSource::Custom);
                case.expect_tag("m", "custom");
                case.expect_fields("m", ["0"; FIELDS]);
            },
        },
        Cell {
            name: "linked-segment-custom-keeps-origin",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.source("m", PriceSource::Custom);
                case.expect_disk("m", &custb(price(4.0, 20.0, 0.2, 5.0, 8.0), OPUS));
                case.expect_source("m", PriceSource::Custom);
                case.expect_relink("m", true);
            },
        },
        Cell {
            name: "linked-x-edited-refreshes",
            file: M_LINKED_X,
            models: &["m"],
            run: |case| {
                case.edit("x", 0, "9");
                case.expect_fields("m", ["9", "2", "", "", ""]);
                case.expect_line("m", "Same as x: $9 input · $2 output");
                case.expect_disk("m", &lnk("x"));
                case.expect_events(1);
            },
        },
        Cell {
            name: "linked-x-removed",
            file: M_LINKED_X,
            models: &["m"],
            run: |case| {
                case.panel.remove_model(case.index("x") as i32);
                case.settle();
                case.expect_disk_gone("x");
                case.expect_disk("m", &lnk("x"));
                case.expect_fields("m", ["0"; FIELDS]);
                case.expect_line("m", "Same as x: no price found, counted as $0");
                case.expect_tag("m", "= x");
                case.expect_tone("m", TagTone::Warn);
            },
        },
        Cell {
            name: "linked-pick-same-again",
            file: LINKED_OPUS,
            models: &["m"],
            run: |case| {
                case.pick("m", OPUS);
                case.expect_disk("m", &lnk(OPUS));
                case.expect_tag("m", "= claude-opus-5-5");
                case.expect_tone("m", TagTone::Link);
            },
        },
        Cell {
            name: "custom-pick-x",
            file: "[prices.\"m\"]\ninput = 3.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
            models: &["m"],
            run: |case| {
                case.pick("m", OPUS);
                case.expect_disk("m", &lnk(OPUS));
                case.expect_tag("m", "= claude-opus-5-5");
                case.expect_tone("m", TagTone::Link);
                case.expect_fields("m", ["4", "20", "0.2", "5", "8"]);
                case.expect_line("m", "Same as claude-opus-5-5: $4 input · $20 output");
            },
        },
        Cell {
            name: "copy-edited-relink",
            file: COPY_OPUS,
            models: &["m"],
            run: |case| {
                case.panel.relink(case.index("m") as i32);
                case.expect_disk("m", &lnk(OPUS));
                case.expect_tag("m", "= claude-opus-5-5");
                case.expect_tone("m", TagTone::Link);
                case.expect_relink("m", false);
                case.expect_fields("m", ["4", "20", "0.2", "5", "8"]);
            },
        },
        Cell {
            name: "copy-edited-segment-custom-keeps-origin",
            file: COPY_OPUS,
            models: &["m"],
            run: |case| {
                case.source("m", PriceSource::Custom);
                case.expect_disk("m", &custb(price(5.0, 20.0, 0.2, 5.0, 8.0), OPUS));
                case.expect_tag("m", "custom");
                case.expect_relink("m", true);
            },
        },
        Cell {
            name: "copy-edited-invalid-edit-keeps-disk",
            file: COPY_OPUS,
            models: &["m"],
            run: |case| {
                case.edit("m", 0, "abc");
                case.expect_disk("m", &custb(price(5.0, 20.0, 0.2, 5.0, 8.0), OPUS));
                case.expect_error(
                    "m",
                    "Input: not a number; the last valid price stays in use",
                );
            },
        },
        Cell {
            name: "added-pick-x",
            file: "session_filters = []\n",
            models: &[],
            run: |case| {
                case.panel.add_model("gateway/team-model");
                case.pick("gateway/team-model", OPUS);
                case.expect_disk("gateway/team-model", &lnk(OPUS));
                case.expect_tag("gateway/team-model", "= claude-opus-5-5");
                case.expect_tone("gateway/team-model", TagTone::Link);
                case.expect_events(1);
            },
        },
        Cell {
            name: "added-row-is-custom",
            file: "session_filters = []\n",
            models: &[],
            run: |case| {
                case.panel.add_model("gateway/team-model");
                case.expect_source("gateway/team-model", PriceSource::Custom);
                case.expect_tag("gateway/team-model", "custom");
                case.expect_tone("gateway/team-model", TagTone::Own);
            },
        },
        Cell {
            name: "builtin-segment-custom",
            file: "session_filters = []\n",
            models: &["claude-opus-5-5"],
            run: |case| {
                case.source("claude-opus-5-5", PriceSource::Custom);
                case.expect_disk("claude-opus-5-5", &cust(4.0, 20.0, 0.2, 5.0, 8.0));
                case.expect_source("claude-opus-5-5", PriceSource::Custom);
                case.expect_tag("claude-opus-5-5", "custom");
            },
        },
        Cell {
            name: "builtin-custom-then-pick",
            file: "session_filters = []\n",
            models: &["claude-opus-5-5"],
            run: |case| {
                case.source("claude-opus-5-5", PriceSource::Custom);
                case.pick("claude-opus-5-5", "claude-haiku-5-5");
                case.expect_disk("claude-opus-5-5", &lnk("claude-haiku-5-5"));
            },
        },
        Cell {
            name: "dropdown-options",
            file: LINKED_OPUS,
            models: &["m", "claude-sonnet-5-5", "qwen3.8-flash-next"],
            run: |case| {
                case.expect(
                    "options",
                    [
                        "claude-fable-5-2",
                        "claude-haiku-5-5",
                        "claude-opus-5",
                        "claude-opus-5-5",
                        "claude-sonnet-5",
                        "claude-sonnet-5-5",
                        "gpt-5.3-codex",
                        "gpt-6.1-sol",
                        "gpt-6.2-sol",
                    ]
                    .map(String::from)
                    .to_vec(),
                    case.view("m")
                        .target_options
                        .iter()
                        .map(|text| text.to_string())
                        .collect(),
                );
                case.expect_selected("m", OPUS);
            },
        },
        Cell {
            name: "linked-free-second-line",
            file: "[prices.\"m\"]\nsame_as = \"<synthetic>\"\n",
            models: &["m"],
            run: |case| {
                case.expect_line("m", "Same as <synthetic>: Free");
                case.expect_fields("m", ["0"; FIELDS]);
                case.expect_tag("m", "= <synthetic>");
                case.expect_tone("m", TagTone::Link);
            },
        },
        Cell {
            name: "linked-broken-second-line",
            file: "[prices.\"m\"]\nsame_as = \"gone-model\"\n",
            models: &["m"],
            run: |case| {
                case.expect_line("m", "Same as gone-model: no price found, counted as $0");
                case.expect_tag("m", "= gone-model");
                case.expect_tone("m", TagTone::Warn);
            },
        },
        Cell {
            name: "linked-tiered-second-line",
            file: "[prices.\"m\"]\nsame_as = \"claude-haiku-5-5\"\n",
            models: &["m"],
            run: |case| {
                case.expect_line(
                    "m",
                    "Same as claude-haiku-5-5: $0.1 input · $0.5 output · long context above 100k",
                );
            },
        },
        Cell {
            name: "chain-refresh",
            file: CHAIN_M_B_C,
            models: &["m", "b", "c"],
            run: |case| {
                case.edit("c", 0, "9");
                case.expect_fields("b", ["9", "2", "", "", ""]);
                case.expect_fields("m", ["9", "2", "", "", ""]);
                case.expect_line("m", "Same as b: $9 input · $2 output");
            },
        },
        Cell {
            name: "based-on-gone-kept",
            file: "[prices.\"m\"]\ninput = 1.0\noutput = 0.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\nbased_on = \"gone\"\n",
            models: &["m"],
            run: |case| {
                case.edit("m", 0, "2");
                case.expect_disk(
                    "m",
                    &custb(
                        ModelPrice {
                            input: 2.0,
                            output: 0.0,
                            ..Default::default()
                        },
                        "gone",
                    ),
                );
                case.expect(
                    "gone appended",
                    Some("gone".to_string()),
                    case.row("m").based_options.last().cloned(),
                );
                case.expect_selected("m", "gone");
            },
        },
        Cell {
            name: "linked-to-custom-tiered-x",
            file: "[prices.\"m\"]\nsame_as = \"x\"\n[prices.\"x\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n\n[prices.\"x\".long_context]\nabove_prompt_tokens = 50000\ninput = 3.0\noutput = 6.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
            models: &["m"],
            run: |case| {
                case.expect_fields("m", ["1", "2", "", "", ""]);
                case.expect("tier on", true, case.row("m").long_context);
                case.expect(
                    "tier threshold",
                    "50000".to_string(),
                    case.row("m").tier_threshold.clone(),
                );
                case.expect_line(
                    "m",
                    "Same as x: $1 input · $2 output · long context above 50k",
                );
            },
        },
    ]
}
