use super::*;

const LINKED_GROUP: &str = "session_filters = []\n\
    [prices.a]\ninput = 1.0\noutput = 5.0\n\
    [prices.g]\nsame_as = \"a\"\n\
    [model_groups]\ng = [\"b\", \"c\"]\n";

fn page_with_a_linked_group(name: &str) -> (Rc<SettingsPanel>, PathBuf, Scratch) {
    let scratch = Scratch::new(name);
    let path = scratch.file(LINKED_GROUP);
    let (panel, _events) = started_island(&path, Some(path.clone()), &["a", "b", "c"]);
    panel.rebuild();
    (panel, path, scratch)
}

#[test]
fn a_group_priced_like_a_model_follows_every_edit_of_that_model() {
    let (panel, path, _scratch) = page_with_a_linked_group("group-follows");
    for (field, text) in [(0, "7"), (1, "8")] {
        type_into(&panel, "a", field, text);
        let group = panel.rows.borrow()[row_of(&panel, "g")].clone();
        assert_eq!(group.fields[field], text);
        assert_eq!(
            prices_on_disk(&path)["g"],
            PriceOverride::Linked {
                model: "a".to_string()
            }
        );
    }
}

#[test]
fn a_group_row_keeps_its_members_when_another_price_is_saved() {
    let (panel, _path, _scratch) = page_with_a_linked_group("group-members");
    let before = panel.rows.borrow()[row_of(&panel, "g")].clone();
    type_into(&panel, "a", 0, "7");
    let after = panel.rows.borrow()[row_of(&panel, "g")].clone();
    assert_eq!(after.members, before.members);
    assert_eq!(after.member_options, before.member_options);
    assert_eq!(after.removable, before.removable);
}

#[test]
fn a_wrong_price_typed_for_a_linked_group_stays_when_another_price_is_saved() {
    let (panel, path, _scratch) = page_with_a_linked_group("group-wrong");
    type_into(&panel, "g", 0, "12x");
    type_into(&panel, "a", 0, "7");
    let row = row_of(&panel, "g");
    assert_eq!(panel.rows.borrow()[row].fields[0], "12x");
    assert!(!panel.errors.borrow()[row].is_empty());
    assert_eq!(
        prices_on_disk(&path)["g"].clone(),
        PriceOverride::Linked {
            model: "a".to_string()
        }
    );
}
