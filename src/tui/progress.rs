pub struct Item {
    pub label: String,
    pub done: bool,
}

#[derive(Default)]
pub struct Progress {
    items: Vec<Item>,
}

pub fn tool_label(name: &str, summary: &str) -> String {
    let verb = match name {
        "read_file" => "Reading",
        "list_dir" => "Listing",
        "glob" => "Finding",
        "grep" => "Searching",
        "edit_file" => "Editing",
        "write_file" => "Writing",
        "run_shell" => "Running",
        other => return format!("{other} {summary}").trim().to_string(),
    };
    format!("{verb} {summary}").trim().to_string()
}

impl Progress {
    pub fn start(&mut self, label: String) {
        self.finish_all();
        self.items.push(Item { label, done: false });
    }

    pub fn finish(&mut self) {
        if let Some(item) = self.items.iter_mut().rev().find(|i| !i.done) {
            item.done = true;
        }
    }

    fn finish_all(&mut self) {
        self.items.iter_mut().for_each(|i| i.done = true);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn running(&self) -> bool {
        self.items.iter().any(|i| !i.done)
    }

    pub fn visible(&self, max: usize) -> &[Item] {
        &self.items[self.items.len().saturating_sub(max)..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_use_present_participles() {
        assert_eq!(tool_label("read_file", "src/session.js"), "Reading src/session.js");
        assert_eq!(tool_label("edit_file", "a.jsx"), "Editing a.jsx");
        assert_eq!(tool_label("mystery", ""), "mystery");
    }

    #[test]
    fn start_finishes_previous_and_finish_marks_last() {
        let mut p = Progress::default();
        assert!(p.is_empty() && !p.running());
        p.start("Reading a".into());
        assert!(p.running());
        p.start("Editing b".into());
        assert!(p.visible(5)[0].done && !p.visible(5)[1].done);
        p.finish();
        assert!(!p.running());
    }

    #[test]
    fn visible_keeps_the_newest() {
        let mut p = Progress::default();
        for i in 0..6 {
            p.start(format!("step {i}"));
        }
        let v = p.visible(3);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].label, "step 3");
        p.clear();
        assert!(p.is_empty());
    }
}
