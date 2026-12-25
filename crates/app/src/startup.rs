use std::path::PathBuf;

use chrono::Local;
use magic_island_engine::DataSource;
use magic_island_store::cli::{FinishUpdate, Options};
use magic_island_ui_island::dump;
use magic_island_ui_kit::update_hub;

#[cfg(test)]
mod tests;

pub fn finish_update(finish: &FinishUpdate) -> Result<(), String> {
    let default_settings = magic_island_store::settings_file(&Options::default());
    update_hub::finish_update(
        finish.old_app,
        &finish.version,
        magic_island_store::update_note_file(magic_island_store::environment),
        &magic_island_store::instance_name(default_settings.as_deref()),
    )
}

pub fn log_path(options: &Options) -> Option<PathBuf> {
    options
        .log_file
        .clone()
        .or_else(|| magic_island_store::log_file(|name| std::env::var_os(name)))
}

pub fn start_log(options: &Options) {
    if let Some(path) = log_path(options) {
        magic_island_log::start(&path);
    }
}

pub fn dump_snapshot(options: &Options) -> Result<(), Box<dyn std::error::Error>> {
    let loaded = magic_island_store::settings_from_options(options);
    if let Some(warning) = &loaded.warning {
        log_line!("{warning}");
    }
    let mut source = magic_island_engine::sources::source_from_options(options, &loaded.settings)?;
    let report = source.cold_scan();
    log_line!("{}", magic_island_engine::cold_scan_message(&report));
    source.run_ledger_backfill_sync();
    source.capture_ledger_days();
    let limit_sources = magic_island_engine::sources::limit_sources(options, &loaded.settings);
    apply_dump_limits(options, &limit_sources, &mut source);
    print!(
        "{}",
        dump::render_snapshot(
            &source.snapshot(),
            loaded.settings.limit_ring,
            loaded.settings.outer_ring,
            loaded.settings.island_speed_window,
        )
    );
    Ok(())
}

fn apply_dump_limits(
    options: &Options,
    sources: &[magic_island_limit_fetch::LimitsSource],
    source: &mut DataSource<Local>,
) {
    if options.no_limits {
        return;
    }
    if let Some(path) = &options.fake_limits {
        match magic_island_limit_fetch::read_first_fake_limits(path, sources) {
            Ok((provider, windows)) => source.set_limits(provider, windows, None),
            Err(error) => log_line!("limits: {error}"),
        }
        return;
    }
    for limit_source in sources {
        let reading = magic_island_limit_fetch::read_once(
            limit_source,
            magic_island_limit_fetch::FetchTimings::default(),
        );
        source.set_limits(limit_source.provider, reading.windows, reading.problem);
    }
}
