#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct YamlSummary {
    pub lines: usize,
    pub characters: usize,
}

pub fn summarize_yaml(text: &str) -> YamlSummary {
    if text.is_empty() {
        return YamlSummary {
            lines: 0,
            characters: 0,
        };
    }
    let newlines = text.bytes().filter(|&b| b == b'\n').count();
    let lines = newlines + if text.ends_with('\n') { 0 } else { 1 };
    YamlSummary {
        lines,
        characters: text.chars().count(),
    }
}
