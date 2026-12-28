//! Markdown in the chat transcript: styled text, code blocks, and
//! flowcharts drawn from ` ```mermaid ` fences. Layout is computed once
//! and shared by measuring and painting, so the scroll height matches.
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::markdown::{self, Block, Run};
use smooth_core::rect;

const BODY: f32 = 13.5;
const CODE: f32 = 12.5;
const PAD_X: f32 = 12.0;
const GAP: f32 = 10.0;

/// One laid-out line of styled text, at a given size and weight.
pub struct Line {
    pub spans: Vec<Run>,
    pub size: f32,
    pub weight: u16,
    pub h: f32,
}
pub(crate) enum Part {
    Lines(Vec<Line>),
    Code(String),
    Diagram(Flow),
    Rule,
}
pub(crate) struct Layout(pub(crate) Vec<Part>);

impl Layout {
    pub fn height(&self) -> f32 {
        let mut h = 0.0;
        for (i, p) in self.0.iter().enumerate() {
            if i > 0 {
                h += GAP;
            }
            h += match p {
                Part::Lines(lines) => lines.iter().map(|l| l.h).sum(),
                Part::Code(src) => 12.0 + src.lines().count().max(1) as f32 * (CODE + 6.0),
                Part::Diagram(f) => f.height,
                Part::Rule => 10.0,
            };
        }
        h
    }
}

/// Lay an answer out at `w` wide.
pub fn layout(ui: &Ui, text: &str, w: f32) -> Layout {
    let mut parts: Vec<Part> = Vec::new();
    for block in markdown::parse(text) {
        match block {
            Block::Head(n, runs) => {
                let (size, weight) = match n {
                    1 => (20.0, 600),
                    2 => (17.0, 600),
                    3 => (15.0, 600),
                    _ => (BODY, 600),
                };
                parts.push(Part::Lines(wrap(ui, runs, size, weight, w - PAD_X * 2.0)));
            }
            Block::Para(runs) => parts.push(Part::Lines(wrap(ui, runs, BODY, 400, w - PAD_X * 2.0))),
            Block::Items(items) => {
                let mut lines: Vec<Line> = Vec::new();
                for item in items {
                    let mut first = true;
                    for mut line in wrap(ui, item, BODY, 400, w - PAD_X * 2.0 - 18.0) {
                        if first {
                            line.spans.insert(0, Run { text: "•  ".into(), bold: false, italic: false, code: false, link: None });
                            first = false;
                        } else {
                            line.spans.insert(0, Run { text: "    ".into(), bold: false, italic: false, code: false, link: None });
                        }
                        lines.push(line);
                    }
                }
                parts.push(Part::Lines(lines));
            }
            Block::Numbered(start, items) => {
                let mut lines: Vec<Line> = Vec::new();
                for (i, item) in items.into_iter().enumerate() {
                    let mut first = true;
                    for mut line in wrap(ui, item, BODY, 400, w - PAD_X * 2.0 - 24.0) {
                        let mark = if first { format!("{}.  ", start + i) } else { "     ".to_string() };
                        line.spans.insert(0, Run { text: mark, bold: false, italic: false, code: false, link: None });
                        first = false;
                        lines.push(line);
                    }
                }
                parts.push(Part::Lines(lines));
            }
            Block::Quote(items) => {
                let mut lines: Vec<Line> = Vec::new();
                for item in items {
                    lines.extend(wrap(ui, item, BODY, 400, w - PAD_X * 2.0 - 14.0));
                }
                parts.push(Part::Lines(lines));
            }
            Block::Rule => parts.push(Part::Rule),
            Block::Code(src) => parts.push(Part::Code(src)),
            Block::Diagram(src) => match Flow::parse(ui, &src) {
                Some(f) => parts.push(Part::Diagram(f)),
                None => parts.push(Part::Code(src)),
            },
        }
    }
    Layout(parts)
}

/// Word-wrap styled runs into lines that fit `w`.
fn wrap(ui: &Ui, runs: Vec<Run>, size: f32, weight: u16, w: f32) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut cur: Vec<Run> = Vec::new();
    let mut cur_w = 0.0;
    let flush = |lines: &mut Vec<Line>, cur: &mut Vec<Run>| {
        let h = size * 1.4;
        lines.push(Line { spans: std::mem::take(cur), size, weight, h });
    };
    for run in runs {
        for word in run.text.split_inclusive(' ') {
            let mut r = run.clone();
            r.text = word.to_string();
            let ww = ui.p.measure(
                word,
                size,
                if r.bold {
                    600
                } else if r.italic {
                    400
                } else {
                    weight
                },
            );
            let space = if cur.is_empty() && word.trim().is_empty() { 0.0 } else { ww };
            if !cur.is_empty() && cur_w + space > w {
                flush(&mut lines, &mut cur);
                cur_w = 0.0;
                let trimmed = word.trim_start();
                if trimmed.is_empty() {
                    continue;
                }
                r.text = trimmed.to_string();
                cur_w = ui.p.measure(trimmed, size, if r.bold { 600 } else { weight });
            } else {
                cur_w += space;
            }
            if let Some(last) = cur.last_mut() {
                if last.bold == r.bold && last.italic == r.italic && last.code == r.code && last.link == r.link {
                    last.text.push_str(&r.text);
                    continue;
                }
            }
            cur.push(r);
        }
    }
    if !cur.is_empty() || lines.is_empty() {
        flush(&mut lines, &mut cur);
    }
    // Drop a trailing blank line left by an empty paragraph.
    if lines.len() > 1 && lines.last().is_some_and(|l| l.spans.iter().all(|s| s.text.trim().is_empty())) {
        lines.pop();
    }
    lines
}

/// Paint a laid-out answer into `a` (tall enough); returns how far it went.
pub fn draw(ui: &mut Ui, layout: &Layout, mut a: smooth_core::Rect) {
    let c = ui.c;
    for (i, part) in layout.0.iter().enumerate() {
        if i > 0 {
            a.cut_top(GAP);
        }
        match part {
            Part::Lines(lines) => {
                for line in lines {
                    a.cut_top(line.h);
                    let mut x = a.x + PAD_X;
                    for span in &line.spans {
                        let w = ui.p.measure(&span.text, line.size, if span.bold { 600 } else { line.weight });
                        let col = if span.code {
                            c.accent
                        } else if span.link.is_some() {
                            c.accent
                        } else {
                            c.text
                        };
                        ui.p.text(
                            &span.text,
                            rect(x, a.y, w.max(1.0), line.h),
                            TextStyle { size: line.size, weight: if span.bold { 600 } else { line.weight }, align: Align::Left, color: col, wrap: false },
                        );
                        x += w;
                    }
                }
            }
            Part::Code(src) => {
                let n = src.lines().count().max(1);
                let h = 12.0 + n as f32 * (CODE + 6.0);
                let r = a.cut_top(h);
                ui.p.fill(r, 10.0, c.card);
                let mut q = r.inset(10.0, 6.0);
                for l in src.lines() {
                    let lh = CODE + 6.0;
                    ui.p.text(l, rect(q.x, q.y, q.w, lh), TextStyle { size: CODE, weight: 400, align: Align::Left, color: c.dim, wrap: true });
                    q.cut_top(lh);
                }
            }
            Part::Diagram(f) => {
                let r = a.cut_top(f.height);
                ui.p.fill(r, 10.0, c.card);
                f.draw(ui, r.inset(10.0, 10.0));
            }
            Part::Rule => {
                let r = a.cut_top(10.0);
                ui.p.fill(rect(r.x, r.y + 4.0, r.w, 1.0), 0.5, c.faint);
            }
        }
    }
}

// ---- Mermaid flowcharts ----

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Box,
    Diamond,
    Round,
    Stadium,
}

struct Node {
    label: String,
    shape: Shape,
    depth: usize,
    col: usize,
    w: f32,
    h: f32,
    x: f32,
    y: f32,
}
struct Edge {
    from: usize,
    to: usize,
    label: String,
    dashed: bool,
}
pub(crate) struct Flow {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    height: f32,
}

impl Flow {
    /// Parse `flowchart`/`graph` sources. `None` when there is no node.
    fn parse(ui: &Ui, src: &str) -> Option<Self> {
        let mut order: Vec<String> = Vec::new();
        let mut labels: std::collections::HashMap<String, (String, Shape)> = std::collections::HashMap::new();
        let mut edges: Vec<Edge> = Vec::new();
        for raw in src.lines() {
            let line = raw.trim();
            if line.is_empty()
                || line.starts_with('%')
                || line.starts_with("flowchart")
                || line.starts_with("graph ")
                || line.starts_with("classDef")
                || line.starts_with("style ")
                || line.starts_with("click ")
                || line.starts_with("subgraph")
                || line.starts_with("end")
            {
                continue;
            }
            let mut pending_label = String::new();
            let tokens: Vec<String> = split_flow(line);
            let mut last: Option<usize> = None;
            let mut want_edge = false;
            let mut dashed = false;
            for tok in tokens {
                let tok = tok.trim().trim_end_matches(';');
                if tok.is_empty() {
                    continue;
                }
                if matches!(tok, "-->" | "-.->" | "==>" | "---") {
                    want_edge = true;
                    dashed = tok == "-.->";
                    continue;
                }
                if tok.starts_with('|') {
                    pending_label = tok.trim_matches('|').trim().to_string();
                    continue;
                }
                if let Some((id, label, shape)) = node_def(tok) {
                    if !labels.contains_key(&id) {
                        labels.insert(id.clone(), (label.clone(), shape));
                    }
                    let idx = match order.iter().position(|o| *o == id) {
                        Some(i) => i,
                        None => {
                            order.push(id.clone());
                            order.len() - 1
                        }
                    };
                    if want_edge {
                        if let Some(from) = last {
                            edges.push(Edge { from, to: idx, label: std::mem::take(&mut pending_label), dashed });
                        }
                        want_edge = false;
                    }
                    last = Some(idx);
                }
            }
        }
        if order.is_empty() {
            return None;
        }
        let mut nodes: Vec<Node> = order
            .iter()
            .map(|id| {
                let (label, shape) = labels.get(id).cloned().unwrap_or_else(|| (id.clone(), Shape::Box));
                let w = ui.p.measure(&label, 12.5, 400).clamp(64.0, 200.0) + 24.0;
                let h = if shape == Shape::Diamond { 46.0 } else { 34.0 };
                Node { label, shape, depth: 0, col: 0, w, h, x: 0.0, y: 0.0 }
            })
            .collect();
        // Longest-path depth, cycle-safe.
        fn depth(edges: &[Edge], id: usize, visiting: &mut Vec<usize>) -> usize {
            if visiting.contains(&id) {
                return 0;
            }
            visiting.push(id);
            let d = edges.iter().filter(|e| e.to == id).map(|e| depth(edges, e.from, visiting) + 1).max().unwrap_or(0);
            visiting.pop();
            d
        }
        for i in 0..nodes.len() {
            nodes[i].depth = depth(&edges, i, &mut Vec::new());
        }
        // Column within each row, in first-seen order.
        let mut seen: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for n in &mut nodes {
            let c = seen.entry(n.depth).or_default();
            n.col = *c;
            *c += 1;
        }
        let max_w = nodes.iter().map(|n| n.w).fold(0.0, f32::max);
        let max_d = nodes.iter().map(|n| n.depth).max().unwrap_or(0);
        for n in &mut nodes {
            n.x = n.col as f32 * (max_w + 30.0) + (max_w - n.w) / 2.0;
            n.y = n.depth as f32 * 54.0;
        }
        let height = (max_d as f32 + 1.0) * 54.0 + 6.0;
        Some(Self { nodes, edges, height })
    }

    fn draw(&self, ui: &mut Ui, a: smooth_core::Rect) {
        let c = ui.c;
        for e in &self.edges {
            let (s, t) = (&self.nodes[e.from], &self.nodes[e.to]);
            let (x1, y1) = (s.x + s.w / 2.0, s.y + s.h);
            let (x2, y2) = (t.x + t.w / 2.0, t.y);
            ui.p.line(x1, y1, x2, y2, 1.5, if e.dashed { c.dim } else { c.text });
            // Arrowhead.
            let ang = ((y2 - y1).atan2(x2 - x1)) as f32;
            for sgn in [-0.45f32, 0.45] {
                let a2 = ang + sgn;
                ui.p.line(x2, y2, x2 - 8.0 * a2.cos(), y2 - 8.0 * a2.sin(), 1.5, c.text);
            }
            if !e.label.is_empty() {
                ui.center(&e.label, rect((x1 + x2) / 2.0 - 40.0, (y1 + y2) / 2.0 - 9.0, 80.0, 18.0), 11.0, 400, c.dim);
            }
        }
        for n in &self.nodes {
            let r = rect(a.x + n.x, a.y + n.y, n.w, n.h);
            match n.shape {
                Shape::Diamond => {
                    ui.p.stroke(r, 4.0, 1.5, c.accent);
                }
                Shape::Round => ui.p.stroke(r, n.h / 2.0, 1.5, c.accent),
                Shape::Stadium => ui.p.stroke(r, n.h / 2.0, 1.5, c.accent),
                Shape::Box => ui.p.stroke(r, 8.0, 1.5, c.accent),
            }
            ui.center(&n.label, r, 12.5, 400, c.text);
        }
    }
}

/// Split a flow line on arrows, keeping `|label|` attached to the arrow.
fn split_flow(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = line;
    while let Some((arrow, idx)) = ["-->", "-.->", "==>", "---"].iter().find_map(|a| rest.find(a).map(|i| (*a, i))) {
        out.push(rest[..idx].to_string());
        out.push(arrow.to_string());
        rest = &rest[idx + arrow.len()..];
        // An edge label: `|yes| B`.
        if let Some(a) = rest.strip_prefix('|') {
            if let Some((label, r)) = a.split_once('|') {
                out.push(format!("|{label}|"));
                rest = r;
            }
        }
    }
    out.push(rest.to_string());
    out
}

/// `A[Label]`, `A{Label}`, `A(Label)`, `A((Label))`, `A[[Label]]`, bare `A`.
fn node_def(tok: &str) -> Option<(String, String, Shape)> {
    let id_end = tok.find(['[', '{', '('])?;
    let id = tok[..id_end].trim().to_string();
    if id.is_empty() {
        return None;
    }
    let rest = &tok[id_end..];
    let (shape, open, close) = match rest {
        s if s.starts_with("((") => (Shape::Stadium, "((", "))"),
        s if s.starts_with("[[") => (Shape::Box, "[[", "]]"),
        s if s.starts_with('[') => (Shape::Box, "[", "]"),
        s if s.starts_with('{') => (Shape::Diamond, "{", "}"),
        s if s.starts_with('(') => (Shape::Round, "(", ")"),
        _ => return Some((id.clone(), id, Shape::Box)),
    };
    let inner = rest.strip_prefix(open)?.strip_suffix(close)?.trim().trim_matches('"').to_string();
    Some((id, inner, shape))
}
