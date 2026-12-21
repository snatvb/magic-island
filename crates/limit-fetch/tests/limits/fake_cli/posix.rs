use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Step, TempDir};
use magic_island_domain::agent::ProbeCommand;

pub fn command(dir: &TempDir, _name: &str, steps: &[Step]) -> ProbeCommand {
    let pid_file = dir.path.join("pid.txt");
    let mut lines = vec![format!("echo $$ > {}", quote_path(&pid_file))];
    lines.extend(steps.iter().map(render));
    ProbeCommand {
        program: PathBuf::from("sh"),
        args: vec!["-c".to_string(), lines.join("\n")],
        working_dir: dir.path.clone(),
        ..Default::default()
    }
}

fn render(step: &Step) -> String {
    match step {
        Step::ReadRequest => "IFS= read -r _request".to_string(),
        Step::ReadRequestInto(path) => format!(
            "IFS= read -r request\nprintf '%s' \"$request\" > {}",
            quote_path(path)
        ),
        Step::RecordCwd(path) => format!("pwd > {}", quote_path(path)),
        Step::RecordEnv(name, path) => format!("printf '%s' \"${name}\" > {}", quote_path(path)),
        Step::Print(text) => format!("printf '%s\\n' {}", quote(text)),
        Step::PrintErr(text) => format!("printf '%s\\n' {} >&2", quote(text)),
        Step::Flood(bytes) => format!("head -c {bytes} /dev/zero | tr '\\0' x"),
        Step::FloodErr(bytes) => format!("head -c {bytes} /dev/zero | tr '\\0' x >&2"),
        Step::ReadUntilClosed => "cat > /dev/null".to_string(),
        Step::WriteFile(path, text) => {
            format!("printf '%s' {} > {}", quote(text), quote_path(path))
        }
        Step::Sleep(seconds) => format!("sleep {seconds}"),
        Step::Grandchild(path) => format!("sleep 60 &\necho $! > {}", quote_path(path)),
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn quote_path(path: &Path) -> String {
    quote(&path.display().to_string())
}

pub fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub fn kill(pid: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .stderr(Stdio::null())
        .status();
}
