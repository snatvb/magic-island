use super::*;

#[test]
fn the_last_wish_of_each_kind_is_applied_and_nothing_else_changes() {
    let name = |name: &str| MachineWish::Name(name.to_string());
    let icon = MachineWish::Icon;
    let cases = [
        (vec![], None, None),
        (
            vec![icon(MachineIcon::Cloud)],
            Some(MachineIcon::Cloud),
            None,
        ),
        (vec![name("mini")], None, Some("mini")),
        (
            vec![
                name("one"),
                icon(MachineIcon::Home),
                name("two"),
                icon(MachineIcon::Cloud),
            ],
            Some(MachineIcon::Cloud),
            Some("two"),
        ),
    ];
    for (asked, new_icon, new_name) in cases {
        let before = SyncSettings {
            name: Some("pc".to_string()),
            icon: Some(MachineIcon::Server),
            port: Some(5_000),
            accept: vec!["mac".to_string()],
            ..SyncSettings::default()
        };
        let mut wishes = Wishes::default();
        for wish in asked {
            wishes.add(wish);
        }
        let mut after = before.clone();
        wishes.apply_to(&mut after);
        let expected = SyncSettings {
            name: Some(new_name.unwrap_or("pc").to_string()),
            icon: Some(new_icon.unwrap_or(MachineIcon::Server)),
            ..before
        };
        assert_eq!(after, expected);
    }
}
