use super::path::Workspace;
use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

const MAX_READ_BYTES: u64 = 5 * 1024 * 1024;
const MAX_LIST_ENTRIES: usize = 500;
const PREVIEW_LINES: usize = 400;

#[derive(Clone)]
pub struct Preview {
    pub title: String,
    pub lines: Vec<String>,
}

fn args<T: for<'de> Deserialize<'de>>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| anyhow!("invalid arguments: {e}"))
}

#[derive(Deserialize)]
struct ReadArgs {
    path: String,
    start_line: Option<usize>,
    end_line: Option<usize>,
}

pub fn read_file(ws: &Workspace, v: &Value) -> Result<String> {
    let a: ReadArgs = args(v)?;
    let path = ws.resolve(&a.path)?;
    let meta = std::fs::metadata(&path).with_context(|| format!("cannot read {}", a.path))?;
    if meta.is_dir() {
        bail!("{} is a directory; use list_dir", a.path);
    }
    if meta.len() > MAX_READ_BYTES {
        bail!("file too large ({} bytes)", meta.len());
    }
    let bytes = std::fs::read(&path)?;
    let text = String::from_utf8(bytes).map_err(|_| anyhow!("{} is not a UTF-8 text file", a.path))?;
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let start = a.start_line.unwrap_or(1).max(1);
    let end = a.end_line.unwrap_or(total).min(total);
    if total == 0 {
        return Ok("(empty file)".into());
    }
    if start > total || start > end {
        bail!("line range {start}-{end} is outside the file ({total} lines)");
    }
    let body: Vec<String> = lines[start - 1..end]
        .iter()
        .enumerate()
        .map(|(i, l)| format!("{}\t{}", start + i, l))
        .collect();
    Ok(format!("{}\n[lines {start}-{end} of {total}]", body.join("\n")))
}

#[derive(Deserialize)]
struct ListArgs {
    path: Option<String>,
}

pub fn list_dir(ws: &Workspace, v: &Value) -> Result<String> {
    let a: ListArgs = args(v)?;
    let path = ws.resolve(a.path.as_deref().unwrap_or("."))?;
    let mut names: Vec<String> = std::fs::read_dir(&path)
        .with_context(|| format!("cannot list {}", ws.rel(&path)))?
        .filter_map(|e| e.ok())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();
    let total = names.len();
    names.truncate(MAX_LIST_ENTRIES);
    let mut out = names.join("\n");
    if total > MAX_LIST_ENTRIES {
        out.push_str(&format!("\n... {} more entries", total - MAX_LIST_ENTRIES));
    }
    if out.is_empty() {
        out = "(empty directory)".into();
    }
    Ok(out)
}

#[derive(Deserialize)]
struct EditArgs {
    path: String,
    old_string: String,
    new_string: String,
}

pub fn apply_edit(content: &str, old: &str, new: &str) -> Result<String> {
    if old.is_empty() {
        bail!("old_string must not be empty");
    }
    if old == new {
        bail!("old_string and new_string are identical");
    }
    let (old, new) = if !content.contains(old) && content.contains("\r\n") {
        (old.replace("\r\n", "\n").replace('\n', "\r\n"), new.replace("\r\n", "\n").replace('\n', "\r\n"))
    } else {
        (old.to_string(), new.to_string())
    };
    match content.matches(old.as_str()).count() {
        0 => bail!("old_string not found in file; read the file again and copy the text exactly"),
        1 => Ok(content.replacen(old.as_str(), &new, 1)),
        n => bail!("old_string is not unique ({n} matches); include more surrounding lines"),
    }
}

pub fn edit_file(ws: &Workspace, v: &Value) -> Result<String> {
    let a: EditArgs = args(v)?;
    let path = ws.resolve(&a.path)?;
    let content = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", a.path))?;
    let updated = apply_edit(&content, &a.old_string, &a.new_string)?;
    std::fs::write(&path, updated)?;
    Ok(format!("edited {}", a.path))
}

#[derive(Deserialize)]
struct WriteArgs {
    path: String,
    content: String,
}

pub fn write_file(ws: &Workspace, v: &Value) -> Result<String> {
    let a: WriteArgs = args(v)?;
    let path = ws.resolve(&a.path)?;
    if path.is_dir() {
        bail!("{} is a directory", a.path);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, &a.content)?;
    Ok(format!("wrote {} ({} bytes)", a.path, a.content.len()))
}

fn clip(lines: Vec<String>) -> Vec<String> {
    let total = lines.len();
    let mut out: Vec<String> = lines.into_iter().take(PREVIEW_LINES).collect();
    if total > PREVIEW_LINES {
        out.push(format!("... (+{} บรรทัด)", total - PREVIEW_LINES));
    }
    out
}

pub fn preview(ws: &Workspace, name: &str, v: &Value) -> Result<Preview> {
    match name {
        "edit_file" => {
            let a: EditArgs = args(v)?;
            let path = ws.resolve(&a.path)?;
            let content = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", a.path))?;
            apply_edit(&content, &a.old_string, &a.new_string)?;
            let mut lines = clip(a.old_string.lines().map(|l| format!("- {l}")).collect());
            lines.extend(clip(a.new_string.lines().map(|l| format!("+ {l}")).collect()));
            Ok(Preview { title: format!("แก้ไฟล์ {}", a.path), lines })
        }
        "write_file" => {
            let a: WriteArgs = args(v)?;
            let path = ws.resolve(&a.path)?;
            let kind = if path.exists() { "เขียนทับ" } else { "สร้างไฟล์" };
            let n = a.content.lines().count();
            Ok(Preview {
                title: format!("{kind} {} ({n} บรรทัด)", a.path),
                lines: clip(a.content.lines().map(|l| format!("+ {l}")).collect()),
            })
        }
        _ => bail!("no preview for {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn edit_requires_exactly_one_match() {
        assert_eq!(apply_edit("a b c", "b", "X").unwrap(), "a X c");
        assert!(apply_edit("a b b", "b", "X").unwrap_err().to_string().contains("not unique"));
        assert!(apply_edit("a b", "z", "X").unwrap_err().to_string().contains("not found"));
        assert!(apply_edit("a", "", "X").is_err());
        assert!(apply_edit("a", "a", "a").is_err());
    }

    #[test]
    fn edit_matches_crlf_files() {
        let out = apply_edit("one\r\ntwo\r\nthree\r\n", "one\ntwo", "1\n2").unwrap();
        assert_eq!(out, "1\r\n2\r\nthree\r\n");
    }

    #[test]
    fn edit_and_read_through_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path()).unwrap();
        write_file(&ws, &json!({"path":"d/f.txt","content":"l1\nl2\nl3\n"})).unwrap();
        let out = read_file(&ws, &json!({"path":"d/f.txt","start_line":2,"end_line":3})).unwrap();
        assert!(out.starts_with("2\tl2\n3\tl3"));
        edit_file(&ws, &json!({"path":"d/f.txt","old_string":"l2","new_string":"two"})).unwrap();
        assert!(std::fs::read_to_string(dir.path().join("d/f.txt")).unwrap().contains("two"));
        assert!(edit_file(&ws, &json!({"path":"../x","old_string":"a","new_string":"b"})).is_err());
        assert!(preview(&ws, "edit_file", &json!({"path":"d/f.txt","old_string":"nope","new_string":"b"})).is_err());
    }
}
