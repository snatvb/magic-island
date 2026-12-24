#[macro_use]
extern crate magic_island_log;

use std::process::exit;

use magic_island_store::cli::{Options, parse};

#[cfg(test)]
mod tests;

const VERSION_LINE: &str = concat!("magic-island-server ", env!("CARGO_PKG_VERSION"));
const WRONG_ARGUMENTS: i32 = 2;

#[derive(Debug, PartialEq)]
enum Request {
    Version,
    Run(Box<Options>),
}

fn request(arguments: Vec<String>) -> Result<Request, String> {
    if arguments == ["--version"] {
        return Ok(Request::Version);
    }
    parse(arguments).map(|options| Request::Run(Box::new(options)))
}

fn main() {
    magic_island_log::install_panic_hook();
    match request(std::env::args().skip(1).collect()) {
        Ok(Request::Version) => println!("{VERSION_LINE}"),
        Ok(Request::Run(options)) => {
            start_log(&options);
            log_line!("{VERSION_LINE} started");
            exit(magic_island_headless::run(&options));
        }
        Err(error) => {
            eprintln!("{error}");
            exit(WRONG_ARGUMENTS);
        }
    }
}

fn start_log(options: &Options) {
    let default_file = || magic_island_store::log_file(magic_island_store::environment);
    if let Some(path) = options.log_file.clone().or_else(default_file) {
        magic_island_log::start(&path);
    }
}
