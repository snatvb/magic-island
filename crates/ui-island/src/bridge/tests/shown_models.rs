use super::*;
use crate::{LegendEntry, LimitGroupView, ShareSlice};
use magic_island_island::LimitGroup;
use std::cell::Cell;
use std::time::Instant;

fn settled_island() -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    island
}

fn two_groups() -> Vec<LimitGroup> {
    vec![
        LimitGroup::new(
            Provider::Claude,
            vec![limit_bar(
                LimitKind::FiveHour,
                60.0,
                40.0,
                "2026-11-30T00:00:00Z",
            )],
        ),
        LimitGroup::new(
            Provider::Codex,
            vec![limit_bar(
                LimitKind::Month,
                20.0,
                50.0,
                "2026-12-31T00:00:00Z",
            )],
        ),
    ]
}

fn shares_snapshot() -> IslandSnapshot {
    let mut shot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    shot.week_models = vec![
        Share {
            label: "opus".to_string(),
            usd: 10.0,
            tokens: 300,
        },
        Share {
            label: "sonnet".to_string(),
            usd: 5.0,
            tokens: 100,
        },
    ];
    shot.week_agents = vec![Share {
        label: "claude".to_string(),
        usd: 15.0,
        tokens: 400,
    }];
    shot.limit_groups = two_groups();
    shot
}

fn shares_view(measure: ShareRings) -> ExpandedView {
    rings(&shares_snapshot(), measure, SharePeriod::Week)
}

fn rows<T: Clone + 'static>(model: &ModelRc<T>) -> Vec<T> {
    (0..model.row_count())
        .filter_map(|index| model.row_data(index))
        .collect()
}

fn slice_commands(model: &ModelRc<ShareSlice>) -> Vec<String> {
    rows(model)
        .iter()
        .map(|slice| slice.commands.to_string())
        .collect()
}

fn shown_legend(model: &ModelRc<LegendEntry>) -> Vec<(String, String)> {
    rows(model)
        .iter()
        .map(|entry| (entry.label.to_string(), entry.amount.to_string()))
        .collect()
}

fn expected_legend(view: &[LegendView]) -> Vec<(String, String)> {
    view.iter()
        .map(|entry| (entry.label.clone(), entry.amount.clone()))
        .collect()
}

fn shown_group_names(model: &ModelRc<LimitGroupView>) -> Vec<String> {
    rows(model)
        .iter()
        .map(|group| group.name.to_string())
        .collect()
}

fn expected_group_names(groups: &[PanelGroup]) -> Vec<String> {
    groups
        .iter()
        .map(|group| group.provider.name().to_string())
        .collect()
}

fn legend_with_len(mut view: ExpandedView, len: usize) -> ExpandedView {
    while view.model_legend.len() < len {
        let next = view.model_legend.len();
        view.model_legend.push(LegendView {
            label: format!("extra {next}"),
            amount: format!("${next}"),
            percent: "10%".to_string(),
            colour: (0x10, 0x20, 0x30),
        });
    }
    view.model_legend.truncate(len);
    view
}

fn with_groups(mut view: ExpandedView, count: usize) -> ExpandedView {
    view.limits.groups = shares_view(ShareRings::Money)
        .limits
        .groups
        .into_iter()
        .take(count)
        .collect();
    view
}

#[test]
fn an_equal_expanded_view_keeps_the_limit_group_slice_and_legend_models() {
    let island = settled_island();
    let odometers = IslandOdometers::default();
    let view = shares_view(ShareRings::Money);
    assert_eq!(
        view.limits.groups.len(),
        2,
        "the fixture needs two limit groups"
    );
    assert_eq!(
        view.model_slices.len(),
        2,
        "the fixture needs two model slices"
    );
    assert_eq!(
        view.agent_slices.len(),
        1,
        "the fixture needs one agent slice"
    );
    odometers.show_expanded(&island, &view);
    let groups = island.get_limit_groups();
    let model_slices = island.get_model_slices();
    let agent_slices = island.get_agent_slices();
    let model_legend = island.get_model_legend();
    let agent_legend = island.get_agent_legend();
    odometers.show_expanded(&island, &view);
    assert!(
        groups == island.get_limit_groups(),
        "an equal view must keep the limit groups model"
    );
    assert!(
        model_slices == island.get_model_slices(),
        "an equal view must keep the model slices model"
    );
    assert!(
        agent_slices == island.get_agent_slices(),
        "an equal view must keep the agent slices model"
    );
    assert!(
        model_legend == island.get_model_legend(),
        "an equal view must keep the model legend model"
    );
    assert!(
        agent_legend == island.get_agent_legend(),
        "an equal view must keep the agent legend model"
    );
}

#[test]
fn a_changed_slice_legend_entry_or_limit_group_updates_only_its_row() {
    let island = settled_island();
    let odometers = IslandOdometers::default();
    let view = shares_view(ShareRings::Money);
    odometers.show_expanded(&island, &view);
    let mut newer = view.clone();
    newer.model_slices[1].commands = "M0,0 L10,0".to_string();
    newer.model_legend[1].amount = "$9.0".to_string();
    newer.limits.groups[1].bars[0].left = "9%".into();
    odometers.show_expanded(&island, &newer);
    assert_eq!(
        slice_commands(&island.get_model_slices()),
        vec![
            view.model_slices[0].commands.clone(),
            "M0,0 L10,0".to_string()
        ],
        "only the changed slice may differ"
    );
    let legend = shown_legend(&island.get_model_legend());
    assert_eq!(legend[0], expected_legend(&view.model_legend)[0]);
    assert_eq!(
        legend[1].1, "$9.0",
        "the changed legend entry shows its new amount"
    );
    let groups = rows(&island.get_limit_groups());
    assert_eq!(
        groups[0]
            .bars
            .row_data(0)
            .expect("the claude bar")
            .left
            .to_string(),
        view.limits.groups[0].bars[0].left.to_string(),
        "the unchanged limit group keeps its bar"
    );
    assert_eq!(
        groups[1]
            .bars
            .row_data(0)
            .expect("the codex bar")
            .left
            .to_string(),
        "9%",
        "the changed limit group shows its new bar"
    );
}

#[test]
fn legend_and_limit_group_lengths_follow_the_view_both_ways() {
    let island = settled_island();
    let odometers = IslandOdometers::default();
    let base = shares_view(ShareRings::Money);
    for legend_len in [3, 4, 2] {
        let view = legend_with_len(base.clone(), legend_len);
        odometers.show_expanded(&island, &view);
        assert_eq!(
            shown_legend(&island.get_model_legend()),
            expected_legend(&view.model_legend),
            "a legend of {legend_len} entries must show exactly those entries"
        );
    }
    for group_count in [0, 2, 0] {
        let view = with_groups(base.clone(), group_count);
        odometers.show_expanded(&island, &view);
        assert_eq!(
            shown_group_names(&island.get_limit_groups()),
            expected_group_names(&view.limits.groups),
            "{group_count} limit groups must show exactly those groups"
        );
    }
}

#[test]
fn a_flip_run_to_its_end_shows_the_target_slices_and_legend() {
    let island = settled_island();
    let odometers = IslandOdometers::default();
    let from = shares_view(ShareRings::Tokens);
    let target = shares_view(ShareRings::Money);
    odometers.show_expanded(&island, &from);
    odometers.flip_expanded(&island, &target);
    odometers.flip.borrow_mut().started = Some(Instant::now() - Duration::from_secs(1));
    magic_island_ui_kit::test_platform::finish_animations();
    assert!(!odometers.flip_running(), "the flip must finish");
    assert_eq!(island.get_share_roll(), 1.0);
    assert_eq!(
        slice_commands(&island.get_model_slices()),
        target
            .model_slices
            .iter()
            .map(|slice| slice.commands.clone())
            .collect::<Vec<String>>(),
        "the finished flip must show the target model slices"
    );
    assert_eq!(
        slice_commands(&island.get_agent_slices()),
        target
            .agent_slices
            .iter()
            .map(|slice| slice.commands.clone())
            .collect::<Vec<String>>(),
        "the finished flip must show the target agent slices"
    );
    assert_eq!(
        shown_legend(&island.get_model_legend()),
        expected_legend(&target.model_legend),
        "the finished flip must show the target model legend"
    );
    assert_eq!(
        shown_legend(&island.get_agent_legend()),
        expected_legend(&target.agent_legend),
        "the finished flip must show the target agent legend"
    );
}

#[test]
fn an_equal_running_provider_list_keeps_the_providers_model() {
    let island = crate::test_platform::island_in_bundled_font();
    let odometers = IslandOdometers::default();
    let view = running_view_showing("12 t/s");
    odometers.show_collapsed(&island, &view);
    let providers = island.get_providers();
    odometers.show_collapsed(&island, &view);
    assert!(
        providers == island.get_providers(),
        "an equal provider list must keep the providers model"
    );
}

#[test]
fn a_changed_provider_list_shows_the_new_providers() {
    let island = crate::test_platform::island_in_bundled_font();
    let odometers = IslandOdometers::default();
    let mut view = running_view_showing("12 t/s");
    odometers.show_collapsed(&island, &view);
    view.providers.push(Provider::Codex.key().to_string());
    odometers.show_collapsed(&island, &view);
    assert_eq!(
        rows(&island.get_providers())
            .iter()
            .map(|provider| provider.to_string())
            .collect::<Vec<String>>(),
        view.providers,
    );
}

#[test]
fn a_sync_with_equal_sources_builds_no_row() {
    let model: ShownModel<u32, u32> = ShownModel::default();
    let built = Cell::new(0_usize);
    let to_row = |source: &u32| {
        built.set(built.get() + 1);
        source * 10
    };
    model.sync(&[1, 2, 3], to_row);
    assert_eq!(built.get(), 3, "a first sync builds every row");
    model.sync(&[1, 2, 3], to_row);
    assert_eq!(built.get(), 3, "an equal sync must not build any row");
    model.sync(&[1, 5, 3], to_row);
    assert_eq!(built.get(), 4, "a sync builds only the changed row");
    assert_eq!(rows(&model.model()), vec![10, 50, 30]);
}
