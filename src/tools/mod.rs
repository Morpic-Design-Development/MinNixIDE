pub mod fs;
pub mod path;
pub mod search;
pub mod shell;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

pub use fs::Preview;
pub use path::Workspace;

pub const MAX_RESULT_CHARS: usize = 30_000;

pub fn is_known(name: &str) -> bool {
    matches!(
        name,
        "read_file" | "list_dir" | "glob" | "grep" | "edit_file" | "write_file" | "run_shell"
    )
}

pub fn truncate(text: &str, max: usize) -> String {
    let total = text.chars().count();
    if total <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{kept}\n... [ตัดทอน: แสดง {max} จาก {total} ตัวอักษร / truncated]")
}

pub fn preview(ws: &Workspace, name: &str, args: &Value) -> Result<Preview> {
    match name {
        "run_shell" => {
            let cmd = shell::command_of(args).ok_or_else(|| anyhow!("missing command"))?;
            Ok(Preview { title: "รันคำสั่ง".into(), lines: vec![cmd] })
        }
        _ => fs::preview(ws, name, args),
    }
}

pub async fn execute(ws: &Workspace, name: &str, args: &Value) -> String {
    let result: Result<String> = match name {
        "read_file" => tokio::task::block_in_place(|| fs::read_file(ws, args)),
        "list_dir" => tokio::task::block_in_place(|| fs::list_dir(ws, args)),
        "glob" => tokio::task::block_in_place(|| search::glob(ws, args)),
        "grep" => tokio::task::block_in_place(|| search::grep(ws, args)),
        "edit_file" => tokio::task::block_in_place(|| fs::edit_file(ws, args)),
        "write_file" => tokio::task::block_in_place(|| fs::write_file(ws, args)),
        "run_shell" => shell::run(ws, args).await,
        _ => Err(anyhow!("unknown tool: {name}")),
    };
    let text = result.unwrap_or_else(|e| format!("error: {e}"));
    truncate(&text, MAX_RESULT_CHARS)
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": { "type": "object", "properties": properties, "required": required }
        }
    })
}

pub fn definitions() -> Vec<Value> {
    vec![
        tool(
            "read_file",
            "Read a text file in the workspace. Lines are returned numbered. Use start_line/end_line (1-based, inclusive) for large files.",
            json!({
                "path": {"type": "string", "description": "Path relative to the workspace root"},
                "start_line": {"type": "integer"},
                "end_line": {"type": "integer"}
            }),
            &["path"],
        ),
        tool(
            "list_dir",
            "List the entries of a directory (directories end with /).",
            json!({"path": {"type": "string", "description": "Directory, default is the workspace root"}}),
            &[],
        ),
        tool(
            "glob",
            "Find files by glob pattern such as **/*.rs. Respects .gitignore.",
            json!({
                "pattern": {"type": "string"},
                "path": {"type": "string", "description": "Directory to search in, default workspace root"}
            }),
            &["pattern"],
        ),
        tool(
            "grep",
            "Search file contents with a regular expression. Respects .gitignore. Returns path:line: text.",
            json!({
                "pattern": {"type": "string", "description": "Rust regex"},
                "path": {"type": "string"},
                "glob": {"type": "string", "description": "Only search files matching this glob"},
                "case_insensitive": {"type": "boolean"}
            }),
            &["pattern"],
        ),
        tool(
            "edit_file",
            "Replace one exact occurrence of old_string with new_string in a file. Fails if old_string is not found or not unique, so include enough context.",
            json!({
                "path": {"type": "string"},
                "old_string": {"type": "string"},
                "new_string": {"type": "string"}
            }),
            &["path", "old_string", "new_string"],
        ),
        tool(
            "write_file",
            "Create a file or overwrite it completely. Prefer edit_file for changes to existing files.",
            json!({"path": {"type": "string"}, "content": {"type": "string"}}),
            &["path", "content"],
        ),
        tool(
            "run_shell",
            "Run a shell command in the workspace root and return combined output. Windows uses PowerShell, other systems use sh.",
            json!({
                "command": {"type": "string"},
                "timeout_secs": {"type": "integer", "description": "Default 120, max 600"}
            }),
            &["command"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_keeps_short_text_and_notes_long() {
        assert_eq!(truncate("abc", 10), "abc");
        let long = "ก".repeat(50);
        let t = truncate(&long, 10);
        assert!(t.starts_with(&"ก".repeat(10)));
        assert!(t.contains("แสดง 10 จาก 50"));
        assert!(t.starts_with(&format!("{}\n...", "ก".repeat(10))));
    }

    #[test]
    fn every_definition_is_a_known_tool() {
        for d in definitions() {
            assert!(is_known(d["function"]["name"].as_str().unwrap()));
        }
    }
}
