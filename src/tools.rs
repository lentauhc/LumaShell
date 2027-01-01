//! Small independent clients and text editing primitives.
use std::time::{Duration, Instant};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Query,
    Prefs,
    City,
    Finder,
    Address,
    Note,
    Todo,
    ContactName,
    ContactInfo,
    Web,
    NewFolder,
    Timer,
    Library,
    NoteFilter,
}
#[derive(Default, Debug)]
pub struct Editor {
    pub focus: Option<Field>,
    pub caret: usize,
    pub anchor: usize,
    pub undo: Vec<(String, usize)>,
    pub redo: Vec<(String, usize)>,
    pub scroll: f32,
}
impl Editor {
    pub fn focus(&mut self, f: Field, text: &str, select: bool) {
        if self.focus != Some(f) {
            *self = Editor::default();
        }
        self.focus = Some(f);
        self.caret = text.len();
        self.anchor = if select { 0 } else { text.len() };
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub fn jump(&mut self, to: usize, extend: bool) {
        self.caret = to;
        if !extend {
            self.anchor = to;
        }
    }
    pub fn replace(&mut self, text: &str, fragment: &str) -> String {
        let mut s = text.to_owned();
        let sel = self.range();
        if sel.end > text.len()
            || !text.is_char_boundary(sel.start)
            || !text.is_char_boundary(sel.end)
        {
            self.jump(text.len(), false);
            return s;
        }
        let limit: usize = if self.focus == Some(Field::Note) {
            256 * 1024
        } else {
            2048
        };
        let left = limit.saturating_sub(text.len() - sel.len());
        let len = fragment.floor_char_boundary(fragment.len().min(left));
        self.undo.push((s.clone(), self.caret));
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
        s.replace_range(sel.clone(), &fragment[..len]);
        self.jump(sel.start + len, false);
        s
    }
    pub fn restore(&mut self, text: &str, back: bool) -> Option<String> {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let (s, idx) = from.pop()?;
        to.push((text.into(), self.caret));
        self.jump(idx, false);
        Some(s)
    }
}
pub fn previous(s: &str, i: usize) -> usize {
    s[..s.floor_char_boundary(i.min(s.len()))]
        .char_indices()
        .next_back()
        .map(|q| q.0)
        .unwrap_or(0)
}
pub fn next(s: &str, i: usize) -> usize {
    s.ceil_char_boundary((i + 1).min(s.len()))
}
#[cfg(any(windows, test))]
pub fn utf8pos(s: &str, utf16: u32) -> usize {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16() as u32;
    }
    s.len()
}
pub fn number(x: f64) -> String {
    if !x.is_finite() {
        return "—".into();
    }
    if x.abs() >= 1e13 || x != 0. && x.abs() < 1e-8 {
        return format!("{x:.7e}");
    }
    let s = format!("{x:.9}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}
pub fn calculate(s: &str) -> Option<f64> {
    // Shunting yard, including unary minus and parenthesized expressions.
    let s = s
        .replace(',', ".")
        .replace('−', "-")
        .replace('×', "*")
        .replace('÷', "/");
    if s.len() > 256 {
        return None;
    }
    let mut nums = Vec::<f64>::new();
    let mut ops = Vec::new();
    let mut value = false;
    let priority = |c: char| match c {
        '+' | '-' => 1,
        '*' | '/' => 2,
        '~' => 3,
        _ => 0,
    };
    fn apply(nums: &mut Vec<f64>, c: char) -> Option<()> {
        let b = nums.pop()?;
        if c == '~' {
            nums.push(-b);
            return Some(());
        }
        let a = nums.pop()?;
        let v = match c {
            '+' => a + b,
            '-' => a - b,
            '*' => a * b,
            '/' if b != 0. => a / b,
            _ => return None,
        };
        if !v.is_finite() {
            return None;
        }
        nums.push(v);
        Some(())
    }
    let mut it = s.chars().filter(|c| !c.is_whitespace()).peekable();
    while let Some(c) = it.next() {
        match c {
            '0'..='9' | '.' if !value => {
                let mut lit = String::from(c);
                while let Some('0'..='9' | '.') = it.peek() {
                    lit.push(it.next()?);
                }
                nums.push(lit.parse().ok()?);
                value = true;
            }
            '(' if !value => ops.push(c),
            ')' if value => {
                while ops.last() != Some(&'(') {
                    apply(&mut nums, ops.pop()?)?;
                }
                ops.pop();
            }
            '-' if !value => ops.push('~'),
            '+' if !value => (),
            '%' if value => *nums.last_mut()? /= 100.,
            '+' | '-' | '/' | '*' if value => {
                while ops.last().is_some_and(|v| priority(*v) >= priority(c)) {
                    apply(&mut nums, ops.pop()?)?;
                }
                value = false;
                ops.push(c);
            }
            _ => return None,
        }
    }
    if !value {
        return None;
    }
    while let Some(c) = ops.pop() {
        apply(&mut nums, c)?;
    }
    if nums.len() == 1 && nums[0].is_finite() {
        Some(nums[0])
    } else {
        None
    }
}
#[derive(Default)]
pub struct Calc {
    pub input: String,
    pub history: String,
    pub ready: bool,
    pub error: bool,
}
impl Calc {
    pub fn display(&self) -> &str {
        if self.error {
            "—"
        } else if self.input.is_empty() {
            "0"
        } else {
            &self.input
        }
    }
    pub fn key(&mut self, key: &str) {
        if key == "AC" || key == "C" {
            *self = Self::default();
            return;
        }
        if self.error {
            *self = Self::default();
        }
        let op = |c: char| "+−×÷-*/".contains(c);
        if self.ready
            && key
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() || c == '.')
        {
            self.input.clear();
        }
        self.ready = false;
        match key {
            "=" => {
                let before = self.display().to_string();
                self.history = format!("{before} =");
                if let Some(v) = calculate(&before) {
                    self.input = number(v);
                } else {
                    self.error = true;
                }
                self.ready = true;
            }
            "±" => {
                if let Some(x) = calculate(self.display()) {
                    self.input = number(-x);
                }
            }
            "%" => {
                if let Some(v) = calculate(self.display()) {
                    self.input = number(v * 0.01);
                }
            }
            "⌫" => {
                self.input.pop();
            }
            "." | "," => {
                if !self
                    .input
                    .rsplit(op)
                    .next()
                    .unwrap_or_default()
                    .contains('.')
                {
                    if self.input.is_empty() || self.input.ends_with(op) {
                        self.input.push('0');
                    }
                    self.input.push('.');
                }
            }
            _ if key.len() <= 4 && self.input.len() < 48 => {
                if key.starts_with(op) {
                    if self.input.ends_with(op) {
                        self.input.pop();
                    }
                    if self.input.is_empty() {
                        self.input.push('0');
                    }
                } else if self.input == "0" {
                    self.input.clear();
                }
                self.input.push_str(key);
            }
            _ => (),
        }
    }
}
#[derive(Default)]
pub struct Watch {
    pub elapsed: Duration,
    pub since: Option<Instant>,
    pub laps: Vec<Duration>,
}
impl Watch {
    pub fn value(&self) -> Duration {
        self.elapsed + self.since.map(|i| i.elapsed()).unwrap_or_default()
    }
    pub fn toggle(&mut self) {
        if let Some(t) = self.since.take() {
            self.elapsed += t.elapsed();
        } else {
            self.since = Some(Instant::now())
        }
    }
    pub fn lap(&mut self) {
        if self.since.is_some() {
            self.laps.insert(0, self.value());
            self.laps.truncate(99);
        } else {
            *self = Self::default()
        }
    }
}
pub fn duration(d: Duration, hundredths: bool) -> String {
    let s = d.as_secs();
    if hundredths {
        format!("{:02}:{:02}.{:02}", s / 60, s % 60, d.subsec_millis() / 10)
    } else {
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }
}
pub fn web_target(s: &str) -> String {
    let s = s.trim();
    if s.starts_with("https://") || s.starts_with("http://") {
        return s.into();
    }
    if !s.contains(char::is_whitespace) && s.contains('.') && !s.contains(':') && !s.contains('\\')
    {
        return format!("https://{s}");
    }
    let mut url = "https://www.google.com/search?q=".to_owned();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            url.push(b as char)
        } else {
            url.push_str(&format!("%{b:02X}"))
        }
    }
    url
}
