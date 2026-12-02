use super::path::Workspace;
use anyhow::{anyhow, Result};
use serde::Deserialize;
use serde_json::Value;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Deserialize)]
struct ShellArgs {
    command: String,
    timeout_secs: Option<u64>,
}

pub fn command_of(args: &Value) -> Option<String> {
    args["command"].as_str().map(str::to_string)
}

#[cfg(windows)]
pub fn windows_shell() -> &'static str {
    static SHELL: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    SHELL.get_or_init(|| {
        let found = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).any(|d| d.join("pwsh.exe").is_file()))
            .unwrap_or(false);
        if found { "pwsh" } else { "powershell" }
    })
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn powershell_script(line: &str) -> String {
    format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $OutputEncoding = [Text.Encoding]::UTF8; $global:LASTEXITCODE = 0
{line}
$ok = $?; if ($LASTEXITCODE) {{ exit $LASTEXITCODE }}; if (-not $ok) {{ exit 1 }}"
    )
}

fn shell_command(line: &str) -> Command {
    #[cfg(windows)]
    {
        let mut c = Command::new(windows_shell());
        c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"]).arg(powershell_script(line));
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = Command::new("sh");
        c.arg("-c").arg(line);
        c
    }
}

pub async fn run(ws: &Workspace, v: &Value) -> Result<String> {
    let a: ShellArgs = serde_json::from_value(v.clone()).map_err(|e| anyhow!("invalid arguments: {e}"))?;
    let secs = a.timeout_secs.unwrap_or(120).clamp(1, 600);
    let mut cmd = shell_command(&a.command);
    cmd.current_dir(ws.root()).stdin(Stdio::null()).kill_on_drop(true);
    match tokio::time::timeout(Duration::from_secs(secs), cmd.output()).await {
        Err(_) => Ok(format!("error: command timed out after {secs}s and was killed")),
        Ok(Err(e)) => Err(anyhow!("cannot start command: {e}")),
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&err);
            }
            let code = out.status.code().unwrap_or(-1);
            if code != 0 {
                text.push_str(&format!("\n[exit code {code}]"));
            }
            if text.trim().is_empty() {
                text = "(no output)".into();
            }
            Ok(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::powershell_script;

    #[test]
    fn powershell_script_keeps_command_and_propagates_failure() {
        let s = powershell_script("npm test");
        assert!(s.contains("
npm test
"));
        assert!(s.contains("UTF8"));
        assert!(s.contains("exit $LASTEXITCODE"));
        assert!(s.contains("exit 1"));
    }
}
