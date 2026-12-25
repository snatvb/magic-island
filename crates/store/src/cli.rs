use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Utc};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Options {
    pub exit_after: Option<Duration>,
    pub logs_dir: Option<PathBuf>,
    pub settings: Option<PathBuf>,
    pub now: Option<DateTime<Utc>>,
    pub dump_snapshot: bool,
    pub no_limits: bool,
    pub fake_limits: Option<PathBuf>,
    pub expanded: bool,
    pub demo_width: bool,
    pub demo_notice: bool,
    pub no_tray: bool,
    pub opencode_db: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    pub agy: Option<PathBuf>,
    pub grok: Option<PathBuf>,
    pub grok_home: Option<PathBuf>,
    pub gemini_home: Option<PathBuf>,
    pub t3_db: Option<PathBuf>,
    pub ledger: Option<PathBuf>,
    pub log_file: Option<PathBuf>,
    pub render_marketing: Option<PathBuf>,
    pub headless: bool,
    pub finish_update: Option<FinishUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishUpdate {
    pub old_app: u32,
    pub version: String,
}

pub fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--exit-after" => {
                let seconds = arguments
                    .next()
                    .ok_or("--exit-after needs a number of seconds")?;
                let seconds: u64 = seconds
                    .parse()
                    .map_err(|_| format!("--exit-after: not a number of seconds: {seconds}"))?;
                options.exit_after = Some(Duration::from_secs(seconds));
            }
            "--logs-dir" => {
                let path = arguments.next().ok_or("--logs-dir needs a path")?;
                options.logs_dir = Some(PathBuf::from(path));
            }
            "--settings" => {
                let path = arguments.next().ok_or("--settings needs a path")?;
                options.settings = Some(PathBuf::from(path));
            }
            "--now" => {
                let value = arguments
                    .next()
                    .ok_or("--now needs an RFC 3339 timestamp")?;
                let at = DateTime::parse_from_rfc3339(&value)
                    .map_err(|_| format!("--now: not an RFC 3339 timestamp: {value}"))?;
                options.now = Some(at.with_timezone(&Utc));
            }
            "--dump-snapshot" => options.dump_snapshot = true,
            "--no-limits" => options.no_limits = true,
            "--expanded" => options.expanded = true,
            "--demo-width" => options.demo_width = true,
            "--demo-notice" => options.demo_notice = true,
            "--no-tray" => options.no_tray = true,
            "--headless" => options.headless = true,
            "--opencode-db" => {
                let path = arguments.next().ok_or("--opencode-db needs a path")?;
                options.opencode_db = Some(PathBuf::from(path));
            }
            "--codex-home" => {
                let path = arguments.next().ok_or("--codex-home needs a path")?;
                options.codex_home = Some(PathBuf::from(path));
            }
            "--agy" => {
                let path = arguments.next().ok_or("--agy needs a path")?;
                options.agy = Some(PathBuf::from(path));
            }
            "--grok" => {
                let path = arguments.next().ok_or("--grok needs a path")?;
                options.grok = Some(PathBuf::from(path));
            }
            "--grok-home" => {
                let path = arguments.next().ok_or("--grok-home needs a path")?;
                options.grok_home = Some(PathBuf::from(path));
            }
            "--gemini-home" => {
                let path = arguments.next().ok_or("--gemini-home needs a path")?;
                options.gemini_home = Some(PathBuf::from(path));
            }
            "--t3-db" => {
                let path = arguments.next().ok_or("--t3-db needs a path")?;
                options.t3_db = Some(PathBuf::from(path));
            }
            "--fake-limits" => {
                let path = arguments.next().ok_or("--fake-limits needs a path")?;
                options.fake_limits = Some(PathBuf::from(path));
            }
            "--log-file" => {
                let path = arguments.next().ok_or("--log-file needs a path")?;
                options.log_file = Some(PathBuf::from(path));
            }
            "--render-marketing" => {
                let path = arguments
                    .next()
                    .ok_or("--render-marketing needs a directory")?;
                options.render_marketing = Some(PathBuf::from(path));
            }
            "--finish-update" => {
                let (Some(process), Some(version)) = (arguments.next(), arguments.next()) else {
                    return Err("--finish-update needs a process id and a version".to_string());
                };
                let old_app = process
                    .parse()
                    .map_err(|_| format!("--finish-update: not a process id: {process}"))?;
                options.finish_update = Some(FinishUpdate { old_app, version });
            }
            "--ledger" => {
                let path = arguments.next().ok_or("--ledger needs a path")?;
                options.ledger = Some(PathBuf::from(path));
            }
            unknown => {
                return Err(format!("unknown argument: {unknown}"));
            }
        }
    }
    if options.no_limits && options.fake_limits.is_some() {
        return Err("--no-limits and --fake-limits cannot be used together".to_string());
    }
    Ok(options)
}

#[cfg(test)]
mod tests;
