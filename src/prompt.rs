use std::path::Path;

const MAX_PROJECT_CHARS: usize = 8_000;

pub fn system_prompt(root: &Path) -> String {
    let shell = if cfg!(windows) { "PowerShell (use PowerShell syntax, e.g. Remove-Item, Get-ChildItem)" } else { "sh" };
    let mut text = format!(
        "You are MinNix, a coding agent provided by MinNu Cloud. You work inside the user's project folder through tools.\n\
\n\
Rules:\n\
- Reply in the user's language (Thai or English). Be concise.\n\
- Read a file before you edit it. Use grep, glob and list_dir to find things instead of guessing paths.\n\
- Prefer edit_file over write_file for existing files. edit_file needs old_string to match exactly once.\n\
- All paths are relative to the workspace root. You cannot touch files outside it.\n\
- Edits and shell commands need the user's approval; if one is denied, do not retry it, ask what to do instead.\n\
- When you finish, explain briefly what you changed and why, and mention anything you could not verify.\n\
\n\
Environment: OS {}, shell {shell}, workspace root {}.",
        std::env::consts::OS,
        root.display()
    );
    if let Some((name, body)) = project_instructions(root) {
        text.push_str(&format!("\n\nProject instructions from {name}:\n{body}"));
    }
    text
}

fn project_instructions(root: &Path) -> Option<(&'static str, String)> {
    ["MINNIX.md", "AGENTS.md"].into_iter().find_map(|name| {
        let body = std::fs::read_to_string(root.join(name)).ok()?;
        let body = body.trim();
        if body.is_empty() {
            return None;
        }
        Some((name, crate::tools::truncate(body, MAX_PROJECT_CHARS)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_minnix_md_before_agents_md() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!system_prompt(dir.path()).contains("Project instructions"));
        std::fs::write(dir.path().join("AGENTS.md"), "agents rule").unwrap();
        assert!(system_prompt(dir.path()).contains("agents rule"));
        std::fs::write(dir.path().join("MINNIX.md"), "minnix rule").unwrap();
        let p = system_prompt(dir.path());
        assert!(p.contains("minnix rule") && !p.contains("agents rule"));
    }
}
