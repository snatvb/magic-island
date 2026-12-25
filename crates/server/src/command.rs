use magic_island_store::cli::{Options, parse};
use magic_island_update::Version;

use crate::install::InstallRequest;
use crate::update::Wanted;

#[cfg(test)]
mod tests;

pub const HELP: &str = "\
Shows this machine's agents on Magic Island of your other machines.

magic-island-server install [--name NAME] [--accept MACHINE]...
    installs the server and starts it with the system;
    NAME is shown on the island, MACHINE is the Tailscale name of a machine that may connect
magic-island-server check
    shows what works and what does not
magic-island-server update [--prerelease | --to X.Y.Z]
    installs the newest version and restarts the server;
    --prerelease also looks at versions that are not stable yet,
    --to installs exactly that version if it is newer than this one
magic-island-server uninstall
    removes the server, keeps its settings and history
magic-island-server [flags of Magic Island]
    runs the server here, until it is stopped
magic-island-server --version | --help";

#[derive(Debug, PartialEq)]
pub enum Request {
    Version,
    Help,
    Install(InstallRequest),
    Check,
    Update(Wanted),
    Uninstall,
    Run(Box<Options>),
}

pub fn request(arguments: Vec<String>) -> Result<Request, String> {
    let Some((first, rest)) = arguments.split_first() else {
        return Ok(Request::Run(Box::default()));
    };
    match first.as_str() {
        "--version" => alone(first, rest, Request::Version),
        "--help" | "-h" => alone(first, rest, Request::Help),
        "install" => install_request(rest).map(Request::Install),
        "check" => alone(first, rest, Request::Check),
        "update" => update_request(rest),
        "uninstall" => alone(first, rest, Request::Uninstall),
        flag if flag.starts_with('-') => {
            parse(arguments).map(|options| Request::Run(Box::new(options)))
        }
        unknown => Err(format!("unknown command: {unknown}")),
    }
}

fn alone(command: &str, rest: &[String], request: Request) -> Result<Request, String> {
    match rest.first() {
        None => Ok(request),
        Some(extra) => Err(format!(
            "{command} takes nothing after it, but got: {extra}"
        )),
    }
}

fn update_request(arguments: &[String]) -> Result<Request, String> {
    let mut prerelease = false;
    let mut exactly = None;
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--prerelease" => prerelease = true,
            "--to" => {
                let version = arguments.next().and_then(|text| Version::parse(text));
                exactly = Some(version.ok_or("--to needs a version after it, like 1.2.3")?);
            }
            unknown => return Err(format!("update does not know: {unknown}")),
        }
    }
    match exactly {
        None => Ok(Request::Update(Wanted::Newest { prerelease })),
        Some(version) if !prerelease => Ok(Request::Update(Wanted::Exactly(version))),
        Some(_) => Err("update takes --to or --prerelease, not both".to_string()),
    }
}

fn install_request(arguments: &[String]) -> Result<InstallRequest, String> {
    let mut request = InstallRequest::default();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .filter(|value| !value.starts_with("--"))
                .cloned()
                .ok_or(format!("{argument} needs a name after it"))
        };
        match argument.as_str() {
            "--name" => request.name = Some(value()?),
            "--accept" => request.accept.push(value()?),
            unknown => return Err(format!("install does not know: {unknown}")),
        }
    }
    Ok(request)
}
