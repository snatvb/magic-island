use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{Step, TempDir};
use magic_island_domain::agent::ProbeCommand;

pub fn command(dir: &TempDir, name: &str, steps: &[Step]) -> ProbeCommand {
    let script = dir.path.join(format!("{name}.ps1"));
    let pid_log = format!(
        "Set-Content -Path {} -Value $PID",
        quote(&dir.path.join("pid.txt").display().to_string())
    );
    let mut lines = vec![pid_log];
    lines.extend(steps.iter().map(render));
    fs::write(&script, lines.join("\n") + "\n").unwrap();
    ProbeCommand {
        program: PathBuf::from("powershell.exe"),
        args: [
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script.display().to_string().as_str(),
        ]
        .map(String::from)
        .to_vec(),
        working_dir: dir.path.clone(),
        ..Default::default()
    }
}

fn render(step: &Step) -> String {
    match step {
        Step::ReadRequest => "$null = [Console]::In.ReadLine()".to_string(),
        Step::ReadRequestInto(path) => format!(
            "$request = [Console]::In.ReadLine()\nSet-Content -Path {} -Value $request -NoNewline",
            quote_path(path)
        ),
        Step::RecordCwd(path) => format!(
            "Set-Content -Path {} -Value (Get-Location).Path -NoNewline",
            quote_path(path)
        ),
        Step::RecordEnv(name, path) => format!(
            "Set-Content -Path {} -Value $env:{name} -NoNewline",
            quote_path(path)
        ),
        Step::Print(text) => format!("Write-Output {}", quote(text)),
        Step::PrintErr(text) => format!("[Console]::Error.WriteLine({})", quote(text)),
        Step::Flood(bytes) => flood(bytes / 100, -11),
        Step::FloodErr(bytes) => flood(bytes / 100, -12),
        Step::ReadUntilClosed => "$null = [Console]::In.ReadToEnd()".to_string(),
        Step::WriteFile(path, text) => {
            format!(
                "Set-Content -Path {} -Value {}",
                quote_path(path),
                quote(text)
            )
        }
        Step::Sleep(seconds) => format!("Start-Sleep -Seconds {seconds}"),
        Step::Grandchild(path) => grandchild_launcher(path),
        Step::ConsoleWindowInto(path) => format!(
            "$null = Add-Type -MemberDefinition \
             '[DllImport(\"kernel32.dll\")] public static extern System.IntPtr \
             GetConsoleWindow();' -Name W -Namespace K -PassThru\n\
             Set-Content -Path {} -Value ([K.W]::GetConsoleWindow())",
            quote_path(path)
        ),
    }
}

fn flood(chunks: usize, std_handle: i32) -> String {
    format!(
        "$bytes = [System.Text.Encoding]::ASCII.GetBytes(('x' * 100) + [Environment]::NewLine)\n\
         $null = Add-Type -MemberDefinition \
         '[DllImport(\"kernel32.dll\", SetLastError=true)] public static extern bool \
         WriteFile(IntPtr h, byte[] data, int n, out int written, IntPtr overlapped); \
         [DllImport(\"kernel32.dll\")] public static extern IntPtr GetStdHandle(int n);' \
         -Name Wf -Namespace Pin -PassThru\n\
         $stdout = [Pin.Wf]::GetStdHandle({std_handle})\n\
         $written = 0\n\
         for ($i = 0; $i -lt {chunks}; $i++) {{\n\
         $ok = [Pin.Wf]::WriteFile($stdout, $bytes, $bytes.Length, [ref]$written, [IntPtr]::Zero)\n\
         if (-not $ok) {{ exit 7 }}\n\
         }}"
    )
}

fn grandchild_launcher(pid_file: &Path) -> String {
    let file = pid_file.display().to_string();
    format!(
        "$info = New-Object System.Diagnostics.ProcessStartInfo 'powershell.exe', \
         '-NoProfile -NonInteractive -Command \"Set-Content -Path ''{file}'' -Value $PID; \
         Start-Sleep 60\"'\n\
         $info.UseShellExecute = $false\n\
         $gc = [System.Diagnostics.Process]::Start($info)\n\
         Set-Content -Path {quoted} -Value $gc.Id",
        quoted = quote(&file),
    )
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn quote_path(path: &Path) -> String {
    quote(&path.display().to_string())
}

pub fn alive(pid: u32) -> bool {
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .stderr(Stdio::null())
        .output()
        .expect("tasklist runs");
    String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
}

pub fn kill(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .output();
}
