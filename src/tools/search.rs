use super::path::Workspace;
use anyhow::{anyhow, Result};
use globset::Glob;
use ignore::WalkBuilder;
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::Value;

const MAX_GLOB: usize = 500;
const MAX_GREP: usize = 200;
const MAX_LINE: usize = 300;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn walker(root: &std::path::Path) -> ignore::Walk {
    WalkBuilder::new(root).require_git(false).build()
}

#[derive(Deserialize)]
struct GlobArgs {
    pattern: String,
    path: Option<String>,
}

pub fn glob(ws: &Workspace, v: &Value) -> Result<String> {
    let a: GlobArgs = serde_json::from_value(v.clone()).map_err(|e| anyhow!("invalid arguments: {e}"))?;
    let base = ws.resolve(a.path.as_deref().unwrap_or("."))?;
    let matcher = Glob::new(&a.pattern)?.compile_matcher();
    let mut found: Vec<String> = Vec::new();
    for entry in walker(&base).flatten() {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let rel = entry.path().strip_prefix(&base).unwrap_or(entry.path());
        if matcher.is_match(rel) {
            found.push(ws.rel(entry.path()));
        }
    }
    found.sort();
    let total = found.len();
    found.truncate(MAX_GLOB);
    if found.is_empty() {
        return Ok("(no matches)".into());
    }
    let mut out = found.join("\n");
    if total > MAX_GLOB {
        out.push_str(&format!("\n... {} more matches", total - MAX_GLOB));
    }
    Ok(out)
}

#[derive(Deserialize)]
struct GrepArgs {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
    case_insensitive: Option<bool>,
}

pub fn grep(ws: &Workspace, v: &Value) -> Result<String> {
    let a: GrepArgs = serde_json::from_value(v.clone()).map_err(|e| anyhow!("invalid arguments: {e}"))?;
    let base = ws.resolve(a.path.as_deref().unwrap_or("."))?;
    let re = RegexBuilder::new(&a.pattern)
        .case_insensitive(a.case_insensitive.unwrap_or(false))
        .build()?;
    let filter = a.glob.as_deref().map(|g| Glob::new(g).map(|g| g.compile_matcher())).transpose()?;
    let mut out: Vec<String> = Vec::new();
    let mut capped = false;
    'files: for entry in walker(&base).flatten() {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        if let Some(f) = &filter {
            let rel = entry.path().strip_prefix(&base).unwrap_or(entry.path());
            if !f.is_match(rel) {
                continue;
            }
        }
        if entry.metadata().map(|m| m.len() > MAX_FILE_BYTES).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else { continue };
        let Ok(text) = String::from_utf8(bytes) else { continue };
        let rel = ws.rel(entry.path());
        for (i, line) in text.lines().enumerate() {
            if re.is_match(line) {
                if out.len() >= MAX_GREP {
                    capped = true;
                    break 'files;
                }
                let shown: String = line.trim().chars().take(MAX_LINE).collect();
                out.push(format!("{rel}:{}: {shown}", i + 1));
            }
        }
    }
    if out.is_empty() {
        return Ok("(no matches)".into());
    }
    let mut text = out.join("\n");
    if capped {
        text.push_str(&format!("\n... capped at {MAX_GREP} matches; narrow the pattern or path"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn grep_and_glob_respect_gitignore() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path()).unwrap();
        std::fs::write(dir.path().join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(dir.path().join("ignored.txt"), "needle\n").unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/a.rs"), "fn needle() {}\n").unwrap();
        let g = grep(&ws, &json!({"pattern":"needle"})).unwrap();
        assert!(g.contains("src/a.rs:1"));
        assert!(!g.contains("ignored.txt"));
        let f = glob(&ws, &json!({"pattern":"*.rs"})).unwrap();
        assert_eq!(f, "src/a.rs");
    }
}
