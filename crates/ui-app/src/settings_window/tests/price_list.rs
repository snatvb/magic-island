use super::*;

fn view_of(panel: &SettingsPanel, model: &str) -> PriceRowView {
    panel
        .views
        .row_data(row_of(panel, model))
        .unwrap_or_else(|| panic!("{model} has no view"))
}

#[test]
fn the_tag_table_covers_every_row_state() {
    let overrides = BTreeMap::from([
        (
            "my-custom".to_string(),
            price(1.0, 2.0, 0.0, 0.0, 0.0).into(),
        ),
        (
            "linked-ok".to_string(),
            PriceOverride::Linked {
                model: "claude-opus-5-5".to_string(),
            },
        ),
        (
            "linked-bad".to_string(),
            PriceOverride::Linked {
                model: "gone".to_string(),
            },
        ),
    ]);
    let rows = price_rows(
        &seen(&[
            "claude-opus-5-5",
            "claude-haiku-5-5",
            "gateway/agent",
            "gateway/noprice",
            "my-custom",
            "linked-ok",
            "linked-bad",
        ]),
        &price_settings(overrides.clone()),
        &PriceTable::embedded(),
        &seen(&["gateway/agent"]),
    );
    let table = PriceTable::embedded();
    let view = |model: &str| {
        row_view(
            rows.iter().find(|row| row.model == model).expect("the row"),
            "",
            false,
            &table,
            &table,
        )
    };

    let exact = view("claude-opus-5-5");
    assert_eq!(exact.tag.to_string(), "built-in");
    assert_eq!(exact.tag_tone, TagTone::Plain);
    assert_eq!(exact.input_price.to_string(), "4");
    assert_eq!(exact.output_price.to_string(), "20");

    let free_row = row_with("<synthetic>", false, ["0"; FIELDS]);
    let free = row_view(&free_row, "", false, &table, &table);
    assert_eq!(free.tag.to_string(), "free");
    assert_eq!(free.tag_tone, TagTone::Plain);
    assert_eq!(free.input_price.to_string(), "0");

    let agent = view("gateway/agent");
    assert_eq!(agent.tag.to_string(), "agent");
    assert_eq!(agent.tag_tone, TagTone::Plain);
    assert_eq!(agent.input_price.to_string(), "—");
    assert_eq!(agent.output_price.to_string(), "—");

    let noprice = view("gateway/noprice");
    assert_eq!(noprice.tag.to_string(), "no price");
    assert_eq!(noprice.tag_tone, TagTone::Warn);
    assert_eq!(noprice.input_price.to_string(), "—");

    let custom = view("my-custom");
    assert_eq!(custom.tag.to_string(), "custom");
    assert_eq!(custom.tag_tone, TagTone::Own);
    assert_eq!(custom.input_price.to_string(), "1");
    assert_eq!(custom.output_price.to_string(), "2");

    let linked = view("linked-ok");
    assert_eq!(linked.tag.to_string(), "= claude-opus-5-5");
    assert_eq!(linked.tag_tone, TagTone::Link);
    assert_eq!(linked.input_price.to_string(), "4");

    let broken = view("linked-bad");
    assert_eq!(broken.tag.to_string(), "= gone");
    assert_eq!(broken.tag_tone, TagTone::Warn);
    assert_eq!(broken.input_price.to_string(), "—");
}

#[test]
fn only_one_row_is_open_and_a_rebuild_keeps_the_open_model() {
    let scratch = Scratch::new("open-one");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(
        &path,
        Some(path.clone()),
        &["claude-opus-5-5", "claude-sonnet-5-5"],
    );
    panel.rebuild();
    let opus = row_of(&panel, "claude-opus-5-5");
    let sonnet = row_of(&panel, "claude-sonnet-5-5");

    panel.row_clicked(opus as i32);
    assert!(view_of(&panel, "claude-opus-5-5").open);
    assert!(!view_of(&panel, "claude-sonnet-5-5").open);
    assert_eq!(panel.open.borrow().as_deref(), Some("claude-opus-5-5"));

    panel.row_clicked(sonnet as i32);
    assert!(!view_of(&panel, "claude-opus-5-5").open);
    assert!(view_of(&panel, "claude-sonnet-5-5").open);
    assert_eq!(panel.open.borrow().as_deref(), Some("claude-sonnet-5-5"));

    panel.row_clicked(sonnet as i32);
    assert!(!view_of(&panel, "claude-sonnet-5-5").open);
    assert_eq!(panel.open.borrow().as_deref(), None);

    panel.row_clicked(sonnet as i32);
    panel.rebuild();
    assert!(view_of(&panel, "claude-sonnet-5-5").open);
    assert_eq!(panel.open.borrow().as_deref(), Some("claude-sonnet-5-5"));
}

#[test]
fn segmenting_builtin_removes_the_saved_entry() {
    let scratch = Scratch::new("seg-builtin");
    let path = scratch.file("[prices.\"m\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["m"]);
    panel.rebuild();
    let index = row_of(&panel, "m");
    panel.choose_source(index as i32, PriceSource::BuiltIn);
    assert!(!prices_on_disk(&path).contains_key("m"));
    assert_eq!(view_of(&panel, "m").source, PriceSource::BuiltIn);
}

#[test]
fn segmenting_custom_on_a_builtin_row_starts_from_the_builtin_values() {
    let scratch = Scratch::new("seg-custom-builtin");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5-5"]);
    panel.rebuild();
    let index = row_of(&panel, "claude-opus-5-5");
    panel.choose_source(index as i32, PriceSource::Custom);
    let row = panel.rows.borrow()[index].clone();
    assert_eq!(row.fields, ["4", "20", "0.2", "5", "8"]);
    assert_eq!(row.source, Source::Custom { origin: None });
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5-5"],
        price(4.0, 20.0, 0.2, 5.0, 8.0).into()
    );
    assert_eq!(
        view_of(&panel, "claude-opus-5-5").source,
        PriceSource::Custom
    );
}

#[test]
fn segmenting_same_as_on_a_builtin_row_links_to_the_first_offered_model() {
    let scratch = Scratch::new("seg-sameas-builtin");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5-5"]);
    panel.rebuild();
    let index = row_of(&panel, "claude-opus-5-5");
    panel.choose_source(index as i32, PriceSource::SameAs);
    let row = panel.rows.borrow()[index].clone();
    assert_eq!(
        row.source,
        Source::Linked {
            target: "claude-fable-5-2".to_string()
        }
    );
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5-5"],
        PriceOverride::Linked {
            model: "claude-fable-5-2".to_string()
        }
    );
    assert_eq!(
        view_of(&panel, "claude-opus-5-5").source,
        PriceSource::SameAs
    );
}

#[test]
fn adding_a_model_opens_it_on_custom() {
    let scratch = Scratch::new("add-opens");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.rebuild();
    panel.add_model("gateway/team-model");
    let view = view_of(&panel, "gateway/team-model");
    assert!(view.open);
    assert_eq!(view.source, PriceSource::Custom);
}

#[test]
fn removing_the_open_row_closes_it() {
    let scratch = Scratch::new("remove-closes");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.rebuild();
    panel.add_model("gateway/team-model");
    let index = row_of(&panel, "gateway/team-model");
    assert!(view_of(&panel, "gateway/team-model").open);
    panel.remove_model(index as i32);
    assert_eq!(panel.open.borrow().as_deref(), None);
}

#[test]
fn custom_then_builtin_shows_builtin_numbers_in_the_collapsed_row() {
    let scratch = Scratch::new("stale-builtin");
    let path = scratch.file("[prices.\"claude-opus-5-5\"]\ninput = 9.0\noutput = 99.0\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5-5"]);
    panel.rebuild();
    let index = row_of(&panel, "claude-opus-5-5");
    panel.choose_source(index as i32, PriceSource::BuiltIn);
    assert!(!prices_on_disk(&path).contains_key("claude-opus-5-5"));
    let view = view_of(&panel, "claude-opus-5-5");
    assert_eq!(view.tag.to_string(), "built-in");
    assert_eq!(view.input_price.to_string(), "4");
    assert_eq!(view.output_price.to_string(), "20");
}

#[test]
fn custom_builtin_custom_starts_fresh_from_builtin_values() {
    let scratch = Scratch::new("fresh-custom");
    let path = scratch.file("[prices.\"claude-opus-5-5\"]\ninput = 9.0\noutput = 99.0\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5-5"]);
    panel.rebuild();
    let index = row_of(&panel, "claude-opus-5-5");
    panel.choose_source(index as i32, PriceSource::BuiltIn);
    panel.choose_source(index as i32, PriceSource::Custom);
    assert_eq!(
        prices_on_disk(&path)["claude-opus-5-5"],
        price(4.0, 20.0, 0.2, 5.0, 8.0).into()
    );
}

#[test]
fn each_segment_picks_one_source_in_the_shown_order() {
    let labels: Vec<String> = segment_labels()
        .iter()
        .map(|label| label.to_string())
        .collect();
    assert_eq!(labels, ["Built-in", "Custom", "Same as", "Same model"]);
    let shown = [
        PriceSource::BuiltIn,
        PriceSource::Custom,
        PriceSource::SameAs,
        PriceSource::SameGroup,
    ];
    for (segment, source) in (0..).zip(shown) {
        assert_eq!(source_at(segment), Some(source), "segment {segment}");
    }
    assert_eq!(source_at(-1), None);
    assert_eq!(source_at(4), None);
}

#[test]
fn a_row_view_selects_the_segment_of_its_source() {
    let overrides = BTreeMap::from([
        ("own".to_string(), price(1.0, 2.0, 0.0, 0.0, 0.0).into()),
        (
            "follower".to_string(),
            PriceOverride::Linked {
                model: "claude-haiku-5-5".to_string(),
            },
        ),
    ]);
    let table = PriceTable::embedded();
    let rows = price_rows(
        &seen(&["claude-opus-5-5", "own", "follower"]),
        &price_settings(overrides.clone()),
        &table,
        &seen(&[]),
    );
    for (model, segment) in [("claude-opus-5-5", 0), ("own", 1), ("follower", 2)] {
        let row = rows.iter().find(|row| row.model == model).expect("the row");
        assert_eq!(
            row_view(row, "", false, &table, &table).segment,
            segment,
            "{model}"
        );
    }
}
