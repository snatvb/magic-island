use super::*;
use crate::usage_window::new_usage_window;
use magic_island_domain::period::UsagePeriod;
use magic_island_island::compare::{CompareModel, CompareQuery, CompareReport};
use magic_island_pricing::PriceTable;
use slint::Model;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct Harness {
    window: AppWindow,
    panel: Rc<ComparePanel>,
    handle: CompareHandle,
    rx: mpsc::Receiver<DataEvent>,
    file: PathBuf,
}

impl Harness {
    fn new(saved: Option<Vec<String>>) -> Harness {
        magic_island_ui_kit::test_platform::install();
        let window = new_usage_window().expect("a window on the software platform");
        window.set_page(AppPage::Compare);
        let file = std::env::temp_dir().join(format!(
            "magic-island-compare-{}-{}.toml",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let settings = Settings {
            compare_against: saved.clone(),
            ..Default::default()
        };
        let settings = Rc::new(RefCell::new(settings));
        let handle = compare_handle();
        let panel = ComparePanel::new(handle.clone(), Rc::clone(&settings), Some(file.clone()));
        panel.attach(&window);
        let (tx, rx) = mpsc::channel();
        panel.attach_sender(tx);
        panel.open(&window);
        Harness {
            window,
            panel,
            handle,
            rx,
            file,
        }
    }

    fn deliver(&self, mutate: impl FnOnce(&mut CompareReport)) {
        let query = self.handle.lock().unwrap().query.clone().expect("a query");
        let mut report = CompareReport {
            query,
            complete: true,
            used: Vec::new(),
            used_recently: Vec::new(),
            actual_usd: 0.0,
            models: Vec::new(),
            cumulative: Vec::new(),
        };
        mutate(&mut report);
        deliver(&self.handle, report);
    }

    fn sent(&self) -> Vec<CompareQuery> {
        self.rx
            .try_iter()
            .filter_map(|event| match event {
                DataEvent::CompareRequested(query) => Some(query),
                _ => None,
            })
            .collect()
    }

    fn saved_set(&self) -> Option<Vec<String>> {
        magic_island_store::load_settings(Some(&self.file))
            .settings
            .compare_against
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

fn model(id: &str, usd: Option<f64>, diff: Option<i64>) -> CompareModel {
    CompareModel {
        model: id.to_string(),
        usd,
        diff_percent: diff,
    }
}

fn used(ids: &[(&str, f64)]) -> Vec<(String, f64)> {
    ids.iter().map(|(id, usd)| (id.to_string(), *usd)).collect()
}

#[test]
fn the_view_maps_a_report_to_bars_chips_and_a_total() {
    let harness = Harness::new(Some(vec!["a".to_string(), "b".to_string()]));
    harness.deliver(|report| {
        report.complete = false;
        report.actual_usd = 100.0;
        report.used = vec![("a".to_string(), 100.0)];
        report.models = vec![model("a", Some(60.0), Some(-40)), model("b", None, None)];
    });
    let state = harness.window.global::<CompareState>();
    assert_eq!(state.get_empty().to_string(), "");
    let bars = state.get_bars();
    assert_eq!(bars.row_count(), 3);
    let actual = bars.row_data(0).expect("the actual bar");
    assert_eq!(actual.label.to_string(), "Actual");
    assert_eq!(actual.amount.to_string(), "≥$100.00");
    assert_eq!(actual.diff.to_string(), "");
    assert!(actual.priced);
    let as_a = bars.row_data(1).expect("the as-a bar");
    assert_eq!(as_a.label.to_string(), "as a");
    assert_eq!(as_a.amount.to_string(), "≥$60.00");
    assert_eq!(as_a.diff.to_string(), "−40%");
    assert!(as_a.priced);
    let as_b = bars.row_data(2).expect("the as-b bar");
    assert_eq!(as_b.label.to_string(), "as b");
    assert_eq!(as_b.amount.to_string(), "");
    assert!(!as_b.priced);
    let chip_rows = state.get_chip_rows();
    assert_eq!(chip_rows.row_count(), 1);
    let chips = chip_rows.row_data(0).expect("a chip row").chips;
    assert_eq!(chips.row_count(), 2);
    let chip_a = chips.row_data(0).expect("chip a");
    assert!(chip_a.priced);
    let chip_b = chips.row_data(1).expect("chip b");
    assert!(!chip_b.priced);
    assert_eq!(as_a.colour, chip_a.colour, "bar colour must match its chip");
    assert_eq!(as_b.colour, chip_b.colour, "bar colour must match its chip");
    let options = state.get_model_options();
    assert_eq!(options.row_data(0).expect("all").to_string(), "All models");
    assert_eq!(options.row_data(1).expect("a").to_string(), "a");
}

#[test]
fn set_actions_change_the_set_save_it_and_request_once() {
    let harness = Harness::new(Some(vec!["a".to_string(), "b".to_string()]));
    harness.sent();

    harness.panel.remove_chip(&harness.window, "a");
    assert_eq!(
        harness.handle.lock().unwrap().against,
        vec!["b".to_string()]
    );
    assert_eq!(harness.saved_set(), Some(vec!["b".to_string()]));
    let sent = harness.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].against, vec!["b".to_string()]);

    harness.sent();
    harness.panel.edit_none(&harness.window);
    assert!(harness.handle.lock().unwrap().against.is_empty());
    assert_eq!(harness.saved_set(), Some(Vec::new()));
    assert_eq!(harness.sent()[0].against, Vec::<String>::new());

    harness.sent();
    harness.panel.edit_all(&harness.window);
    assert_eq!(
        harness.handle.lock().unwrap().against,
        PriceTable::embedded()
            .offered_models(Vec::<String>::new())
            .into_iter()
            .collect::<Vec<String>>()
    );
    assert_eq!(harness.sent().len(), 1);
}

#[test]
fn used_by_me_and_only_take_the_report_and_one_row() {
    let harness = Harness::new(Some(vec!["a".to_string()]));
    harness.deliver(|report| {
        report.used_recently = vec!["x".to_string(), "y".to_string()];
        report.used = vec![("x".to_string(), 1.0)];
    });
    harness.sent();
    harness.panel.edit_used(&harness.window);
    assert_eq!(
        harness.handle.lock().unwrap().against,
        vec!["x".to_string(), "y".to_string()]
    );
    assert_eq!(
        harness.saved_set(),
        Some(vec!["x".to_string(), "y".to_string()])
    );

    harness.panel.toggle_edit(&harness.window);
    let rows = harness.window.global::<CompareState>().get_edit_rows();
    let priced = (0..rows.row_count())
        .find(|index| rows.row_data(*index).expect("a row").priced)
        .expect("a priced row");
    let chosen = rows.row_data(priced).expect("a row").model.to_string();
    harness.sent();
    harness.panel.only(&harness.window, priced as i32);
    assert_eq!(harness.handle.lock().unwrap().against, vec![chosen]);
    assert_eq!(harness.sent().len(), 1);
}

#[test]
fn search_filters_the_edit_rows_without_requesting() {
    let harness = Harness::new(Some(Vec::new()));
    harness
        .window
        .global::<CompareState>()
        .set_search("claude-opus".into());
    harness.panel.refresh_search(&harness.window);
    harness.sent();
    let rows = harness.window.global::<CompareState>().get_edit_rows();
    assert!(rows.row_count() > 0);
    for index in 0..rows.row_count() {
        let row = rows.row_data(index).expect("an edit row");
        assert!(
            row.model.to_lowercase().contains("claude-opus"),
            "{}",
            row.model
        );
    }
    assert!(harness.sent().is_empty());
}

#[test]
fn a_stale_report_is_ignored() {
    let harness = Harness::new(Some(vec!["a".to_string()]));
    let query = CompareQuery {
        period: UsagePeriod::Hours24,
        model: None,
        against: vec!["zzz".to_string()],
    };
    deliver(
        &harness.handle,
        CompareReport {
            query,
            complete: true,
            used: vec![],
            used_recently: vec![],
            actual_usd: 5.0,
            models: vec![],
            cumulative: vec![],
        },
    );
    assert!(harness.handle.lock().unwrap().report.is_none());
    assert!(harness.window.global::<CompareState>().get_loading());
}

#[test]
fn compare_from_usage_opens_the_page_with_the_model_and_period() {
    let harness = Harness::new(Some(Vec::new()));
    harness
        .window
        .invoke_compare_from_usage("claude-opus-5-5".into(), 1);
    assert_eq!(harness.window.get_page(), AppPage::Compare);
    assert_eq!(
        harness.handle.lock().unwrap().model.as_deref(),
        Some("claude-opus-5-5")
    );
    let sent = harness.sent();
    let last = sent.last().expect("a request was sent");
    assert_eq!(last.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(last.period, UsagePeriod::Days7);
}

#[test]
fn compare_from_usage_shows_the_model_in_the_dropdown() {
    let harness = Harness::new(Some(Vec::new()));
    harness.window.invoke_compare_from_usage("b".into(), 1);
    harness.deliver(|report| {
        report.used = used(&[("a", 10.0), ("b", 5.0)]);
    });
    assert_eq!(harness.handle.lock().unwrap().model.as_deref(), Some("b"));
    assert_eq!(harness.window.global::<CompareState>().get_model_index(), 2);
}

#[test]
fn the_dropdown_follows_the_model_after_reorder() {
    let harness = Harness::new(Some(Vec::new()));
    harness.deliver(|report| {
        report.used = used(&[("a", 10.0), ("b", 5.0)]);
    });
    harness.panel.choose_model(&harness.window, 2);
    harness.deliver(|report| {
        report.used = used(&[("a", 10.0), ("b", 5.0)]);
    });
    harness
        .window
        .global::<CompareState>()
        .invoke_period_chosen(0);
    harness.deliver(|report| {
        report.used = used(&[("b", 10.0), ("a", 5.0)]);
    });
    assert_eq!(harness.handle.lock().unwrap().model.as_deref(), Some("b"));
    assert_eq!(harness.window.global::<CompareState>().get_model_index(), 1);
}

#[test]
fn a_gone_model_requests_all_models() {
    let harness = Harness::new(Some(Vec::new()));
    harness.deliver(|report| {
        report.used = used(&[("a", 10.0), ("b", 5.0)]);
    });
    harness.panel.choose_model(&harness.window, 2);
    harness.deliver(|report| {
        report.used = used(&[("a", 10.0), ("b", 5.0)]);
    });
    harness
        .window
        .global::<CompareState>()
        .invoke_period_chosen(0);
    harness.sent();
    harness.deliver(|report| {
        report.used = used(&[("a", 10.0)]);
        report.actual_usd = 0.0;
    });
    assert_eq!(harness.handle.lock().unwrap().model, None);
    let shown = harness.handle.lock().unwrap().report.clone().unwrap();
    let sent = harness.sent();
    assert!(
        shown.query.model.is_none() || sent.iter().any(|q| q.model.is_none()),
        "label says All models, shown report is for {:?}, sent {:?}",
        shown.query.model,
        sent
    );
}

#[test]
fn a_second_chip_click_before_the_report_removes_the_clicked_model() {
    let ids = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    let harness = Harness::new(Some(ids));
    harness.deliver(|report| {
        report.used = used(&[("a", 1.0)]);
        report.models = vec![
            model("a", Some(1.0), None),
            model("b", Some(1.0), None),
            model("c", Some(1.0), None),
        ];
    });
    harness.panel.remove_chip(&harness.window, "a");
    harness.panel.remove_chip(&harness.window, "b");
    assert_eq!(
        harness.handle.lock().unwrap().against,
        vec!["c".to_string()]
    );
}

#[test]
fn reopening_the_page_keeps_the_saved_set() {
    let harness = Harness::new(Some(vec!["a".to_string(), "b".to_string()]));
    harness.panel.edit_none(&harness.window);
    assert_eq!(harness.saved_set(), Some(Vec::new()));
    harness.panel.open(&harness.window);
    assert_eq!(harness.handle.lock().unwrap().against, Vec::<String>::new());
}

#[test]
fn the_edit_list_offers_a_seen_model_priced_by_its_family() {
    let harness = Harness::new(Some(Vec::new()));
    harness.deliver(|report| {
        report.used = used(&[("claude-opus-5-5-20261101", 1.0)]);
    });
    harness.panel.toggle_edit(&harness.window);
    let rows = harness.window.global::<CompareState>().get_edit_rows();
    assert!(
        (0..rows.row_count()).any(|index| {
            rows.row_data(index).expect("a row").model == "claude-opus-5-5-20261101"
        }),
        "the Prices dropdown offers it, Edit… does not"
    );
}

#[test]
fn the_edit_panel_closes_and_leaves_the_set_untouched() {
    let harness = Harness::new(Some(vec!["a".to_string()]));
    harness.panel.toggle_edit(&harness.window);
    let state = harness.window.global::<CompareState>();
    assert!(state.get_editing(), "Edit… opens the panel");
    harness.panel.toggle_edit(&harness.window);
    assert!(!state.get_editing(), "Done closes the panel");
    assert_eq!(
        harness.handle.lock().unwrap().against,
        vec!["a".to_string()],
        "closing does not change the set"
    );
    harness.panel.toggle_edit(&harness.window);
    assert!(state.get_editing(), "Edit… opens it again");
}

#[test]
fn a_provider_group_filters_rows_and_combines_with_search() {
    let harness = Harness::new(Some(Vec::new()));
    harness.panel.toggle_edit(&harness.window);
    let state = harness.window.global::<CompareState>();
    let groups = state.get_provider_groups();
    let claude = (0..groups.row_count())
        .position(|index| groups.row_data(index).expect("a group") == "claude")
        .expect("the built-in table has a claude group");
    harness
        .panel
        .choose_provider_group(&harness.window, claude as i32);
    let table = PriceTable::embedded();
    let rows = state.get_edit_rows();
    assert!(rows.row_count() > 0);
    for index in 0..rows.row_count() {
        let row = rows.row_data(index).expect("a row");
        assert_eq!(
            magic_island_pricing::provider_group(&table, &row.model),
            "claude",
            "{}",
            row.model
        );
    }
    state.set_search("opus".into());
    harness.panel.refresh_search(&harness.window);
    let rows = state.get_edit_rows();
    assert!(rows.row_count() > 0, "opus is in the claude group");
    for index in 0..rows.row_count() {
        let row = rows.row_data(index).expect("a row");
        assert!(row.model.to_lowercase().contains("opus"), "{}", row.model);
        assert_eq!(
            magic_island_pricing::provider_group(&table, &row.model),
            "claude",
            "{}",
            row.model
        );
    }
}
