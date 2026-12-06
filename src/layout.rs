//! Document loading (HTML + stylesheets) and box layout.
//!
//! Block boxes stack vertically with margin collapsing; inline content is
//! wrapped into lines. Output is a flat, paint-ordered list of rects and words.

use crate::css::{self, attr, parse_stylesheet, text_of, Rule};
use crate::fonts::Fonts;
use crate::style::{self, Align, Display, Env, Justify, Len, SElem, SNode, Style, Transform};
use crate::theme::Theme;
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use std::rc::Rc;

// ───────────────────────────── Document ─────────────────────────────

pub struct Doc {
    pub dom: RcDom,
    pub rules: Vec<Rule>,
    pub base: String,
    pub title: String,
}

fn find_title(n: &Handle) -> Option<String> {
    if let NodeData::Element { name, .. } = &n.data {
        if &*name.local == "title" {
            let mut t = String::new();
            text_of(n, &mut t);
            return Some(t.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    n.children.borrow().iter().find_map(find_title)
}

fn collect_css(node: &Handle, base: &str, order: &mut usize, rules: &mut Vec<Rule>, fetched: &mut u32) {
    if let NodeData::Element { name, .. } = &node.data {
        let media_ok = |n: &Handle| attr(n, "media").map_or(true, |m| css::eval_media(&m).is_some());
        match &*name.local {
            "style" => {
                if media_ok(node) {
                    let mut t = String::new();
                    text_of(node, &mut t);
                    rules.extend(parse_stylesheet(&t, 2, order));
                }
                return;
            }
            "link" => {
                let rel = attr(node, "rel").unwrap_or_default().to_lowercase();
                if rel.split_whitespace().any(|r| r == "stylesheet") && !rel.contains("alternate") && media_ok(node) && *fetched < 12 {
                    if let Some(url) = attr(node, "href").and_then(|h| crate::net::resolve(base, &h)) {
                        *fetched += 1;
                        if let Ok(text) = crate::net::fetch(&url) { rules.extend(parse_stylesheet(&text, 2, order)); }
                    }
                }
                return;
            }
            "script" | "svg" => return,
            _ => {}
        }
    }
    for ch in node.children.borrow().iter() { collect_css(ch, base, order, rules, fetched); }
}

pub fn load_doc(html: &str, base: &str, theme: &Theme) -> Doc {
    let dom = parse_document(RcDom::default(), Default::default()).one(html);
    let mut order = 0;
    let mut rules = parse_stylesheet(&style::ua_css(theme), 0, &mut order);
    let mut fetched = 0;
    collect_css(&dom.document, base, &mut order, &mut rules, &mut fetched);
    let title = find_title(&dom.document).unwrap_or_default();
    Doc { dom, rules, base: base.to_string(), title }
}

// ───────────────────────────── Output ─────────────────────────────

#[derive(Clone)]
pub enum Item {
    Rect { x: f32, y: f32, w: f32, h: f32, color: u32 },
    Word { text: String, x: f32, y: f32, w: f32, size: f32, bold: bool, color: u32, underline: bool, gap: f32 },
}

#[derive(Clone)]
pub struct LinkBox { pub x: f32, pub y: f32, pub w: f32, pub size: f32, pub url: Rc<str> }

pub struct Page {
    pub items: Vec<Item>,
    pub links: Vec<LinkBox>,
    pub height: f32,
    pub title: String,
    pub bg: Option<u32>,
}

// ───────────────────────────── Layout ─────────────────────────────

const ASC: f32 = 0.905;
const CONTENT_H: f32 = 1.117;

fn res(l: Len, base: f32) -> f32 {
    match l { Len::Px(v) => v, Len::Pct(p) => base * p / 100.0, Len::Auto => 0.0 }
}

fn ext(l: Len) -> f32 { if let Len::Px(v) = l { v.max(0.0) } else { 0.0 } }

/// (horizontal margins, horizontal padding + borders) in px; percentages and `auto` count as 0.
fn extras(st: &Style) -> (f32, f32) {
    (ext(st.margin[1]) + ext(st.margin[3]), ext(st.padding[1]) + ext(st.padding[3]) + st.border(1) + st.border(3))
}

fn is_row(st: &Style) -> bool { st.display == Display::TableRow || (st.display == Display::Flex && !st.flex_col) }

enum Tok<'a> { Word(String, Rc<Style>), Space(Rc<Style>), Break(Rc<Style>), Open(Rc<Style>), Close(Rc<Style>), Atom(&'a SElem) }

/// An inline-block: laid out on its own, then placed into a line like a big word.
struct Atom { items: Vec<Item>, links: Vec<LinkBox>, h: f32 }
struct PWord { text: String, x: f32, w: f32, st: Rc<Style>, gap: f32, atom: Option<Atom> }
struct Seg { st: Rc<Style>, x0: f32, x1: f32 }
struct Line { words: Vec<PWord>, x: f32, segs: Vec<Seg>, open: Vec<usize> }

struct Lay<'a> {
    fonts: &'a Fonts,
    items: Vec<Item>,
    links: Vec<LinkBox>,
    /// bottom margin waiting to collapse with whatever comes next
    pending: f32,
    /// y where the first content of the current block began (its border-box top if it has no padding)
    consumed: Option<f32>,
    /// list marker waiting for the first line of an <li>: (text, style, content left edge)
    marker: Option<(String, Rc<Style>, f32)>,
    /// set by `columns`: the next block's width was already decided by its parent row
    force_auto_width: bool,
}

fn transform(s: &str, t: Transform) -> String {
    match t {
        Transform::None => s.to_string(),
        Transform::Upper => s.to_uppercase(),
        Transform::Lower => s.to_lowercase(),
        Transform::Capitalize => {
            let (mut out, mut start) = (String::new(), true);
            for c in s.chars() {
                if start && c.is_alphabetic() { out.extend(c.to_uppercase()); start = false; }
                else { out.push(c); if c.is_whitespace() { start = true; } }
            }
            out
        }
    }
}

fn needs_box(st: &Style) -> bool {
    st.bg.is_some() || st.margin[1] != Len::Px(0.0) || st.margin[3] != Len::Px(0.0) || st.padding[1] != Len::Px(0.0) || st.padding[3] != Len::Px(0.0)
}

fn toks<'a>(n: &'a SNode, out: &mut Vec<Tok<'a>>) {
    match n {
        SNode::Text(s, st) => {
            if st.pre {
                for (i, l) in s.split('\n').enumerate() {
                    if i > 0 { out.push(Tok::Break(st.clone())); }
                    let l = l.trim_end_matches('\r');
                    if !l.is_empty() { out.push(Tok::Word(transform(&l.replace('\t', "    "), st.transform), st.clone())); }
                }
            } else {
                if s.starts_with(char::is_whitespace) { out.push(Tok::Space(st.clone())); }
                let mut first = true;
                for w in s.split_whitespace() {
                    if !first { out.push(Tok::Space(st.clone())); }
                    first = false;
                    out.push(Tok::Word(transform(w, st.transform), st.clone()));
                }
                if !first && s.ends_with(char::is_whitespace) { out.push(Tok::Space(st.clone())); }
            }
        }
        SNode::Elem(e) => {
            if e.tag == "br" { out.push(Tok::Break(e.style.clone())); return; }
            if e.style.display == Display::InlineBlock && !e.block && e.tag != "img" { out.push(Tok::Atom(e)); return; }
            if e.tag == "img" {
                if let Some(a) = &e.alt { out.push(Tok::Word(format!("[{}]", a.trim()), e.style.clone())); }
                return;
            }
            let boxed = needs_box(&e.style);
            if boxed { out.push(Tok::Open(e.style.clone())); }
            for c in &e.children { toks(c, out); }
            if boxed { out.push(Tok::Close(e.style.clone())); }
        }
    }
}

impl<'a> Lay<'a> {
    fn flow(&mut self, nodes: &[SNode], x: f32, w: f32, mut y: f32) -> f32 {
        let mut run: Vec<&SNode> = vec![];
        for n in nodes {
            match n {
                SNode::Elem(e) if e.block => {
                    y = self.run(&run, x, w, y);
                    run.clear();
                    y = self.block(e, x, y, w);
                }
                _ => run.push(n),
            }
        }
        self.run(&run, x, w, y)
    }

    /// Lay out one block-level box. `y` excludes any pending margin. Returns the bottom of its border box.
    fn block(&mut self, e: &SElem, x: f32, y: f32, avail: f32) -> f32 {
        let st = &*e.style;
        let (mt, mb) = (res(st.margin[0], avail).max(0.0), res(st.margin[2], avail).max(0.0));
        let (pt, pr, pb, pl) = (res(st.padding[0], avail).max(0.0), res(st.padding[1], avail).max(0.0), res(st.padding[2], avail).max(0.0), res(st.padding[3], avail).max(0.0));
        let (bt, br, bb, bl) = (st.border(0), st.border(1), st.border(2), st.border(3));
        let hpad = pl + pr + bl + br;
        let force = std::mem::take(&mut self.force_auto_width);
        // tables inside <center> / text-align:center are centered like in real browsers
        let center_table = e.tag == "table" && st.align == Align::Center;
        let (auto_l, auto_r) = (st.margin[3] == Len::Auto || center_table, st.margin[1] == Len::Auto || center_table);
        let mlv = if auto_l { 0.0 } else { res(st.margin[3], avail) };
        let mrv = if auto_r { 0.0 } else { res(st.margin[1], avail) };

        let mut w = match if force { Len::Auto } else { st.width } {
            Len::Auto => (avail - mlv - mrv - hpad).max(0.0),
            l => { let v = res(l, avail); if st.border_box { (v - hpad).max(0.0) } else { v } }
        };
        if st.max_width != Len::Auto && !force {
            let mut m = res(st.max_width, avail);
            if st.border_box { m -= hpad; }
            if w > m { w = m.max(0.0); }
        }
        if st.min_width != Len::Auto {
            let mut m = res(st.min_width, avail);
            if st.border_box { m -= hpad; }
            if w < m { w = m; }
        }
        let free = (avail - (mlv + mrv + hpad + w)).max(0.0);
        let ml = if auto_l && auto_r { free / 2.0 } else if auto_l { free } else { mlv };
        let x_b = x + ml;
        let bw = bl + pl + w + pr + br;

        let fixed_h = if let Len::Px(h) = st.height { Some(h) } else { None };
        let top_open = pt == 0.0 && bt == 0.0 && fixed_h.is_none();
        let bottom_open = pb == 0.0 && bb == 0.0 && fixed_h.is_none();

        let bg_idx = st.bg.map(|c| { self.items.push(Item::Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0, color: c }); self.items.len() - 1 });
        let saved = self.consumed.take();
        let gap = self.pending.max(mt);
        let (mut y_top, y_cursor);
        if top_open { self.pending = gap; y_top = y; y_cursor = y; }
        else { y_top = y + gap; self.pending = 0.0; self.consumed = Some(y_top); y_cursor = y_top + bt + pt; }

        let xc = x_b + bl + pl;
        if let Some(m) = &e.marker { self.marker = Some((m.clone(), e.style.clone(), xc)); }
        let row = st.display == Display::TableRow || (st.display == Display::Flex && !st.flex_col);
        let mut y_end = if row { self.columns(&e.children, xc, w, y_cursor, st, st.display == Display::TableRow) } else { self.flow(&e.children, xc, w, y_cursor) };
        self.marker = None;

        if top_open {
            match self.consumed {
                Some(c) => y_top = c,
                None => {
                    if bottom_open {
                        // empty box: its margins collapse through it
                        self.pending = self.pending.max(mb);
                        self.consumed = saved;
                        return y;
                    }
                    y_top = y + self.pending;
                    self.pending = 0.0;
                    y_end = y_top;
                }
            }
        }

        let y_bottom;
        if let Some(h) = fixed_h {
            let ch = if st.border_box { (h - pt - pb - bt - bb).max(0.0) } else { h };
            y_bottom = y_cursor + ch + pb + bb;
            self.pending = mb;
        } else if bottom_open {
            y_bottom = y_end;
            self.pending = self.pending.max(mb);
        } else {
            y_bottom = y_end + self.pending + pb + bb;
            self.pending = mb;
        }

        let h = (y_bottom - y_top).max(0.0);
        if let Some(i) = bg_idx {
            if let Item::Rect { x: rx, y: ry, w: rw, h: rh, .. } = &mut self.items[i] { *rx = x_b; *ry = y_top; *rw = bw; *rh = h; }
        }
        let col = |s: usize| st.border_c[s].unwrap_or(st.color);
        if bt > 0.0 { self.items.push(Item::Rect { x: x_b, y: y_top, w: bw, h: bt, color: col(0) }); }
        if bb > 0.0 { self.items.push(Item::Rect { x: x_b, y: y_bottom - bb, w: bw, h: bb, color: col(2) }); }
        if bl > 0.0 { self.items.push(Item::Rect { x: x_b, y: y_top, w: bl, h, color: col(3) }); }
        if br > 0.0 { self.items.push(Item::Rect { x: x_b + bw - br, y: y_top, w: br, h, color: col(1) }); }

        self.consumed = saved.or(Some(y_top));
        y_bottom
    }

    // ── intrinsic sizes (for flex items and table cells) ──

    /// (max-content, min-content) widths of a run of inline nodes.
    fn run_sizes(&self, nodes: &[&SNode]) -> (f32, f32) {
        let mut tk = vec![];
        for n in nodes { toks(n, &mut tk); }
        let (mut max, mut min, mut cur) = (0.0f32, 0.0f32, 0.0f32);
        let mut sp: Option<f32> = None;
        for t in &tk {
            match t {
                Tok::Word(s, st) => {
                    let w = self.fonts.width(s, st.font_size, st.bold);
                    if let Some(spw) = sp.take() { if cur > 0.0 { cur += spw; } }
                    cur += w;
                    min = min.max(w);
                }
                Tok::Space(st) => sp = Some(self.fonts.width(" ", st.font_size, st.bold)),
                Tok::Atom(e) => {
                    let (a, b) = self.outer_sizes(e);
                    if let Some(spw) = sp.take() { if cur > 0.0 { cur += spw; } }
                    cur += a;
                    min = min.max(b);
                }
                Tok::Break(_) => { max = max.max(cur); cur = 0.0; sp = None; }
                Tok::Open(st) => cur += res(st.margin[3], 0.0) + res(st.padding[3], 0.0),
                Tok::Close(st) => cur += res(st.padding[1], 0.0) + res(st.margin[1], 0.0),
            }
        }
        (max.max(cur), min)
    }

    fn content_sizes(&self, nodes: &[SNode]) -> (f32, f32) {
        let (mut max, mut min) = (0.0f32, 0.0f32);
        let mut run: Vec<&SNode> = vec![];
        for n in nodes {
            match n {
                SNode::Elem(e) if e.block => {
                    let (a, b) = self.run_sizes(&run);
                    run.clear();
                    max = max.max(a); min = min.max(b);
                    let (a, b) = self.outer_sizes(e);
                    max = max.max(a); min = min.max(b);
                }
                _ => run.push(n),
            }
        }
        let (a, b) = self.run_sizes(&run);
        (max.max(a), min.max(b))
    }

    /// (max-content, min-content) outer widths of a box, including its margins, padding and borders.
    fn outer_sizes(&self, e: &SElem) -> (f32, f32) {
        let st = &*e.style;
        let (marg, padb) = extras(st);
        if let Len::Px(wv) = st.width {
            let o = if st.border_box { wv + marg } else { wv + marg + padb };
            return (o, o);
        }
        let (mut cmax, cmin) = if is_row(st) {
            let (mut a, mut b, mut n) = (0.0, 0.0, 0);
            for c in &e.children {
                if let SNode::Elem(ce) = c { let (x, y) = self.outer_sizes(ce); a += x; b += y; n += 1; }
            }
            let g = st.gap * (n.max(1) - 1) as f32;
            (a + g, b + g)
        } else { self.content_sizes(&e.children) };
        if let Len::Px(m) = st.max_width { cmax = cmax.min(m); }
        (cmax + marg + padb, cmin + marg + padb)
    }

    /// Children side by side (flex rows and table rows) with content-based sizing,
    /// shrinking, flex-grow, justify-content, gap and wrapping.
    fn columns(&mut self, nodes: &[SNode], x: f32, w: f32, y: f32, cont: &Style, table: bool) -> f32 {
        let cells: Vec<&SElem> = nodes.iter().filter_map(|n| if let SNode::Elem(e) = n { Some(e) } else { None }).collect();
        if cells.is_empty() { return y; }
        let gap = if table { 0.0 } else { cont.gap };

        let info: Vec<(f32, f32, f32, f32)> = cells.iter().map(|c| {
            let (max_o, min_o) = self.outer_sizes(c);
            let (marg, padb) = extras(&c.style);
            let base = match c.style.width {
                Len::Auto => max_o,
                l => { let v = res(l, w); if c.style.border_box { v + marg } else { v + marg + padb } }
            };
            (base, min_o.min(base), max_o, c.style.grow)
        }).collect();

        // split into lines (only flex-wrap containers wrap)
        let mut lines: Vec<Vec<usize>> = vec![vec![]];
        let mut used = 0.0;
        for (i, inf) in info.iter().enumerate() {
            let add = inf.0 + if lines.last().unwrap().is_empty() { 0.0 } else { gap };
            if cont.flex_wrap && !table && !lines.last().unwrap().is_empty() && used + add > w + 0.5 {
                lines.push(vec![]);
                used = 0.0;
            }
            let l = lines.last_mut().unwrap();
            used += inf.0 + if l.is_empty() { 0.0 } else { gap };
            l.push(i);
        }

        let (p0, mut ycur) = (self.pending, y);
        let n_lines = lines.len();
        for (li, line) in lines.into_iter().enumerate() {
            let n = line.len();
            let bases: Vec<f32> = line.iter().map(|&i| info[i].0).collect();
            let mins: Vec<f32> = line.iter().map(|&i| info[i].1).collect();
            let gaps = gap * (n.max(1) - 1) as f32;
            let mut wd = bases.clone();
            let total: f32 = bases.iter().sum::<f32>() + gaps;
            let mut free = 0.0;
            if total > w + 0.5 {
                // flex-shrink: take the overflow from each item in proportion to its size
                let mut frozen = vec![false; n];
                for _ in 0..n {
                    let over = wd.iter().sum::<f32>() + gaps - w;
                    let sum_base: f32 = (0..n).filter(|&i| !frozen[i]).map(|i| bases[i]).sum();
                    if over <= 0.5 || sum_base <= 0.0 { break; }
                    for i in 0..n {
                        if frozen[i] { continue; }
                        let nw = wd[i] - over * bases[i] / sum_base;
                        if nw <= mins[i] { wd[i] = mins[i]; frozen[i] = true; } else { wd[i] = nw; }
                    }
                }
            } else if total < w - 0.5 {
                free = w - total;
                if table {
                    let sum_max: f32 = line.iter().map(|&i| info[i].2).sum();
                    for (k, &i) in line.iter().enumerate() {
                        wd[k] += if sum_max > 0.0 { free * info[i].2 / sum_max } else { free / n as f32 };
                    }
                    free = 0.0;
                } else {
                    let gsum: f32 = line.iter().map(|&i| info[i].3).sum();
                    if gsum > 0.0 {
                        for (k, &i) in line.iter().enumerate() { wd[k] += free * info[i].3 / gsum; }
                        free = 0.0;
                    }
                }
            }
            let (mut off, mut extra) = (0.0, 0.0);
            if !table && free > 0.0 {
                match cont.justify {
                    Justify::Start => {}
                    Justify::Center => off = free / 2.0,
                    Justify::End => off = free,
                    Justify::Between => if n > 1 { extra = free / (n - 1) as f32 },
                    Justify::Around => { extra = free / n as f32; off = extra / 2.0; }
                }
            }
            let (mut cx, mut ymax) = (x + off, ycur);
            for (k, &i) in line.iter().enumerate() {
                self.pending = p0;
                self.force_auto_width = true;
                let ye = self.block(cells[i], cx, ycur, wd[k]);
                ymax = ymax.max(ye + self.pending);
                cx += wd[k] + gap + extra;
            }
            ycur = ymax + if li + 1 < n_lines { gap } else { 0.0 };
        }
        self.pending = 0.0;
        ycur
    }

    fn run(&mut self, nodes: &[&SNode], x: f32, w: f32, y: f32) -> f32 {
        if nodes.is_empty() { return y; }
        let mut tk = vec![];
        for n in nodes { toks(n, &mut tk); }
        if !tk.iter().any(|t| matches!(t, Tok::Word(..) | Tok::Break(_) | Tok::Atom(_))) { return y; }
        let mut y = y + self.pending;
        self.pending = 0.0;
        if self.consumed.is_none() { self.consumed = Some(y); }

        let align = tk.iter().find_map(|t| match t {
            Tok::Word(_, s) => Some(s.align),
            Tok::Atom(e) => Some(e.style.align),
            _ => None,
        }).unwrap_or(Align::Left);
        let mut line = Line { words: vec![], x, segs: vec![], open: vec![] };
        let mut space: Option<Rc<Style>> = None;
        for t in tk {
            match t {
                Tok::Space(st) => if !line.words.is_empty() { space = Some(st); },
                Tok::Word(text, st) => {
                    let wd = self.fonts.width(&text, st.font_size, st.bold);
                    let mut sp = match &space {
                        Some(s) if !line.words.is_empty() => self.fonts.width(" ", s.font_size, s.bold),
                        _ => 0.0,
                    };
                    space = None;
                    if !line.words.is_empty() && !st.nowrap && !st.pre && line.x + sp + wd > x + w + 0.5 {
                        y = self.flush(&mut line, x, w, y, align, None);
                        sp = 0.0;
                    }
                    let gap = if sp > 0.0 && st.underline {
                        line.words.last().map_or(0.0, |p| if p.st.underline && p.st.color == st.color { sp } else { 0.0 })
                    } else { 0.0 };
                    line.x += sp;
                    line.words.push(PWord { text, x: line.x, w: wd, st: st.clone(), gap, atom: None });
                    line.x += wd;
                }
                Tok::Atom(e) => {
                    let st = &e.style;
                    let (marg, padb) = extras(st);
                    let (maxo, mino) = self.outer_sizes(e);
                    let outer = match st.width {
                        Len::Pct(_) => { let v = res(st.width, w); if st.border_box { v + marg } else { v + marg + padb } }
                        _ => maxo.min(w.max(mino)),
                    };
                    let mut sub = Lay { fonts: self.fonts, items: vec![], links: vec![], pending: 0.0, consumed: None, marker: None, force_auto_width: true };
                    let hb = sub.block(e, 0.0, 0.0, outer);
                    let h = (hb + sub.pending).max(0.0);
                    let mut sp = match &space {
                        Some(s) if !line.words.is_empty() => self.fonts.width(" ", s.font_size, s.bold),
                        _ => 0.0,
                    };
                    space = None;
                    if !line.words.is_empty() && !st.nowrap && line.x + sp + outer > x + w + 0.5 {
                        y = self.flush(&mut line, x, w, y, align, None);
                        sp = 0.0;
                    }
                    line.x += sp;
                    line.words.push(PWord { text: String::new(), x: line.x, w: outer, st: st.clone(), gap: 0.0, atom: Some(Atom { items: sub.items, links: sub.links, h }) });
                    line.x += outer;
                }
                Tok::Break(st) => { y = self.flush(&mut line, x, w, y, align, Some(&st)); space = None; }
                Tok::Open(st) => {
                    // a pending space belongs before the box, not inside it
                    if let Some(sp) = space.take() {
                        if !line.words.is_empty() { line.x += self.fonts.width(" ", sp.font_size, sp.bold); }
                    }
                    line.x += res(st.margin[3], 0.0);
                    line.segs.push(Seg { st: st.clone(), x0: line.x, x1: line.x });
                    line.open.push(line.segs.len() - 1);
                    line.x += res(st.padding[3], 0.0);
                }
                Tok::Close(st) => {
                    line.x += res(st.padding[1], 0.0);
                    if let Some(i) = line.open.pop() { line.segs[i].x1 = line.x; }
                    line.x += res(st.margin[1], 0.0);
                }
            }
        }
        self.flush(&mut line, x, w, y, align, None)
    }

    /// Emit the current line (if any) and start a fresh one. Returns the new y.
    fn flush(&mut self, line: &mut Line, x: f32, w: f32, y: f32, align: Align, brk: Option<&Rc<Style>>) -> f32 {
        if line.words.is_empty() {
            let h = brk.map_or(0.0, |s| s.font_size * s.line_h);
            line.x = x;
            return y + h;
        }
        let last = line.words.last().unwrap();
        let content_w = last.x + last.w - x;
        let off = match align { Align::Left => 0.0, Align::Center => ((w - content_w) / 2.0).max(0.0), Align::Right => (w - content_w).max(0.0) };
        let (mut above, mut below) = (0.0f32, 0.0f32);
        for p in &line.words {
            let (a, b) = if let Some(at) = &p.atom {
                let a = at.h / 2.0 + 0.35 * p.st.font_size; // centre the box on the text's x-height
                (a, at.h - a)
            } else {
                let lh = p.st.font_size * p.st.line_h;
                let a = (lh - CONTENT_H * p.st.font_size) / 2.0 + ASC * p.st.font_size;
                (a, lh - a)
            };
            above = above.max(a);
            below = below.max(b);
        }
        let lh = above + below;
        let baseline = y + above;

        if let Some((m, mst, mx)) = self.marker.take() {
            let mw = self.fonts.width(&m, mst.font_size, false);
            self.items.push(Item::Word { text: m, x: mx - 6.0 - mw, y: baseline, w: mw, size: mst.font_size, bold: false, color: mst.color, underline: false, gap: 0.0 });
        }
        for i in line.open.clone() { line.segs[i].x1 = last.x + last.w; }
        for sg in &line.segs {
            if let Some(bg) = sg.st.bg {
                let (pt, pb, fs) = (res(sg.st.padding[0], 0.0), res(sg.st.padding[2], 0.0), sg.st.font_size);
                self.items.push(Item::Rect { x: sg.x0 + off, y: baseline - ASC * fs - pt, w: (sg.x1 - sg.x0).max(0.0), h: CONTENT_H * fs + pt + pb, color: bg });
            }
        }
        for pw in &line.words {
            if let Some(at) = &pw.atom {
                let (dx, dy) = (pw.x + off, baseline - (at.h / 2.0 + 0.35 * pw.st.font_size));
                for it in &at.items {
                    let mut it = it.clone();
                    match &mut it { Item::Rect { x, y, .. } | Item::Word { x, y, .. } => { *x += dx; *y += dy; } }
                    self.items.push(it);
                }
                for l in &at.links { let mut l = l.clone(); l.x += dx; l.y += dy; self.links.push(l); }
                continue;
            }
            self.items.push(Item::Word {
                text: pw.text.clone(), x: pw.x + off, y: baseline, w: pw.w, size: pw.st.font_size, bold: pw.st.bold,
                color: pw.st.color, underline: pw.st.underline, gap: pw.gap,
            });
            if let Some(url) = &pw.st.link {
                self.links.push(LinkBox { x: pw.x + off - pw.gap, y: baseline, w: pw.w + pw.gap, size: pw.st.font_size, url: url.clone() });
            }
        }
        // keep inline boxes that are still open going on the next line
        let open_styles: Vec<Rc<Style>> = line.open.iter().map(|&i| line.segs[i].st.clone()).collect();
        line.words.clear();
        line.segs.clear();
        line.open.clear();
        line.x = x;
        for st in open_styles {
            line.segs.push(Seg { st, x0: x, x1: x });
            line.open.push(line.segs.len() - 1);
        }
        y + lh
    }
}

pub fn layout(doc: &Doc, fonts: &Fonts, theme: &Theme, width: f32) -> Page {
    let width = width.max(120.0);
    let env = Env { rules: &doc.rules, vw: width, theme, base: &doc.base };
    let (tree, bg) = style::build_tree(&doc.dom, &env);
    let mut lay = Lay { fonts, items: vec![], links: vec![], pending: 0.0, consumed: None, marker: None, force_auto_width: false };
    let y = lay.flow(&tree, 0.0, width, 0.0) + lay.pending;
    Page { items: lay.items, links: lay.links, height: y + 16.0, title: doc.title.clone(), bg }
}