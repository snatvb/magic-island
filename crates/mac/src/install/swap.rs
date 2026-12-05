use std::path::Path;
use std::process::Command;

const SCRIPT: &str = r#"
while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
mv "$2" "$4/previous" || exit 1
if ! mv "$3" "$2"; then
    mv "$4/previous" "$2"
    exit 1
fi
rm -rf "$4"
"$5" "$2"
"#;

pub fn swap_command(
    pid: u32,
    bundle: &Path,
    new_app: &Path,
    staging: &Path,
    opener: &Path,
) -> Command {
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(SCRIPT)
        .arg("magic-island-swap")
        .arg(pid.to_string())
        .arg(bundle)
        .arg(new_app)
        .arg(staging)
        .arg(opener);
    command
}
