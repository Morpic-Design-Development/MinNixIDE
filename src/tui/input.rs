use unicode_width::UnicodeWidthChar;

#[derive(Default)]
pub struct Input {
    chars: Vec<char>,
    cursor: usize,
}

pub struct Layout {
    pub lines: Vec<String>,
    pub cursor_row: usize,
    pub cursor_col: usize,
}

fn char_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

fn is_mark(c: char) -> bool {
    c != '\n' && char_width(c) == 0
}

impl Input {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
    }

    pub fn set(&mut self, s: &str) {
        self.clear();
        self.insert_str(s);
    }

    pub fn take(&mut self) -> String {
        let text = self.text();
        self.clear();
        text
    }

    pub fn insert(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    pub fn insert_str(&mut self, s: &str) {
        for c in s.replace("\r\n", "\n").chars() {
            match c {
                '\r' | '\n' => self.insert('\n'),
                '\t' => (0..4).for_each(|_| self.insert(' ')),
                c if c.is_control() => {}
                c => self.insert(c),
            }
        }
    }

    pub fn newline(&mut self) {
        self.insert('\n');
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub fn left(&mut self) {
        if self.cursor == 0 {
            return;
        }
        self.cursor -= 1;
        while self.cursor > 0 && is_mark(self.chars[self.cursor]) {
            self.cursor -= 1;
        }
    }

    pub fn right(&mut self) {
        if self.cursor >= self.chars.len() {
            return;
        }
        self.cursor += 1;
        while self.cursor < self.chars.len() && is_mark(self.chars[self.cursor]) {
            self.cursor += 1;
        }
    }

    fn line_start(&self) -> usize {
        self.chars[..self.cursor].iter().rposition(|&c| c == '\n').map(|i| i + 1).unwrap_or(0)
    }

    fn line_end(&self) -> usize {
        self.chars[self.cursor..].iter().position(|&c| c == '\n').map(|i| self.cursor + i).unwrap_or(self.chars.len())
    }

    pub fn home(&mut self) {
        self.cursor = self.line_start();
    }

    pub fn end(&mut self) {
        self.cursor = self.line_end();
    }

    fn column(&self) -> usize {
        self.chars[self.line_start()..self.cursor].iter().map(|&c| char_width(c)).sum()
    }

    fn move_to_column(&mut self, start: usize, end: usize, column: usize) {
        let mut col = 0;
        let mut i = start;
        while i < end && col + char_width(self.chars[i]) <= column {
            col += char_width(self.chars[i]);
            i += 1;
        }
        while i < end && is_mark(self.chars[i]) {
            i += 1;
        }
        self.cursor = i;
    }

    pub fn up(&mut self) {
        let start = self.line_start();
        if start == 0 {
            return;
        }
        let column = self.column();
        let prev_end = start - 1;
        let prev_start = self.chars[..prev_end].iter().rposition(|&c| c == '\n').map(|i| i + 1).unwrap_or(0);
        self.move_to_column(prev_start, prev_end, column);
    }

    pub fn down(&mut self) {
        let end = self.line_end();
        if end >= self.chars.len() {
            return;
        }
        let column = self.column();
        let next_start = end + 1;
        let next_end = self.chars[next_start..].iter().position(|&c| c == '\n').map(|i| next_start + i).unwrap_or(self.chars.len());
        self.move_to_column(next_start, next_end, column);
    }

    pub fn layout(&self, width: usize) -> Layout {
        let width = width.max(1);
        let mut lines = vec![String::new()];
        let (mut row, mut col) = (0usize, 0usize);
        let mut cursor = (0usize, 0usize);
        for (i, &c) in self.chars.iter().enumerate() {
            if c == '\n' {
                if i == self.cursor {
                    cursor = (row, col);
                }
                row += 1;
                col = 0;
                lines.push(String::new());
                continue;
            }
            let w = char_width(c);
            if col > 0 && col + w > width {
                row += 1;
                col = 0;
                lines.push(String::new());
            }
            if i == self.cursor {
                cursor = (row, col);
            }
            lines[row].push(c);
            col += w;
        }
        if self.cursor >= self.chars.len() {
            if col >= width {
                row += 1;
                col = 0;
                lines.push(String::new());
            }
            cursor = (row, col);
        }
        Layout { lines, cursor_row: cursor.0, cursor_col: cursor.1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    fn typed(s: &str) -> Input {
        let mut i = Input::default();
        i.insert_str(s);
        i
    }

    #[test]
    fn insert_and_take() {
        let mut i = typed("hello");
        i.newline();
        i.insert_str("world");
        assert_eq!(i.text(), "hello\nworld");
        assert_eq!(i.take(), "hello\nworld");
        assert!(i.is_empty());
    }

    #[test]
    fn paste_normalizes_crlf_and_controls() {
        let i = typed("a\r\nb\tc\u{1b}[31m");
        assert_eq!(i.text(), "a\nb    c[31m");
    }

    #[test]
    fn backspace_and_delete_in_the_middle() {
        let mut i = typed("abcd");
        i.left();
        i.left();
        i.backspace();
        assert_eq!(i.text(), "acd");
        i.delete();
        assert_eq!(i.text(), "ad");
        i.home();
        i.backspace();
        assert_eq!(i.text(), "ad");
    }

    #[test]
    fn thai_marks_stay_attached_when_moving() {
        let mut i = typed("กิน");
        i.left();
        i.left();
        i.insert('x');
        assert_eq!(i.text(), "xกิน");
        let mut i = typed("สวัสดี");
        i.home();
        i.right();
        i.right();
        i.insert('|');
        assert_eq!(i.text(), "สวั|สดี");
    }

    #[test]
    fn thai_backspace_removes_one_codepoint() {
        let mut i = typed("ดี");
        i.backspace();
        assert_eq!(i.text(), "ด");
    }

    #[test]
    fn thai_layout_uses_display_width() {
        let i = typed("สวัสดีครับ");
        let l = i.layout(40);
        assert_eq!(l.lines, vec!["สวัสดีครับ"]);
        assert_eq!(l.cursor_col, UnicodeWidthStr::width("สวัสดีครับ"));
        assert_eq!(l.cursor_col, 7);
    }

    #[test]
    fn layout_wraps_at_width() {
        let i = typed("abcdefghij");
        let l = i.layout(4);
        assert_eq!(l.lines, vec!["abcd", "efgh", "ij"]);
        assert_eq!((l.cursor_row, l.cursor_col), (2, 2));
    }

    #[test]
    fn layout_cursor_after_exactly_full_line_moves_down() {
        let i = typed("abcd");
        let l = i.layout(4);
        assert_eq!(l.lines.len(), 2);
        assert_eq!((l.cursor_row, l.cursor_col), (1, 0));
    }

    #[test]
    fn wide_chars_wrap_by_columns() {
        let i = typed("日本語");
        let l = i.layout(4);
        assert_eq!(l.lines, vec!["日本", "語"]);
    }

    #[test]
    fn up_down_keep_column_across_lines() {
        let mut i = typed("abcdef");
        i.newline();
        i.insert_str("xy");
        i.newline();
        i.insert_str("12345");
        i.up();
        assert_eq!(i.layout(20).cursor_row, 1);
        assert_eq!(i.layout(20).cursor_col, 2);
        i.up();
        assert_eq!(i.layout(20).cursor_row, 0);
        assert_eq!(i.layout(20).cursor_col, 2);
        i.down();
        i.down();
        assert_eq!(i.layout(20).cursor_row, 2);
        i.down();
        assert_eq!(i.layout(20).cursor_row, 2);
    }

    #[test]
    fn home_and_end_stay_on_the_line() {
        let mut i = typed("ab");
        i.newline();
        i.insert_str("cd");
        i.home();
        i.insert('>');
        assert_eq!(i.text(), "ab\n>cd");
        i.end();
        i.insert('<');
        assert_eq!(i.text(), "ab\n>cd<");
    }
}
