//! A small CSS engine: stylesheet + selector parsing, selector matching, colors.

use markup5ever_rcdom::{Handle, NodeData};
use std::rc::Rc;

// ───────────────────────────── DOM helpers ─────────────────────────────

pub fn is_element(n: &Handle) -> bool { matches!(n.data, NodeData::Element { .. }) }

pub fn attr(node: &Handle, name: &str) -> Option<String> {
    if let NodeData::Element { attrs, .. } = &node.data {
        return attrs.borrow().iter().find(|a| &*a.name.local == name).map(|a| a.value.to_string());
    }
    None
}

pub fn text_of(node: &Handle, out: &mut String) {
    if let NodeData::Text { contents } = &node.data { out.push_str(&contents.borrow()); }
    for ch in node.children.borrow().iter() { text_of(ch, out); }
}

fn parent(node: &Handle) -> Option<Handle> {
    let p = node.parent.take();
    let r = p.as_ref().and_then(|w| w.upgrade());
    node.parent.set(p);
    r
}

fn parent_el(node: &Handle) -> Option<Handle> { parent(node).filter(is_element) }

fn prev_el(node: &Handle) -> Option<Handle> {
    let p = parent(node)?;
    let ch = p.children.borrow();
    let idx = ch.iter().position(|c| Rc::ptr_eq(c, node))?;
    ch[..idx].iter().rev().find(|c| is_element(c)).cloned()
}

fn next_el(node: &Handle) -> Option<Handle> {
    let p = parent(node)?;
    let ch = p.children.borrow();
    let idx = ch.iter().position(|c| Rc::ptr_eq(c, node))?;
    ch[idx + 1..].iter().find(|c| is_element(c)).cloned()
}

// ───────────────────────────── Types ─────────────────────────────

#[derive(Clone, Debug)]
pub struct Decl { pub prop: String, pub value: String, pub important: bool }

pub struct Rule {
    pub selector: Selector,
    pub decls: Rc<Vec<Decl>>,
    pub order: usize,
    /// 0 = user-agent, 2 = author
    pub origin: u8,
    pub min_w: Option<f32>,
    pub max_w: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Comb { Descendant, Child, Adjacent, Sibling }
#[derive(Clone, Debug)]
enum AttrOp { Exists, Eq, Word, Prefix, Suffix, Contains, Dash }
#[derive(Clone, Debug)]
struct AttrSel { name: String, op: AttrOp, val: String }
#[derive(Clone, Debug)]
enum Pseudo { FirstChild, LastChild, OnlyChild, Root, Link, Empty, Not(Box<Compound>), Never }
#[derive(Clone, Debug, Default)]
struct Compound { tag: Option<String>, id: Option<String>, classes: Vec<String>, attrs: Vec<AttrSel>, pseudos: Vec<Pseudo> }

#[derive(Clone, Debug)]
pub struct Selector { parts: Vec<(Comb, Compound)>, pub spec: u32 }

// ───────────────────────────── Selector parsing ─────────────────────────────

fn is_ident_char(c: char) -> bool { c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii() }

fn ident(ch: &[char], mut i: usize) -> (String, usize) {
    let mut s = String::new();
    while i < ch.len() {
        if ch[i] == '\\' && i + 1 < ch.len() { s.push(ch[i + 1]); i += 2; }
        else if is_ident_char(ch[i]) { s.push(ch[i]); i += 1; }
        else { break; }
    }
    (s, i)
}

fn parse_attr(inner: &str) -> Option<AttrSel> {
    let inner = inner.trim();
    let Some(eq) = inner.find('=') else {
        return Some(AttrSel { name: inner.to_lowercase(), op: AttrOp::Exists, val: String::new() });
    };
    let (mut name, mut op) = (&inner[..eq], AttrOp::Eq);
    if let Some(last) = name.chars().last() {
        let o = match last { '~' => Some(AttrOp::Word), '^' => Some(AttrOp::Prefix), '$' => Some(AttrOp::Suffix), '*' => Some(AttrOp::Contains), '|' => Some(AttrOp::Dash), _ => None };
        if let Some(o) = o { op = o; name = &name[..name.len() - 1]; }
    }
    let mut val = inner[eq + 1..].trim().to_string();
    if val.ends_with(" i") || val.ends_with(" s") { val.truncate(val.len() - 2); val = val.trim().to_string(); }
    let val = val.trim_matches(|c| c == '"' || c == '\'').to_string();
    Some(AttrSel { name: name.trim().to_lowercase(), op, val })
}

fn parse_compound(ch: &[char], mut i: usize) -> Option<(Compound, usize)> {
    let n = ch.len();
    let mut cp = Compound::default();
    while i < n {
        match ch[i] {
            '*' => i += 1,
            '.' => { let (s, ni) = ident(ch, i + 1); if s.is_empty() { return None; } cp.classes.push(s); i = ni; }
            '#' => { let (s, ni) = ident(ch, i + 1); if s.is_empty() { return None; } cp.id = Some(s); i = ni; }
            '[' => {
                let mut j = i + 1; let mut q = '\0';
                while j < n { let c = ch[j]; if q != '\0' { if c == q { q = '\0'; } } else if c == '"' || c == '\'' { q = c; } else if c == ']' { break; } j += 1; }
                if j >= n { return None; }
                let inner: String = ch[i + 1..j].iter().collect();
                cp.attrs.push(parse_attr(&inner)?);
                i = j + 1;
            }
            ':' => {
                i += 1;
                if i < n && ch[i] == ':' { return None; } // pseudo-elements: unsupported, drop the selector
                let (name, ni) = ident(ch, i);
                i = ni;
                let mut arg: Option<String> = None;
                if i < n && ch[i] == '(' {
                    let (mut depth, mut j) = (1, i + 1);
                    while j < n && depth > 0 { if ch[j] == '(' { depth += 1; } else if ch[j] == ')' { depth -= 1; } j += 1; }
                    arg = Some(ch[i + 1..j.saturating_sub(1).max(i + 1)].iter().collect());
                    i = j;
                }
                let p = match name.to_lowercase().as_str() {
                    "first-child" => Pseudo::FirstChild,
                    "last-child" => Pseudo::LastChild,
                    "only-child" => Pseudo::OnlyChild,
                    "root" => Pseudo::Root,
                    "link" | "any-link" => Pseudo::Link,
                    "empty" => Pseudo::Empty,
                    "not" => {
                        let a: Vec<char> = arg?.chars().collect();
                        Pseudo::Not(Box::new(parse_compound(&a, 0)?.0))
                    }
                    "before" | "after" | "first-line" | "first-letter" => return None,
                    _ => Pseudo::Never, // :hover, :focus, :nth-child(...) ... never match
                };
                cp.pseudos.push(p);
            }
            c if is_ident_char(c) || c == '\\' => { let (s, ni) = ident(ch, i); cp.tag = Some(s.to_lowercase()); i = ni; }
            _ => break,
        }
    }
    Some((cp, i))
}

pub fn parse_selector(src: &str) -> Option<Selector> {
    let ch: Vec<char> = src.trim().chars().collect();
    let n = ch.len();
    if n == 0 { return None; }
    let (mut i, mut parts) = (0, Vec::<(Comb, Compound)>::new());
    loop {
        let mut ws = false;
        while i < n && ch[i].is_whitespace() { ws = true; i += 1; }
        if i >= n { break; }
        let mut comb = Comb::Descendant;
        if matches!(ch[i], '>' | '+' | '~') {
            if parts.is_empty() { return None; }
            comb = match ch[i] { '>' => Comb::Child, '+' => Comb::Adjacent, _ => Comb::Sibling };
            i += 1;
            while i < n && ch[i].is_whitespace() { i += 1; }
            if i >= n { return None; }
        } else if !ws && !parts.is_empty() { return None; }
        let (cp, ni) = parse_compound(&ch, i)?;
        if ni == i { return None; }
        i = ni;
        parts.push((comb, cp));
    }
    if parts.is_empty() { return None; }
    let mut spec = 0;
    for (_, c) in &parts {
        spec += c.id.is_some() as u32 * 10_000;
        spec += (c.classes.len() + c.attrs.len() + c.pseudos.len()) as u32 * 100;
        spec += c.tag.is_some() as u32;
    }
    Some(Selector { parts, spec })
}

// ───────────────────────────── Matching ─────────────────────────────

fn compound_matches(cp: &Compound, node: &Handle) -> bool {
    let NodeData::Element { name, attrs, .. } = &node.data else { return false };
    if let Some(t) = &cp.tag { if &*name.local != t.as_str() { return false; } }
    let attrs = attrs.borrow();
    let get = |n: &str| -> Option<&str> { attrs.iter().find(|a| &*a.name.local == n).map(|a| &*a.value) };
    if let Some(id) = &cp.id { if get("id") != Some(id.as_str()) { return false; } }
    for cl in &cp.classes {
        match get("class") { Some(v) if v.split_whitespace().any(|x| x == cl) => {} _ => return false }
    }
    for a in &cp.attrs {
        let Some(v) = get(&a.name) else { return false };
        let ok = match a.op {
            AttrOp::Exists => true,
            AttrOp::Eq => v == a.val,
            AttrOp::Word => v.split_whitespace().any(|x| x == a.val),
            AttrOp::Prefix => !a.val.is_empty() && v.starts_with(&a.val),
            AttrOp::Suffix => !a.val.is_empty() && v.ends_with(&a.val),
            AttrOp::Contains => !a.val.is_empty() && v.contains(&a.val),
            AttrOp::Dash => v == a.val || v.starts_with(&format!("{}-", a.val)),
        };
        if !ok { return false; }
    }
    for p in &cp.pseudos {
        let ok = match p {
            Pseudo::FirstChild => prev_el(node).is_none(),
            Pseudo::LastChild => next_el(node).is_none(),
            Pseudo::OnlyChild => prev_el(node).is_none() && next_el(node).is_none(),
            Pseudo::Root => parent(node).map_or(true, |p| !is_element(&p)),
            Pseudo::Link => matches!(&*name.local, "a" | "area") && get("href").is_some(),
            Pseudo::Empty => node.children.borrow().is_empty(),
            Pseudo::Not(inner) => !compound_matches(inner, node),
            Pseudo::Never => false,
        };
        if !ok { return false; }
    }
    true
}

fn match_from(parts: &[(Comb, Compound)], idx: usize, node: &Handle) -> bool {
    if !compound_matches(&parts[idx].1, node) { return false; }
    if idx == 0 { return true; }
    match parts[idx].0 {
        Comb::Descendant => {
            let mut p = parent_el(node);
            while let Some(pp) = p {
                if match_from(parts, idx - 1, &pp) { return true; }
                p = parent_el(&pp);
            }
            false
        }
        Comb::Child => parent_el(node).map_or(false, |p| match_from(parts, idx - 1, &p)),
        Comb::Adjacent => prev_el(node).map_or(false, |p| match_from(parts, idx - 1, &p)),
        Comb::Sibling => {
            let mut p = prev_el(node);
            while let Some(pp) = p {
                if match_from(parts, idx - 1, &pp) { return true; }
                p = prev_el(&pp);
            }
            false
        }
    }
}

pub fn matches(sel: &Selector, node: &Handle) -> bool { match_from(&sel.parts, sel.parts.len() - 1, node) }

// ───────────────────────────── Stylesheet parsing ─────────────────────────────

fn strip_comments(s: &str) -> String {
    let (mut out, b, mut i) = (String::with_capacity(s.len()), s.as_bytes(), 0);
    while i < b.len() {
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            match s[i + 2..].find("*/") { Some(e) => { i += 2 + e + 2; continue; } None => break }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// First index >= from holding one of `targets`, outside strings and parentheses.
fn find_top(s: &str, from: usize, targets: &[u8]) -> Option<usize> {
    let (b, mut i, mut paren, mut q) = (s.as_bytes(), from, 0i32, 0u8);
    while i < b.len() {
        let c = b[i];
        if q != 0 { if c == b'\\' { i += 2; continue; } if c == q { q = 0; } }
        else if c == b'"' || c == b'\'' { q = c; }
        else if c == b'(' { paren += 1; }
        else if c == b')' { paren -= 1; }
        else if paren <= 0 && targets.contains(&c) { return Some(i); }
        i += 1;
    }
    None
}

fn matching_brace(s: &str, open: usize) -> usize {
    let (b, mut i, mut depth, mut q) = (s.as_bytes(), open, 0i32, 0u8);
    while i < b.len() {
        let c = b[i];
        if q != 0 { if c == b'\\' { i += 2; continue; } if c == q { q = 0; } }
        else if c == b'"' || c == b'\'' { q = c; }
        else if c == b'{' { depth += 1; }
        else if c == b'}' { depth -= 1; if depth == 0 { return i; } }
        i += 1;
    }
    s.len()
}

pub fn parse_declarations(body: &str) -> Vec<Decl> {
    let (mut v, mut i) = (vec![], 0);
    loop {
        let end = find_top(body, i, b";").unwrap_or(body.len());
        let part = &body[i..end];
        if let Some(c) = part.find(':') {
            let prop = part[..c].trim();
            let mut val = part[c + 1..].trim().to_string();
            let mut important = false;
            if let Some(p) = val.to_ascii_lowercase().rfind("!important") { important = true; val = val[..p].trim().to_string(); }
            if !prop.is_empty() && !val.is_empty() {
                let prop = if prop.starts_with("--") { prop.to_string() } else { prop.to_lowercase() };
                v.push(Decl { prop, value: val, important });
            }
        }
        if end >= body.len() { break; }
        i = end + 1;
    }
    v
}

fn px_of(s: &str) -> Option<f32> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("px") { return v.trim().parse().ok(); }
    if let Some(v) = s.strip_suffix("rem") { return v.trim().parse::<f32>().ok().map(|x| x * 16.0); }
    if let Some(v) = s.strip_suffix("em") { return v.trim().parse::<f32>().ok().map(|x| x * 16.0); }
    s.parse().ok()
}

/// Evaluate an @media prelude. None = never applies; Some((min, max)) = viewport width constraints.
pub fn eval_media(prelude: &str) -> Option<(Option<f32>, Option<f32>)> {
    let p = prelude.to_lowercase();
    if p.trim().is_empty() { return Some((None, None)); }
    let has_type = |t: &str| p.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == t);
    if has_type("not") { return None; }
    if has_type("print") && !has_type("screen") && !has_type("all") { return None; }
    if p.contains("prefers-color-scheme: dark") || p.contains("prefers-color-scheme:dark") || p.contains("prefers-reduced-motion: reduce") { return None; }
    let (mut mn, mut mx) = (None, None);
    let mut rest = p.as_str();
    while let Some(a) = rest.find('(') {
        let Some(b) = rest[a..].find(')') else { break };
        let feat = &rest[a + 1..a + b];
        if let Some((k, v)) = feat.split_once(':') {
            match k.trim() {
                "min-width" => mn = px_of(v).or(mn),
                "max-width" => mx = px_of(v).or(mx),
                "min-resolution" | "-webkit-min-device-pixel-ratio" => return None,
                _ => {}
            }
        }
        rest = &rest[a + b + 1..];
    }
    Some((mn, mx))
}

fn parse_rules(css: &str, origin: u8, min_w: Option<f32>, max_w: Option<f32>, out: &mut Vec<Rule>, order: &mut usize) {
    let mut i = 0;
    while i < css.len() {
        let rest = &css[i..];
        let trimmed = rest.trim_start();
        i += rest.len() - trimmed.len();
        if i >= css.len() { break; }
        let b = css.as_bytes()[i];
        if b == b'}' { i += 1; continue; }
        if css[i..].starts_with("<!--") { i += 4; continue; }
        if css[i..].starts_with("-->") { i += 3; continue; }
        if b == b'@' {
            let Some(j) = find_top(css, i, b"{;") else { break };
            let prelude = &css[i..j];
            if css.as_bytes()[j] == b';' { i = j + 1; continue; }
            let end = matching_brace(css, j);
            let inner = &css[j + 1..end.min(css.len())];
            i = (end + 1).min(css.len());
            let name = prelude[1..].split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("").to_lowercase();
            let args = prelude[1 + name.len()..].trim();
            match name.as_str() {
                "media" => if let Some((mn, mx)) = eval_media(args) {
                    let mn2 = match (min_w, mn) { (Some(a), Some(b)) => Some(a.max(b)), (a, b) => a.or(b) };
                    let mx2 = match (max_w, mx) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
                    parse_rules(inner, origin, mn2, mx2, out, order);
                },
                "supports" | "layer" | "document" => parse_rules(inner, origin, min_w, max_w, out, order),
                _ => {}
            }
            continue;
        }
        let Some(j) = find_top(css, i, b"{") else { break };
        let prelude = css[i..j].trim();
        let end = matching_brace(css, j);
        let body = &css[j + 1..end.min(css.len())];
        i = (end + 1).min(css.len());
        let decls = Rc::new(parse_declarations(body));
        let mut k = 0;
        loop {
            let e = find_top(prelude, k, b",").unwrap_or(prelude.len());
            if let Some(sel) = parse_selector(&prelude[k..e]) {
                out.push(Rule { selector: sel, decls: decls.clone(), order: *order, origin, min_w, max_w });
                *order += 1;
            }
            if e >= prelude.len() { break; }
            k = e + 1;
        }
    }
}

pub fn parse_stylesheet(src: &str, origin: u8, order: &mut usize) -> Vec<Rule> {
    let mut out = vec![];
    parse_rules(&strip_comments(src), origin, None, None, &mut out, order);
    out
}

// ───────────────────────────── Colors ─────────────────────────────

const NAMED: &[(&str, u32)] = &[
    ("black", 0x000000), ("silver", 0xc0c0c0), ("gray", 0x808080), ("grey", 0x808080), ("white", 0xffffff),
    ("maroon", 0x800000), ("red", 0xff0000), ("purple", 0x800080), ("fuchsia", 0xff00ff), ("magenta", 0xff00ff),
    ("green", 0x008000), ("lime", 0x00ff00), ("olive", 0x808000), ("yellow", 0xffff00), ("navy", 0x000080),
    ("blue", 0x0000ff), ("teal", 0x008080), ("aqua", 0x00ffff), ("cyan", 0x00ffff), ("orange", 0xffa500),
    ("pink", 0xffc0cb), ("brown", 0xa52a2a), ("gold", 0xffd700), ("indigo", 0x4b0082), ("violet", 0xee82ee),
    ("crimson", 0xdc143c), ("coral", 0xff7f50), ("tomato", 0xff6347), ("salmon", 0xfa8072), ("khaki", 0xf0e68c),
    ("tan", 0xd2b48c), ("beige", 0xf5f5dc), ("ivory", 0xfffff0), ("lavender", 0xe6e6fa), ("turquoise", 0x40e0d0),
    ("skyblue", 0x87ceeb), ("steelblue", 0x4682b4), ("royalblue", 0x4169e1), ("dodgerblue", 0x1e90ff),
    ("darkblue", 0x00008b), ("lightblue", 0xadd8e6), ("darkgreen", 0x006400), ("lightgreen", 0x90ee90),
    ("forestgreen", 0x228b22), ("darkred", 0x8b0000), ("darkgray", 0xa9a9a9), ("darkgrey", 0xa9a9a9),
    ("lightgray", 0xd3d3d3), ("lightgrey", 0xd3d3d3), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("gainsboro", 0xdcdcdc), ("whitesmoke", 0xf5f5f5), ("snow", 0xfffafa), ("orangered", 0xff4500),
    ("darkorange", 0xff8c00), ("chocolate", 0xd2691e), ("firebrick", 0xb22222), ("hotpink", 0xff69b4),
    ("deeppink", 0xff1493), ("slategray", 0x708090), ("slategrey", 0x708090), ("midnightblue", 0x191970),
    ("darkslategray", 0x2f4f4f), ("aliceblue", 0xf0f8ff), ("ghostwhite", 0xf8f8ff), ("mintcream", 0xf5fffa),
    ("honeydew", 0xf0fff0), ("linen", 0xfaf0e6), ("seashell", 0xfff5ee), ("wheat", 0xf5deb3), ("sienna", 0xa0522d),
    ("peru", 0xcd853f), ("plum", 0xdda0dd), ("orchid", 0xda70d6), ("lightyellow", 0xffffe0), ("lightpink", 0xffb6c1),
    ("cornflowerblue", 0x6495ed), ("rebeccapurple", 0x663399), ("darkviolet", 0x9400d3), ("limegreen", 0x32cd32),
    ("seagreen", 0x2e8b57), ("mediumblue", 0x0000cd), ("lightsteelblue", 0xb0c4de), ("lightcoral", 0xf08080),
];

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 { 0 => (c, x, 0.0), 1 => (x, c, 0.0), 2 => (0.0, c, x), 3 => (0.0, x, c), 4 => (x, 0.0, c), _ => (c, 0.0, x) };
    let m = l - c / 2.0;
    let f = |v: f32| (((v + m) * 255.0).round().clamp(0.0, 255.0)) as u32;
    (f(r) << 16) | (f(g) << 8) | f(b)
}

/// None = not a color; Some(None) = transparent; Some(Some(rgb)) = a color.
pub fn parse_color(s: &str) -> Option<Option<u32>> {
    let s = s.trim().to_lowercase();
    if s == "transparent" { return Some(None); }
    if let Some(h) = s.strip_prefix('#') {
        if !h.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
        return match h.len() {
            3 | 4 => {
                let d: Vec<u32> = h.chars().map(|c| c.to_digit(16).unwrap() * 17).collect();
                if d.len() == 4 && d[3] == 0 { return Some(None); }
                Some(Some((d[0] << 16) | (d[1] << 8) | d[2]))
            }
            6 => u32::from_str_radix(h, 16).ok().map(Some),
            8 => { if &h[6..] == "00" { return Some(None); } u32::from_str_radix(&h[..6], 16).ok().map(Some) }
            _ => None,
        };
    }
    if s.starts_with("rgb") || s.starts_with("hsl") {
        let a = s.find('(')?; let b = s.rfind(')')?;
        let nums: Vec<&str> = s[a + 1..b].split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|x| !x.is_empty()).collect();
        if nums.len() < 3 { return None; }
        if nums.len() >= 4 { if let Ok(al) = nums[3].trim_end_matches('%').parse::<f32>() { if al == 0.0 { return Some(None); } } }
        let num = |t: &str, scale: f32| -> Option<f32> {
            if let Some(p) = t.strip_suffix('%') { p.parse::<f32>().ok().map(|v| v / 100.0 * scale) } else { t.trim_end_matches("deg").parse::<f32>().ok() }
        };
        if s.starts_with("rgb") {
            let f = |t: &str| num(t, 255.0).map(|v| v.round().clamp(0.0, 255.0) as u32);
            return Some(Some((f(nums[0])? << 16) | (f(nums[1])? << 8) | f(nums[2])?));
        }
        let hh = num(nums[0], 360.0)?;
        let ss = nums[1].trim_end_matches('%').parse::<f32>().ok()? / 100.0;
        let ll = nums[2].trim_end_matches('%').parse::<f32>().ok()? / 100.0;
        return Some(Some(hsl_to_rgb(hh, ss, ll)));
    }
    NAMED.iter().find(|(n, _)| *n == s).map(|(_, c)| Some(*c))
}