use std::ops::Range;
use std::time::{Duration, Instant};

use nsh_base::editor::{
    EditorHighlighter, EditorLanguage, EditorText, EditorTextEdit, EditorToken, EditorTokens,
    register_highlighter, register_language,
};

pub static YAML_LANGUAGE: EditorLanguage = EditorLanguage::new("YAML")
    .aliases(&["yaml", "yml"])
    .extensions(&["yaml", "yml"])
    .line_comment("#")
    .tab_size(2);

pub fn register_yaml_language() {
    register_language(&YAML_LANGUAGE);
    register_highlighter("yaml", || Box::new(YamlHighlighter::new()));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineState {
    Normal,
    BlockScalar { min_indent: usize },
}

#[derive(Debug)]
pub struct YamlHighlighter {
    states: Vec<LineState>,
    frontier_line: usize,
}

impl Default for YamlHighlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl YamlHighlighter {
    pub fn new() -> Self {
        Self {
            states: Vec::new(),
            frontier_line: 0,
        }
    }
}

pub fn tokenize_yaml(text: &str) -> Vec<Vec<(Range<usize>, nsh_base::editor::EditorToken)>> {
    let mut state = LineState::Normal;
    text.lines()
        .map(|line| {
            let trimmed = line.trim_end_matches('\r');
            let (tokens, next) = highlight_yaml_line(trimmed, state);
            state = next;
            tokens
        })
        .collect()
}

impl EditorHighlighter for YamlHighlighter {
    fn edited(&mut self, edit: &EditorTextEdit) {
        self.frontier_line = self.frontier_line.min(edit.first_line);
        if edit.first_line < self.states.len() {
            self.states.truncate(edit.first_line);
        }
    }

    fn highlight(
        &mut self,
        text: &EditorText,
        last_line: usize,
        budget: Duration,
        tokens: &mut EditorTokens,
    ) -> bool {
        let start_time = Instant::now();
        let line_count = text.rope().len_lines();
        let target_last = last_line.min(line_count.saturating_sub(1));
        if self.frontier_line >= line_count {
            return true;
        }
        let mut line_buf = String::new();
        while self.frontier_line <= target_last {
            let line_idx = self.frontier_line;
            let state = if line_idx == 0 {
                LineState::Normal
            } else {
                self.states
                    .get(line_idx - 1)
                    .copied()
                    .unwrap_or(LineState::Normal)
            };
            let byte_off = text.rope().line_to_byte(line_idx);
            let _ = text.read_line(byte_off, &mut line_buf);
            let trimmed_line = line_buf.trim_end_matches(['\r', '\n']);
            let (line_tokens, next_state) = highlight_yaml_line(trimmed_line, state);
            tokens.line(line_idx, line_tokens);
            if line_idx < self.states.len() {
                self.states[line_idx] = next_state;
            } else {
                while self.states.len() < line_idx {
                    self.states.push(LineState::Normal);
                }
                self.states.push(next_state);
            }
            self.frontier_line += 1;
            if self.frontier_line > 0
                && start_time.elapsed() >= budget
                && self.frontier_line <= target_last
            {
                return false;
            }
        }
        true
    }

    fn frontier(&self) -> usize {
        self.frontier_line
    }

    fn guess(
        &mut self,
        text: &EditorText,
        first_line: usize,
        offset: usize,
        last_line: usize,
        tokens: &mut EditorTokens,
    ) -> bool {
        let line_count = text.rope().len_lines();
        if first_line >= line_count {
            return false;
        }
        let target_last = last_line.min(line_count.saturating_sub(1));
        let mut line_buf = String::new();
        let mut byte_off = offset;
        let mut state = LineState::Normal;
        for line_idx in first_line..=target_last {
            let has_nl = text.read_line(byte_off, &mut line_buf);
            let step = line_buf.len();
            let trimmed_line = line_buf.trim_end_matches(['\r', '\n']);
            let (line_tokens, next_state) = highlight_yaml_line(trimmed_line, state);
            tokens.line(line_idx, line_tokens);
            state = next_state;
            byte_off += step;
            if !has_nl && step == 0 {
                break;
            }
        }
        true
    }
}

fn leading_spaces(s: &str) -> usize {
    s.bytes().take_while(|b| *b == b' ' || *b == b'\t').count()
}

fn highlight_yaml_line(
    line: &str,
    state: LineState,
) -> (Vec<(Range<usize>, EditorToken)>, LineState) {
    let mut out = Vec::new();
    let indent = leading_spaces(line);
    let trimmed = line[indent..].trim_end();

    if let LineState::BlockScalar { min_indent } = state {
        if trimmed.is_empty() || indent >= min_indent.max(1) {
            if !trimmed.is_empty() {
                out.push((indent..line.len(), EditorToken::String));
            }
            return (out, state);
        }
    }

    if trimmed.is_empty() {
        return (out, LineState::Normal);
    }

    // Full-line comment.
    if trimmed.starts_with('#') {
        out.push((indent..line.len(), EditorToken::Comment));
        return (out, LineState::Normal);
    }

    // Document directives / markers.
    if trimmed == "---"
        || trimmed == "..."
        || trimmed.starts_with("--- ")
        || trimmed.starts_with("%")
    {
        let marker_end = if trimmed.starts_with('%') {
            line.len()
        } else {
            indent + 3
        };
        out.push((indent..marker_end, EditorToken::Keyword));
        if marker_end < line.len() {
            tokenize_value(line, marker_end, &mut out);
        }
        return (out, LineState::Normal);
    }

    let mut pos = indent;
    let bytes = line.as_bytes();

    // Optional sequence entry prefix `- ` (or nested `- - `).
    while pos < bytes.len() && bytes[pos] == b'-' {
        let next = pos + 1;
        if next == bytes.len() || bytes[next] == b' ' || bytes[next] == b'\t' {
            out.push((pos..next, EditorToken::Keyword));
            pos = next;
            while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
                pos += 1;
            }
        } else {
            break;
        }
    }

    if pos >= line.len() {
        return (out, LineState::Normal);
    }
    if bytes[pos] == b'#' {
        out.push((pos..line.len(), EditorToken::Comment));
        return (out, LineState::Normal);
    }

    // Check for mapping key at `pos`: `key:` or `'key':` or `"key":`
    if let Some((key_range, after_colon)) = find_yaml_key(line, pos) {
        out.push((key_range, EditorToken::Attr));
        let rest = line[after_colon..].trim_start();
        let rest_start = line.len() - rest.len();
        if let Some(block_end) = is_block_scalar_header(rest) {
            out.push((rest_start..rest_start + block_end, EditorToken::Keyword));
            let comment_start = rest_start + block_end;
            let after_hdr = line[comment_start..].trim_start();
            if after_hdr.starts_with('#') {
                let c_pos = line.len() - after_hdr.len();
                out.push((c_pos..line.len(), EditorToken::Comment));
            }
            return (
                out,
                LineState::BlockScalar {
                    min_indent: indent + 1,
                },
            );
        }
        tokenize_value(line, after_colon, &mut out);
        return (out, LineState::Normal);
    }

    if let Some(block_end) = is_block_scalar_header(line[pos..].trim_start()) {
        let rest = line[pos..].trim_start();
        let rest_start = line.len() - rest.len();
        out.push((rest_start..rest_start + block_end, EditorToken::Keyword));
        return (
            out,
            LineState::BlockScalar {
                min_indent: indent + 1,
            },
        );
    }

    tokenize_value(line, pos, &mut out);
    (out, LineState::Normal)
}

fn find_yaml_key(line: &str, start: usize) -> Option<(Range<usize>, usize)> {
    let bytes = line.as_bytes();
    if start >= bytes.len() {
        return None;
    }
    let first = bytes[start];
    if first == b'"' || first == b'\'' {
        let mut i = start + 1;
        while i < bytes.len() {
            if bytes[i] == b'\\' && first == b'"' {
                i += 2;
                continue;
            }
            if bytes[i] == first {
                let end_quote = i + 1;
                let mut j = end_quote;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                if j < bytes.len()
                    && bytes[j] == b':'
                    && (j + 1 == bytes.len() || bytes[j + 1] == b' ' || bytes[j + 1] == b'\t')
                {
                    return Some((start..end_quote, j + 1));
                }
                return None;
            }
            i += 1;
        }
        return None;
    }
    if matches!(first, b'{' | b'[' | b'#' | b'&' | b'*' | b'!' | b'|' | b'>') {
        return None;
    }
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b':'
            && (i + 1 == bytes.len() || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t')
        {
            let trimmed_end = line[start..i].trim_end().len() + start;
            if trimmed_end > start {
                return Some((start..trimmed_end, i + 1));
            }
            return None;
        }
        if bytes[i] == b'#' {
            return None;
        }
        i += 1;
    }
    None
}

fn is_block_scalar_header(rest: &str) -> Option<usize> {
    let first = rest.as_bytes().first().copied()?;
    if first != b'|' && first != b'>' {
        return None;
    }
    let mut idx = 1;
    for b in rest.as_bytes()[1..].iter().copied() {
        if matches!(b, b'-' | b'+' | b'0'..=b'9') {
            idx += 1;
        } else {
            break;
        }
    }
    let trailing = rest[idx..].trim_start();
    if trailing.is_empty() || trailing.starts_with('#') {
        Some(idx)
    } else {
        None
    }
}

fn tokenize_value(line: &str, mut pos: usize, out: &mut Vec<(Range<usize>, EditorToken)>) {
    let bytes = line.as_bytes();
    while pos < bytes.len() {
        let b = bytes[pos];
        if matches!(b, b' ' | b'\t' | b',' | b'[' | b']' | b'{' | b'}' | b':') {
            pos += 1;
            continue;
        }
        if b == b'#' && (pos == 0 || matches!(bytes[pos - 1], b' ' | b'\t')) {
            out.push((pos..bytes.len(), EditorToken::Comment));
            return;
        }
        if b == b'"' || b == b'\'' {
            let start = pos;
            pos += 1;
            while pos < bytes.len() {
                if bytes[pos] == b'\\' && b == b'"' {
                    pos = (pos + 2).min(bytes.len());
                    continue;
                }
                if bytes[pos] == b {
                    pos += 1;
                    break;
                }
                pos += 1;
            }
            out.push((start..pos, EditorToken::String));
            continue;
        }
        if b == b'&' || b == b'*' || b == b'!' {
            let start = pos;
            pos += 1;
            while pos < bytes.len()
                && !matches!(bytes[pos], b' ' | b'\t' | b',' | b']' | b'}' | b'#')
            {
                pos += 1;
            }
            out.push((start..pos, EditorToken::Built));
            continue;
        }

        // Plain scalar word/token up to separator or comment
        let start = pos;
        while pos < bytes.len() {
            let c = bytes[pos];
            if matches!(c, b',' | b']' | b'}' | b'#' | b'"' | b'\'')
                || (c == b'#' && pos > start && bytes[pos - 1] == b' ')
                || ((c == b' ' || c == b'\t') && pos + 1 < bytes.len() && bytes[pos + 1] == b'#')
            {
                break;
            }
            if c == b' ' || c == b'\t' {
                // Inside an unquoted line, keep single plain scalar or check sub-tokens by stopping at whitespace
                break;
            }
            pos += 1;
        }
        let word = &line[start..pos];
        if is_yaml_bool_or_null(word) {
            out.push((start..pos, EditorToken::Keyword));
        } else if is_yaml_number(word) {
            out.push((start..pos, EditorToken::Number));
        } else if start < pos {
            // Leave plain strings/scalars highlighted subtly as strings if value follows `:`
            out.push((start..pos, EditorToken::String));
        }
    }
}

fn is_yaml_bool_or_null(s: &str) -> bool {
    matches!(
        s,
        "true"
            | "True"
            | "TRUE"
            | "false"
            | "False"
            | "FALSE"
            | "null"
            | "Null"
            | "NULL"
            | "~"
            | "yes"
            | "Yes"
            | "YES"
            | "no"
            | "No"
            | "NO"
            | "on"
            | "On"
            | "ON"
            | "off"
            | "Off"
            | "OFF"
    )
}

fn is_yaml_number(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let s = s
        .strip_prefix('-')
        .or_else(|| s.strip_prefix('+'))
        .unwrap_or(s);
    if s.is_empty() {
        return false;
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit() || b == b'_');
    }
    if let Some(oct) = s.strip_prefix("0o") {
        return !oct.is_empty() && oct.bytes().all(|b| matches!(b, b'0'..=b'7' | b'_'));
    }
    let mut seen_digit = false;
    let mut seen_dot = false;
    for b in s.bytes() {
        match b {
            b'0'..=b'9' => seen_digit = true,
            b'.' if !seen_dot => seen_dot = true,
            b'_' | b'e' | b'E' => {}
            _ => return false,
        }
    }
    seen_digit
}
