use super::*;

struct EmptiedRow {
    case: &'static str,
    name: &'static str,
    text: &'static str,
    models: &'static [&'static str],
    empty: fn(&Rc<SettingsPanel>),
    expected: BTreeMap<String, Vec<String>>,
    keeps: bool,
}

#[test]
fn an_emptied_group_leaves_nothing_in_the_file() {
    let scratch = Scratch::new("group-emptied");
    let rows = [
        EmptiedRow {
            case: "× on the last member",
            name: "g",
            text: "session_filters = []\n[model_groups]\ng = [\"a\"]\n[prices.g]\ninput = 9.0\noutput = 9.0\ncache_read = 0.9\ncache_write_5m = 0.9\ncache_write_1h = 0.9\n",
            models: &["a"],
            empty: |panel| {
                let row = row_of(panel, "g");
                panel.member_removed(row as i32, 0);
            },
            expected: BTreeMap::new(),
            keeps: false,
        },
        EmptiedRow {
            case: "last member joins another group by picker",
            name: "g",
            text: "session_filters = []\n[model_groups]\ng = [\"a\"]\nfresh = [\"b\"]\n[prices.g]\ninput = 9.0\noutput = 9.0\ncache_read = 0.9\ncache_write_5m = 0.9\ncache_write_1h = 0.9\n[prices.\"a\"]\ninput = 1.5\noutput = 2.5\ncache_read = 0.3\ncache_write_5m = 0.4\ncache_write_1h = 0.5\n",
            models: &["a", "b"],
            empty: |panel| {
                let row = row_of(panel, "a");
                panel.choose_source(row as i32, PriceSource::SameGroup);
                let option = panel
                    .views
                    .row_data(row)
                    .expect("the row view")
                    .join_options
                    .iter()
                    .position(|label| label.to_string().starts_with("fresh"))
                    .expect("the fresh option");
                panel.group_joined(row as i32, option as i32);
            },
            expected: BTreeMap::from([(
                "fresh".to_string(),
                vec!["b".to_string(), "a".to_string()],
            )]),
            keeps: false,
        },
        EmptiedRow {
            case: "last member taken by + add group member",
            name: "g",
            text: "session_filters = []\n[model_groups]\ng = [\"a\"]\nfresh = [\"b\"]\n[prices.g]\ninput = 9.0\noutput = 9.0\ncache_read = 0.9\ncache_write_5m = 0.9\ncache_write_1h = 0.9\n",
            models: &["a", "b"],
            empty: |panel| {
                let row = row_of(panel, "fresh");
                let member = panel.rows.borrow()[row]
                    .member_options
                    .iter()
                    .position(|model| model == "a")
                    .expect("a member option");
                panel.member_chosen(row as i32, member as i32);
            },
            expected: BTreeMap::from([(
                "fresh".to_string(),
                vec!["b".to_string(), "a".to_string()],
            )]),
            keeps: false,
        },
        EmptiedRow {
            case: "a built-in name keeps its price",
            name: "claude-opus-5-5",
            text: "session_filters = []\n[model_groups]\n\"claude-opus-5-5\" = [\"a\"]\n[prices.\"claude-opus-5-5\"]\ninput = 4.0\noutput = 4.0\ncache_read = 0.4\ncache_write_5m = 0.4\ncache_write_1h = 0.4\n",
            models: &["a"],
            empty: |panel| {
                let row = row_of(panel, "claude-opus-5-5");
                panel.member_removed(row as i32, 0);
            },
            expected: BTreeMap::new(),
            keeps: true,
        },
    ];
    for row in rows {
        let path = scratch.file(row.text);
        let (panel, _events) = started_island(&path, Some(path.clone()), row.models);
        panel.rebuild();
        (row.empty)(&panel);
        let back = Settings::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            back.model_groups, row.expected,
            "{}: model_groups",
            row.case
        );
        assert_eq!(
            back.prices.contains_key(row.name),
            row.keeps,
            "{}: the emptied group's price key",
            row.case
        );
    }
}