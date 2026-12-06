//! Cascade: match rules to elements, resolve values, build the styled tree.

use crate::css::{self, attr, parse_color, parse_declarations, Decl, Rule};
use crate::theme::Theme;
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Display { None, Block, Inline, InlineBlock, ListItem, TableRow, TableCell, Flex }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Len { Auto, Px(f32), Pct(f32) }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align { Left, Center, Right }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Transform { None, Upper, Lower, Capitalize }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Justify { Start, Center, End, Between, Around }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ListType { None, Disc, Circle, Square, Decimal }

/// Sides are always ordered top, right, bottom, left.
#[derive(Clone)]
pub struct Style {
    pub display: Display,
    pub color: u32,
    pub bg: Option<u32>,
    pub font_size: f32,
    pub bold: bool,
    pub underline: bool,
    pub align: Align,
    pub line_h: f32,
    pub margin: [Len; 4],
    pub padding: [Len; 4],
    pub border_w: [f32; 4],
    pub border_on: [bool; 4],
    pub border_c: [Option<u32>; 4],
    pub width: Len,
    pub height: Len,
    pub min_width: Len,
    pub max_width: Len,
    pub border_box: bool,
    pub pre: bool,
    pub nowrap: bool,
    pub transform: Transform,
    pub list: ListType,
    pub link: Option<Rc<str>>,
    pub vars: Rc<HashMap<String, String>>,
    pub flex_col: bool,
    pub flex_wrap: bool,
    pub justify: Justify,
    pub grow: f32,
    pub gap: f32,
}

impl Style {
    pub fn root(theme: &Theme) -> Style {
        Style {
            display: Display::Block, color: theme.text, bg: None, font_size: theme.font_size, bold: false,
            underline: false, align: Align::Left, line_h: 1.3,
            margin: [Len::Px(0.0); 4], padding: [Len::Px(0.0); 4], border_w: [3.0; 4], border_on: [false; 4], border_c: [None; 4],
            width: Len::Auto, height: Len::Auto, min_width: Len::Auto, max_width: Len::Auto, border_box: false,
            pre: false, nowrap: false, transform: Transform::None, list: ListType::Disc, link: None,
            vars: Rc::new(HashMap::new()), flex_col: false,
            flex_wrap: false, justify: Justify::Start, grow: 0.0, gap: 0.0,
        }
    }

    fn inherit(&self) -> Style {
        Style {
            display: Display::Inline, bg: None,
            margin: [Len::Px(0.0); 4], padding: [Len::Px(0.0); 4], border_w: [3.0; 4], border_on: [false; 4], border_c: [None; 4],
            width: Len::Auto, height: Len::Auto, min_width: Len::Auto, max_width: Len::Auto, border_box: false, flex_col: false,
            flex_wrap: false, justify: Justify::Start, grow: 0.0, gap: 0.0,
            link: self.link.clone(), vars: self.vars.clone(), ..self.clone()
        }
    }

    pub fn border(&self, side: usize) -> f32 { if self.border_on[side] { self.border_w[side] } else { 0.0 } }
}

pub struct Env<'a> {
    pub rules: &'a [Rule],
    pub vw: f32,
    pub theme: &'a Theme,
    pub base: &'a str,
}

pub struct SElem {
    pub tag: String,
    pub style: Rc<Style>,
    pub children: Vec<SNode>,
    pub marker: Option<String>,
    pub alt: Option<String>,
    /// lays out as a block (block display, or an inline wrapper that contains blocks)
    pub block: bool,
}

pub enum SNode { Text(String, Rc<Style>), Elem(SElem) }

// ───────────────────────────── UA stylesheet ─────────────────────────────

pub fn ua_css(theme: &Theme) -> String {
    let hex = |c: u32| format!("#{:06x}", c);
    r#"
html,address,blockquote,body,center,dd,details,dir,div,dl,dt,fieldset,figcaption,figure,footer,form,header,hgroup,legend,main,menu,nav,ol,p,section,summary,ul,article,aside,h1,h2,h3,h4,h5,h6,hr,pre,table,tbody,thead,tfoot,caption,colgroup,xmp,listing{display:block}
head,script,style,title,meta,link,noscript,template,svg,iframe,canvas,object,embed,audio,video,select,option,datalist,area,base,param,source,track,map,dialog,frameset,[hidden],input[type=hidden],input[type=image]{display:none}
input,textarea,button{display:inline-block;border:1px solid #767676;padding:2px 6px;background-color:#fff;font-size:.85em;color:%TEXT%}
input,textarea{text-align:left}
input{width:13em} textarea{width:20em;height:5em}
button,input[type=submit],input[type=button],input[type=reset],input[type=file]{width:auto;background-color:#efefef;text-align:center}
input[type=checkbox],input[type=radio]{width:13px;height:13px;padding:0;text-align:center;font-size:11px;line-height:1}
li{display:list-item} tr{display:table-row} td,th{display:table-cell;padding:1px}
body{margin:8px;color:%TEXT%}
p,dl{margin:1em 0}
blockquote{margin:1em 40px}
ul,ol,menu,dir{margin:1em 0;padding-left:40px}
ul{list-style-type:disc} ol{list-style-type:decimal}
ul ul,ul ol,ol ul,ol ol{margin:0}
ul ul{list-style-type:circle}
dd{margin-left:40px}
h1{font-size:2em;margin:.67em 0} h2{font-size:1.5em;margin:.83em 0} h3{font-size:1.17em;margin:1em 0}
h4{margin:1.33em 0} h5{font-size:.83em;margin:1.67em 0} h6{font-size:.67em;margin:2.33em 0}
h1,h2,h3,h4,h5,h6,b,strong,th{font-weight:bold}
th,caption,center{text-align:center}
a[href]{color:%LINK%;text-decoration:underline}
u,ins{text-decoration:underline}
small{font-size:.83em} big{font-size:1.17em} sub,sup{font-size:.83em}
pre,xmp,listing{white-space:pre;margin:1em 0}
hr{margin:.5em 0;border-top:1px solid #aaa}
mark{background-color:#ff0}
"#.replace("%TEXT%", &hex(theme.text)).replace("%LINK%", &hex(theme.link))
}

// ───────────────────────────── Value parsing ─────────────────────────────

fn resolve_vars(v: &str, vars: &HashMap<String, String>, depth: u32) -> String {
    let mut s = v.to_string();
    for _ in 0..16 {
        let Some(a) = s.find("var(") else { break };
        let (mut d, mut end) = (0, None);
        for (i, c) in s[a + 3..].char_indices() {
            if c == '(' { d += 1; } else if c == ')' { d -= 1; if d == 0 { end = Some(a + 3 + i); break; } }
        }
        let Some(e) = end else { break };
        let inner = &s[a + 4..e];
        let (name, fallback) = match inner.split_once(',') { Some((n, f)) => (n.trim(), Some(f.trim())), None => (inner.trim(), None) };
        let rep = match vars.get(name) {
            Some(v) if depth < 8 => resolve_vars(v, vars, depth + 1),
            _ => fallback.map(|f| resolve_vars(f, vars, depth + 1)).unwrap_or_default(),
        };
        s.replace_range(a..=e, &rep);
    }
    s
}

struct Ctx<'a> { fs: f32, root_fs: f32, vw: f32, _p: std::marker::PhantomData<&'a ()> }

fn parse_len(v: &str, c: &Ctx) -> Option<Len> {
    let v = v.trim().to_lowercase();
    if v == "auto" { return Some(Len::Auto); }
    if v == "0" { return Some(Len::Px(0.0)); }
    if let Some(p) = v.strip_suffix('%') { return p.trim().parse().ok().map(Len::Pct); }
    let units: &[(&str, f32)] = &[
        ("px", 1.0), ("rem", c.root_fs), ("em", c.fs), ("pt", 4.0 / 3.0), ("pc", 16.0), ("in", 96.0), ("cm", 37.795), ("mm", 3.7795),
        ("vw", c.vw / 100.0), ("vmin", c.vw / 100.0), ("ex", c.fs * 0.5), ("ch", c.fs * 0.5),
    ];
    for (u, k) in units {
        if let Some(n) = v.strip_suffix(u) { if let Ok(x) = n.trim().parse::<f32>() { return Some(Len::Px(x * k)); } }
    }
    None
}

fn px(l: Len) -> Option<f32> { if let Len::Px(v) = l { Some(v) } else { None } }

fn split_values(v: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (vec![], String::new(), 0);
    for c in v.chars() {
        match c {
            '(' => { depth += 1; cur.push(c); }
            ')' => { depth -= 1; cur.push(c); }
            c if c.is_whitespace() && depth == 0 => { if !cur.is_empty() { out.push(std::mem::take(&mut cur)); } }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

fn box4(v: &str, c: &Ctx) -> Option<[Len; 4]> {
    let t: Vec<Len> = split_values(v).iter().map(|x| parse_len(x, c)).collect::<Option<_>>()?;
    Some(match t.len() { 1 => [t[0]; 4], 2 => [t[0], t[1], t[0], t[1]], 3 => [t[0], t[1], t[2], t[1]], 4 => [t[0], t[1], t[2], t[3]], _ => return None })
}

fn side_index(s: &str) -> Option<usize> { match s { "top" => Some(0), "right" => Some(1), "bottom" => Some(2), "left" => Some(3), _ => None } }

fn font_size_keyword(v: &str, root: f32) -> Option<f32> {
    let k = match v { "xx-small" => 9.0, "x-small" => 10.0, "small" => 13.0, "medium" => 16.0, "large" => 18.0, "x-large" => 24.0, "xx-large" => 32.0, _ => return None };
    Some(k * root / 16.0)
}

fn weight(v: &str) -> Option<bool> {
    match v { "bold" | "bolder" => Some(true), "normal" | "lighter" => Some(false), n => n.parse::<u32>().ok().map(|w| w >= 600) }
}

fn line_height(v: &str, c: &Ctx, fs: f32) -> Option<f32> {
    if v == "normal" { return Some(1.3); }
    if let Ok(n) = v.parse::<f32>() { return Some(n); }
    match parse_len(v, c)? { Len::Px(p) => Some(p / fs), Len::Pct(p) => Some(p / 100.0), Len::Auto => None }
}

fn first_color(v: &str) -> Option<Option<u32>> {
    // for `background` shorthands and gradients: take the first token that parses as a color
    let mut flat = v.replace("gradient(", " ").replace(['(', ')'], " ");
    flat = flat.replace(',', " ");
    // keep rgb()/hsl() calls intact by trying the original tokens first
    for t in split_values(v) { if let Some(c) = parse_color(&t) { return Some(c); } }
    for t in flat.split_whitespace() { if let Some(c) = parse_color(t) { return Some(c); } }
    None
}

struct Border { width: Option<f32>, on: Option<bool>, color: Option<Option<u32>> }

fn parse_border(v: &str, c: &Ctx) -> Border {
    let mut b = Border { width: None, on: None, color: None };
    for t in split_values(v) {
        let l = t.to_lowercase();
        match l.as_str() {
            "none" | "hidden" => b.on = Some(false),
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset" => b.on = Some(true),
            "thin" => b.width = Some(1.0), "medium" => b.width = Some(3.0), "thick" => b.width = Some(5.0),
            _ => {
                if let Some(Len::Px(p)) = parse_len(&l, c) { b.width = Some(p); }
                else if let Some(col) = parse_color(&l) { b.color = Some(col); }
            }
        }
    }
    b
}

fn apply(st: &mut Style, parent: &Style, prop: &str, raw: &str, env: &Env) {
    let value = if raw.contains("var(") { resolve_vars(raw, &st.vars, 0) } else { raw.to_string() };
    let v = value.trim().to_lowercase();
    if v.is_empty() { return; }
    let c = Ctx { fs: st.font_size, root_fs: env.theme.font_size, vw: env.vw, _p: std::marker::PhantomData };
    let inherit = v == "inherit" || v == "unset";
    match prop {
        "display" => st.display = match v.as_str() {
            "none" => Display::None,
            "block" | "table" | "flow-root" | "grid" | "table-row-group" | "table-header-group" | "table-footer-group" | "table-caption" | "table-column-group" => Display::Block,
            "inline" | "contents" => Display::Inline,
            "inline-block" | "inline-table" | "inline-grid" | "inline-flex" => Display::InlineBlock,
            "list-item" => Display::ListItem,
            "table-row" => Display::TableRow,
            "table-cell" => Display::TableCell,
            "flex" => Display::Flex,
            _ => return,
        },
        "flex-direction" => st.flex_col = v.starts_with("column"),
        "flex-flow" => { st.flex_col = v.contains("column"); st.flex_wrap = v.contains("wrap") && !v.contains("nowrap"); }
        "flex-wrap" => st.flex_wrap = v.starts_with("wrap"),
        "justify-content" => st.justify = match v.as_str() {
            "center" => Justify::Center, "flex-end" | "end" | "right" => Justify::End,
            "space-between" => Justify::Between, "space-around" | "space-evenly" => Justify::Around, _ => Justify::Start },
        "flex-grow" => if let Ok(g) = v.parse::<f32>() { st.grow = g.max(0.0) },
        "flex" => {
            let first = split_values(&v).into_iter().next().unwrap_or_default();
            st.grow = match first.as_str() { "auto" => 1.0, "none" | "initial" => 0.0, t => t.parse::<f32>().unwrap_or(0.0).max(0.0) };
        }
        "gap" | "column-gap" | "grid-gap" => {
            if let Some(Len::Px(g)) = split_values(&v).first().and_then(|t| parse_len(t, &c)) { st.gap = g.max(0.0); }
        }
        "color" => if inherit { st.color = parent.color } else if let Some(Some(col)) = parse_color(&v) { st.color = col },
        "background-color" | "background" => {
            if inherit { st.bg = parent.bg; return; }
            if prop == "background" && v.contains("url(") && !v.contains("gradient(") && first_color(&v).is_none() { return; }
            if v == "none" { st.bg = None; return; }
            if let Some(col) = first_color(&value) { st.bg = col; }
        }
        "background-image" => {}
        "font-size" => {
            let fs = if inherit { parent.font_size }
                else if let Some(k) = font_size_keyword(&v, env.theme.font_size) { k }
                else if v == "smaller" { parent.font_size / 1.2 } else if v == "larger" { parent.font_size * 1.2 }
                else {
                    let pc = Ctx { fs: parent.font_size, ..c };
                    match parse_len(&v, &pc) { Some(Len::Px(p)) => p, Some(Len::Pct(p)) => parent.font_size * p / 100.0, _ => return }
                };
            st.font_size = fs.clamp(1.0, 400.0);
        }
        "font-weight" => if inherit { st.bold = parent.bold } else if let Some(b) = weight(&v) { st.bold = b },
        "font" => {
            let mut size_seen = false;
            for t in split_values(&v) {
                if size_seen { break; }
                if let Some(b) = weight(&t) { st.bold = b; continue; }
                if matches!(t.as_str(), "italic" | "oblique" | "small-caps") { continue; }
                let (sz, lh) = match t.split_once('/') { Some((a, b)) => (a, Some(b)), None => (t.as_str(), None) };
                let fs = font_size_keyword(sz, env.theme.font_size).or_else(|| {
                    let pc = Ctx { fs: parent.font_size, ..c };
                    match parse_len(sz, &pc) { Some(Len::Px(p)) => Some(p), Some(Len::Pct(p)) => Some(parent.font_size * p / 100.0), _ => None }
                });
                if let Some(fs) = fs {
                    st.font_size = fs.clamp(1.0, 400.0);
                    if let Some(lh) = lh { if let Some(l) = line_height(lh, &c, st.font_size) { st.line_h = l; } }
                    size_seen = true;
                }
            }
        }
        "text-align" => st.align = match v.as_str() { "center" | "-webkit-center" => Align::Center, "right" | "end" => Align::Right, "left" | "start" | "justify" => Align::Left, _ => return },
        "text-decoration" | "text-decoration-line" => st.underline = v.contains("underline"),
        "line-height" => if let Some(l) = line_height(&v, &c, st.font_size) { st.line_h = l.max(0.5) },
        "white-space" => { st.pre = matches!(v.as_str(), "pre" | "pre-wrap"); st.nowrap = v == "nowrap"; }
        "text-transform" => st.transform = match v.as_str() { "uppercase" => Transform::Upper, "lowercase" => Transform::Lower, "capitalize" => Transform::Capitalize, "none" => Transform::None, _ => return },
        "list-style" | "list-style-type" => {
            st.list = if v.contains("none") { ListType::None } else if v.contains("decimal") || v.contains("alpha") || v.contains("roman") { ListType::Decimal }
                else if v.contains("circle") { ListType::Circle } else if v.contains("square") { ListType::Square } else if v.contains("disc") { ListType::Disc } else { return };
        }
        "box-sizing" => st.border_box = v == "border-box",
        "width" => if let Some(l) = parse_len(&v, &c) { st.width = l },
        "height" => if let Some(l) = parse_len(&v, &c) { st.height = l },
        "min-width" => if let Some(l) = parse_len(&v, &c) { st.min_width = l },
        "max-width" => st.max_width = if v == "none" { Len::Auto } else if let Some(l) = parse_len(&v, &c) { l } else { return },
        "margin" => if let Some(b) = box4(&v, &c) { st.margin = b },
        "padding" => if let Some(b) = box4(&v, &c) { st.padding = b },
        "margin-inline" | "padding-inline" | "margin-block" | "padding-block" => {
            let t: Option<Vec<Len>> = split_values(&v).iter().map(|x| parse_len(x, &c)).collect();
            if let Some(t) = t { if !t.is_empty() {
                let (a, b) = (t[0], *t.get(1).unwrap_or(&t[0]));
                let target = if prop.starts_with("margin") { &mut st.margin } else { &mut st.padding };
                if prop.ends_with("inline") { target[3] = a; target[1] = b; } else { target[0] = a; target[2] = b; }
            } }
        }
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let b = parse_border(&v, &c);
            let sides: Vec<usize> = if prop == "border" { vec![0, 1, 2, 3] } else { vec![side_index(&prop[7..]).unwrap()] };
            for s in sides {
                st.border_on[s] = b.on.unwrap_or(false);
                st.border_w[s] = b.width.unwrap_or(3.0);
                st.border_c[s] = match b.color { Some(Some(col)) => Some(col), _ => None };
            }
        }
        "border-style" => { let on = !(v.contains("none") || v.contains("hidden")); for s in 0..4 { st.border_on[s] = on; } }
        "border-width" => if let Some(b) = box4(&v, &c) { for s in 0..4 { st.border_w[s] = px(b[s]).unwrap_or(3.0); } },
        "border-color" => if let Some(col) = first_color(&value) { for s in 0..4 { st.border_c[s] = col; } },
        p if p.starts_with("margin-") || p.starts_with("padding-") => {
            let (kind, side) = p.split_once('-').unwrap();
            if let (Some(i), Some(l)) = (side_index(side), parse_len(&v, &c)) {
                if kind == "margin" { st.margin[i] = l } else { st.padding[i] = l }
            }
        }
        p if p.starts_with("border-") => {
            let parts: Vec<&str> = p.split('-').collect();
            if parts.len() == 3 {
                if let Some(i) = side_index(parts[1]) {
                    match parts[2] {
                        "width" => if let Some(Len::Px(w)) = parse_len(&v, &c) { st.border_w[i] = w },
                        "style" => st.border_on[i] = !(v.contains("none") || v.contains("hidden")),
                        "color" => if let Some(col) = first_color(&value) { st.border_c[i] = col },
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
}

// ───────────────────────────── Presentational attributes ─────────────────────────────

fn d(p: &str, v: String) -> Decl { Decl { prop: p.into(), value: v, important: false } }

fn legacy_color(c: &str) -> String {
    let t = c.trim();
    if (t.len() == 6 || t.len() == 3) && t.chars().all(|x| x.is_ascii_hexdigit()) { format!("#{t}") } else { t.to_string() }
}

fn hints(node: &Handle, tag: &str) -> Vec<Decl> {
    let mut v = vec![];
    if let Some(c) = attr(node, "bgcolor") { v.push(d("background-color", legacy_color(&c))); }
    if tag == "font" { if let Some(c) = attr(node, "color") { v.push(d("color", legacy_color(&c))); } }
    if let Some(a) = attr(node, "align") {
        let a = a.to_lowercase();
        if tag == "table" || tag == "img" {
            if a == "center" { v.push(d("margin-left", "auto".into())); v.push(d("margin-right", "auto".into())); }
        } else if matches!(a.as_str(), "center" | "left" | "right") { v.push(d("text-align", a)); }
    }
    if matches!(tag, "table" | "td" | "th") {
        if let Some(w) = attr(node, "width") {
            let w = w.trim();
            if w.ends_with('%') && w[..w.len() - 1].parse::<f32>().is_ok() { v.push(d("width", w.into())); }
            else if let Ok(n) = w.parse::<f32>() { v.push(d("width", format!("{n}px"))); }
        }
    }
    v
}

// ───────────────────────────── Cascade ─────────────────────────────

fn compute(node: &Handle, tag: &str, parent: &Style, env: &Env) -> Style {
    let hint = hints(node, tag);
    let inline = attr(node, "style").map(|s| parse_declarations(&s)).unwrap_or_default();
    let mut cands: Vec<((bool, u8, u32, usize), &Decl)> = vec![];
    for r in env.rules {
        if r.min_w.map_or(false, |m| env.vw < m) || r.max_w.map_or(false, |m| env.vw > m) { continue; }
        if css::matches(&r.selector, node) {
            for dcl in r.decls.iter() { cands.push(((dcl.important && r.origin > 0, r.origin, r.selector.spec, r.order), dcl)); }
        }
    }
    for dcl in &hint { cands.push(((false, 1, 0, 0), dcl)); }
    for dcl in &inline { cands.push(((dcl.important, 3, 0, 0), dcl)); }
    cands.sort_by(|a, b| a.0.cmp(&b.0));

    let mut st = parent.inherit();
    let mut vars: Option<HashMap<String, String>> = None;
    for (_, dcl) in &cands {
        if dcl.prop.starts_with("--") { vars.get_or_insert_with(|| (*parent.vars).clone()).insert(dcl.prop.clone(), dcl.value.clone()); }
    }
    if let Some(m) = vars { st.vars = Rc::new(m); }
    for (_, dcl) in &cands { if dcl.prop == "font-size" || dcl.prop == "font" { apply(&mut st, parent, &dcl.prop, &dcl.value, env); } }
    for (_, dcl) in &cands {
        if dcl.prop != "font-size" && dcl.prop != "font" && !dcl.prop.starts_with("--") { apply(&mut st, parent, &dcl.prop, &dcl.value, env); }
    }
    if tag == "a" {
        if let Some(h) = attr(node, "href") {
            let l = h.trim().to_lowercase();
            st.link = if l.starts_with('#') || l.starts_with("javascript:") || l.starts_with("mailto:") || l.starts_with("tel:") || l.is_empty() { None }
                else { crate::net::resolve(env.base, h.trim()).map(|u| Rc::from(u.as_str())) };
        }
    }
    st
}

// ───────────────────────────── Styled tree ─────────────────────────────

fn blocky(d: Display) -> bool { matches!(d, Display::Block | Display::ListItem | Display::TableRow | Display::TableCell | Display::Flex) }

fn build_node(node: &Handle, parent: &Rc<Style>, env: &Env, out: &mut Vec<SNode>) {
    match &node.data {
        NodeData::Text { contents } => out.push(SNode::Text(contents.borrow().to_string(), parent.clone())),
        NodeData::Element { name, .. } => {
            let tag: &str = &name.local;
            let st = compute(node, tag, parent, env);
            if st.display == Display::None { return; }
            let st = Rc::new(st);
            let mut e = SElem { tag: tag.to_string(), style: st.clone(), children: vec![], marker: None, alt: None, block: false };
            if tag == "input" {
                let ty = attr(node, "type").unwrap_or_default().to_lowercase();
                let value = attr(node, "value").unwrap_or_default();
                let checked = attr(node, "checked").is_some();
                let (text, placeholder) = match ty.as_str() {
                    "submit" => (if value.is_empty() { "Submit".to_string() } else { value }, false),
                    "reset" => (if value.is_empty() { "Reset".to_string() } else { value }, false),
                    "button" => (value, false),
                    "checkbox" => (if checked { "✓".to_string() } else { String::new() }, false),
                    "radio" => (if checked { "●".to_string() } else { String::new() }, false),
                    "hidden" | "image" | "file" => (String::new(), false),
                    "password" => ("•".repeat(value.chars().count()), false),
                    _ => if !value.is_empty() { (value, false) } else { (attr(node, "placeholder").unwrap_or_default(), true) },
                };
                if !text.is_empty() {
                    let cs = if placeholder { let mut c = (*st).clone(); c.color = 0x757575; Rc::new(c) } else { st.clone() };
                    e.children.push(SNode::Text(text, cs));
                }
            } else if tag == "img" { e.alt = attr(node, "alt").filter(|a| !a.trim().is_empty()); }
            if tag != "br" && tag != "img" && tag != "input" {
                for ch in node.children.borrow().iter() { build_node(ch, &st, env, &mut e.children); }
            }
            let mut n = 0;
            for ch in e.children.iter_mut() {
                if let SNode::Elem(ce) = ch {
                    if ce.style.display == Display::ListItem {
                        n += 1;
                        ce.marker = match ce.style.list { ListType::None => None, ListType::Disc => Some("•".into()), ListType::Circle => Some("◦".into()), ListType::Square => Some("▪".into()), ListType::Decimal => Some(format!("{n}.")) };
                    }
                }
            }
            e.block = blocky(st.display) || (st.display == Display::Inline && e.children.iter().any(|c| matches!(c, SNode::Elem(ce) if ce.block)));
            out.push(SNode::Elem(e));
        }
        _ => for ch in node.children.borrow().iter() { build_node(ch, parent, env, out); },
    }
}

/// Returns the styled tree and the canvas (page) background color if the page sets one.
pub fn build_tree(dom: &RcDom, env: &Env) -> (Vec<SNode>, Option<u32>) {
    let root = Rc::new(Style::root(env.theme));
    let mut out = vec![];
    for ch in dom.document.children.borrow().iter() { build_node(ch, &root, env, &mut out); }
    let mut bg = None;
    for n in &out {
        if let SNode::Elem(e) = n {
            if e.tag == "html" {
                bg = e.style.bg;
                if bg.is_none() { for c in &e.children { if let SNode::Elem(b) = c { if b.tag == "body" { bg = b.style.bg; } } } }
            }
        }
    }
    (out, bg)
}