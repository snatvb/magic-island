#[macro_use]
extern crate magic_island_log;

use std::process::exit;

use magic_island_store::cli::Options;

mod check;
mod command;
mod install;
mod remote;
mod system;
#[cfg(test)]
mod tests;
mod unit;
mod update;

use check::{Report, check};
use command::{HELP, Request, request};
use install::{install, uninstall};
use system::ThisMachine;
use update::update;

const VERSION_LINE: &str = concat!("magic-island-server ", env!("CARGO_PKG_VERSION"));
const HAS_PROBLEMS: i32 = 1;
const WRONG_ARGUMENTS: i32 = 2;

fn main() {
    magic_island_log::install_panic_hook();
    match request(std::env::args().skip(1).collect()) {
        Ok(Request::Version) => println!("{VERSION_LINE}"),
        Ok(Request::Help) => println!("{HELP}"),
        Ok(Request::Install(request)) => finish(install(&ThisMachine, &request)),
        Ok(Request::Check) => finish(check(&ThisMachine)),
        Ok(Request::Update(wanted)) => finish(update(&ThisMachine, wanted)),
        Ok(Request::Uninstall) => finish(uninstall(&ThisMachine)),
        Ok(Request::Run(options)) => {
            start_log(&options);
            log_line!("{VERSION_LINE} started");
            let updates = remote::updates_of_the_service(&ThisMachine, std::process::id());
            exit(magic_island_headless::run_with_updates(&options, updates));
        }
        Err(error) => {
            eprintln!("{error}\n\n{HELP}");
            exit(WRONG_ARGUMENTS);
        }
    }
}

fn finish(outcome: Result<Report, String>) {
    match &outcome {
        Ok(report) => println!("{}", report.lines.join("\n")),
        Err(problem) => eprintln!("{problem}"),
    }
    exit(exit_code(&outcome));
}

fn exit_code(outcome: &Result<Report, String>) -> i32 {
    match outcome {
        Ok(report) if !report.has_problems => 0,
        _ => HAS_PROBLEMS,
    }
}

fn start_log(options: &Options) {
    if let Some(path) = &options.log_file {
        magic_island_log::start(path);
    }
}
