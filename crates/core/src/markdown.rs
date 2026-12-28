//! A small Markdown reader for chat answers: headings, paragraphs, lists,
//! quotes, rules, fenced code and inline bold/italic/code/links. Fences
//! marked `mermaid` become [`Block::Diagram`] for the shell to draw.
//! Anything unrecognised stays plain text; nothing is ever fatal.

/// One styled piece of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// A link target, when this run came from `[text](url)`.
    pub link: Option<String>,
}
impl Run {
    fn new(text: &str) -> Self {
        Self { text: text.to_string(), bold: false, italic: false, code: false, link: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// A heading; the level is 1..=6.
    Head(u8, Vec<Run>),
    Para(Vec<Run>),
    /// `- item` lines.
    Items(Vec<Vec<Run>>),
    /// `1. item` lines, numbered from the first number seen.
    Numbered(usize, Vec<Vec<Run>>),
    Quote(Vec<Vec<Run>>),
    Rule,
    Code(String),
    Diagram(String),
}

/// Parse a whole answer into blocks.
pub fn parse(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut lines = text.lines().peekable();
    let mut para: Vec<String> = Vec::new();
    let flush = |out: &mut Vec<Block>, para: &mut Vec<String>| {
        if !para.is_empty() {
            out.push(Block::Para(inline(&para.join(" "))));
            para.clear();
        }
    };
    while let Some(raw) = lines.next() {
        let line = raw.trim_end();
        let t = line.trim();
        if t.starts_with("```") {
            flush(&mut out, &mut para);
            let lang = t.trim_start_matches('`').trim();
            let mut src = String::new();
            for l in lines.by_ref() {
                if l.trim_start().starts_with("```") {
                    break;
                }
                src.push_str(l);
                src.push('\n');
            }
            if lang.eq_ignore_ascii_case("mermaid") {
                out.push(Block::Diagram(src));
            } else {
                out.push(Block::Code(src));
            }
            continue;
        }
        if t.is_empty() {
            flush(&mut out, &mut para);
            continue;
        }
        let n = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&n) && t.as_bytes().get(n) == Some(&b' ') {
            flush(&mut out, &mut para);
            out.push(Block::Head(n as u8, inline(t[n..].trim())));
            continue;
        }
        if t == "---" || t == "***" || t == "___" {
            flush(&mut out, &mut para);
            out.push(Block::Rule);
            continue;
        }
        if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            flush(&mut out, &mut para);
            if let Some(Block::Items(items)) = out.last_mut() {
                items.push(inline(item));
            } else {
                out.push(Block::Items(vec![inline(item)]));
            }
            continue;
        }
        if let Some((num, item)) = numbered(t) {
            flush(&mut out, &mut para);
            match out.last_mut() {
                Some(Block::Numbered(start, items)) if num == *start + items.len() => items.push(inline(item)),
                _ => out.push(Block::Numbered(num, vec![inline(item)])),
            }
            continue;
        }
        if let Some(q) = t.strip_prefix("> ") {
            flush(&mut out, &mut para);
            if let Some(Block::Quote(items)) = out.last_mut() {
                items.push(inline(q));
            } else {
                out.push(Block::Quote(vec![inline(q)]));
            }
            continue;
        }
        para.push(t.to_string());
    }
    flush(&mut out, &mut para);
    out
}

/// `1. text` → `(1, "text")`.
fn numbered(t: &str) -> Option<(usize, &str)> {
    let (num, rest) = t.split_once('.')?;
    if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
        rest.strip_prefix(' ').map(|r| (num.parse().unwrap_or(1), r))
    } else {
        None
    }
}

/// Inline styles, left to right. An unclosed marker stays literal.
pub fn inline(text: &str) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(r) = take_code(rest, &mut out) {
            rest = r;
        } else if let Some((label, url, r)) = take_link(rest) {
            let mut run = Run::new(&label);
            run.link = Some(url);
            push(&mut out, run);
            rest = r;
        } else if rest.starts_with("**") || rest.starts_with("__") {
            if let Some((inner, r)) = take_marked(rest, "**", 2) {
                let mut run = Run::new(inner);
                run.bold = true;
                push(&mut out, run);
                rest = r;
            } else if let Some((inner, r)) = take_marked(rest, "__", 2) {
                let mut run = Run::new(inner);
                run.bold = true;
                push(&mut out, run);
                rest = r;
            } else {
                push(&mut out, Run::new(&rest[..2]));
                rest = &rest[2..];
            }
        } else if let Some((inner, r)) = take_marked(rest, "**", 2) {
            let mut run = Run::new(inner);
            run.bold = true;
            push(&mut out, run);
            rest = r;
        } else if let Some((inner, r)) = take_marked(rest, "*", 1) {
            let mut run = Run::new(inner);
            run.italic = true;
            push(&mut out, run);
            rest = r;
        } else if let Some((inner, r)) = take_marked(rest, "__", 2) {
            let mut run = Run::new(inner);
            run.bold = true;
            push(&mut out, run);
            rest = r;
        } else if let Some((inner, r)) = take_marked(rest, "_", 1) {
            let mut run = Run::new(inner);
            run.italic = true;
            push(&mut out, run);
            rest = r;
        } else {
            // One plain character; the next loop tries a marker again.
            let mut it = rest.char_indices();
            let (_, ch) = it.next().unwrap();
            let end = it.next().map_or(rest.len(), |(i, _)| i);
            push(&mut out, Run::new(&rest[..end]));
            rest = &rest[end..];
            let _ = ch;
        }
    }
    out
}

fn push(out: &mut Vec<Run>, run: Run) {
    if run.text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.bold == run.bold && last.italic == run.italic && last.code == run.code && last.link == run.link {
            last.text.push_str(&run.text);
            return;
        }
    }
    out.push(run);
}

/// `` `code` `` at the start of `rest`, if closed.
fn take_code<'a>(rest: &'a str, out: &mut Vec<Run>) -> Option<&'a str> {
    let inner = rest.strip_prefix('`')?;
    let (code, r) = inner.split_once('`')?;
    let mut run = Run::new(code);
    run.code = true;
    push(out, run);
    Some(r)
}

/// `[label](url)` at the start of `rest`.
fn take_link(rest: &str) -> Option<(String, String, &str)> {
    let inner = rest.strip_prefix('[')?;
    let (label, after) = inner.split_once("](")?;
    let (url, r) = after.split_once(')')?;
    Some((label.to_string(), url.to_string(), r))
}

/// `**inner**` or `*inner*` at the start of `rest`, if closed.
fn take_marked<'a>(rest: &'a str, mark: &str, n: usize) -> Option<(&'a str, &'a str)> {
    let inner = rest.strip_prefix(mark)?;
    let (body, r) = inner.split_once(mark)?;
    // A lone `_` inside a word is not emphasis.
    if n == 1 && mark == "_" && rest.chars().nth(1).is_some_and(char::is_alphanumeric) {
        return None;
    }
    Some((body, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_and_inline_styles() {
        let blocks = parse("# Title\n\nSome **bold** and *ital* and `code` and [link](https://x.y).\n\n- one\n- two\n\n```rust\nfn main() {}\n```\n\n> quoted\n\n---\n");
        assert_eq!(blocks.len(), 6);
        assert_eq!(blocks[0], Block::Head(1, vec![Run::new("Title")]));
        let Block::Para(runs) = &blocks[1] else { panic!() };
        assert!(runs.iter().any(|r| r.text == "bold" && r.bold));
        assert!(runs.iter().any(|r| r.text == "ital" && r.italic));
        assert!(runs.iter().any(|r| r.text == "code" && r.code));
        assert!(runs.iter().any(|r| r.text == "link" && r.link.as_deref() == Some("https://x.y")));
        assert_eq!(blocks[2], Block::Items(vec![vec![Run::new("one")], vec![Run::new("two")]]));
        assert_eq!(blocks[3], Block::Code("fn main() {}\n".into()));
        assert_eq!(blocks[4], Block::Quote(vec![vec![Run::new("quoted")]]));
        assert_eq!(blocks[5], Block::Rule);
    }

    #[test]
    fn mermaid_fence_and_numbered_lists() {
        let blocks = parse("```mermaid\nflowchart TD\n  A --> B\n```\n\n1. first\n2. second\n");
        assert_eq!(blocks[0], Block::Diagram("flowchart TD\n  A --> B\n".into()));
        assert_eq!(blocks[1], Block::Numbered(1, vec![vec![Run::new("first")], vec![Run::new("second")]]));
    }

    #[test]
    fn unclosed_markers_stay_literal() {
        let runs = inline("a **b and c *d");
        assert_eq!(runs.iter().map(|r| r.text.as_str()).collect::<String>(), "a **b and c *d");
        assert!(runs.iter().all(|r| !r.bold && !r.italic));
    }
}
