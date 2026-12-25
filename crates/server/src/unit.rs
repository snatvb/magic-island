use std::path::Path;

use crate::system::System;

#[cfg(test)]
mod tests;

const READ_BY_THE_SERVER: [&str; 6] = [
    "PATH",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GROK_HOME",
];

pub fn environment_of_the_server(system: &dyn System) -> impl Iterator<Item = String> {
    READ_BY_THE_SERVER
        .iter()
        .filter_map(|name| Some((name, system.variable(name)?)))
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| format!("{name}={}", value.to_string_lossy()))
}

pub fn unit_text(system: &dyn System, program: &Path) -> String {
    let program = quoted(&program.to_string_lossy());
    let environment: String = environment_of_the_server(system)
        .map(|assignment| format!("Environment={}\n", quoted(&assignment)))
        .collect();
    format!(
        "[Unit]\n\
         Description=Magic Island server\n\
         \n\
         [Service]\n\
         ExecStart={program}\n\
         {environment}\
         Restart=on-failure\n\
         RestartSec=10\n\
         RestartPreventExitStatus=2\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    )
}

fn quoted(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('\n', "\\n");
    format!("\"{escaped}\"")
}
