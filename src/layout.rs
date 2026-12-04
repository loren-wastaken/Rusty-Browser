//! HTML -> DOM -> list of positioned words. A deliberately simple layout
//! engine: block elements stack vertically, text flows and wraps inline.

use crate::fonts::Fonts;
use crate::theme::Theme;
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32, // baseline
    pub w: f32,
    pub size: f32,
    pub bold: bool,
    pub color: u32,
    pub link: Option<String>,
    /// width of the space before this word when it continues the same link (keeps underlines unbroken)
    pub gap: f32,
}

pub struct Page {
    pub words: Vec<Word>,
    pub height: f32,
    pub title: String,
}

pub fn parse(html: &str) -> RcDom {
    parse_document(RcDom::default(), Default::default()).one(html)
}

#[derive(Clone)]
struct Style {
    size: f32,
    bold: bool,
    color: u32,
    link: Option<String>,
    pre: bool,
}

struct Ctx<'a> {
    fonts: &'a Fonts,
    link_color: u32,
    base_size: f32,
    base: &'a str,
    width: f32,
    margin: f32,
    indent: f32,
    x: f32,
    y: f32,
    line: Vec<Word>,
    line_size: f32,
    space: bool,
    out: Vec<Word>,
    title: String,
}

pub fn layout(dom: &RcDom, fonts: &Fonts, theme: &Theme, width: f32, base: &str) -> Page {
    let mut c = Ctx {
        fonts, link_color: theme.link, base_size: theme.font_size, base, width, margin: 16.0, indent: 0.0, x: 16.0, y: 12.0,
        line: vec![], line_size: 0.0, space: false, out: vec![], title: String::new(),
    };
    let style = Style { size: theme.font_size, bold: false, color: theme.text, link: None, pre: false };
    c.walk(&dom.document, &style);
    c.flush();
    Page { height: c.y + 24.0, words: c.out, title: c.title }
}

fn attr(node: &Handle, name: &str) -> Option<String> {
    if let NodeData::Element { attrs, .. } = &node.data {
        return attrs.borrow().iter().find(|a| &*a.name.local == name).map(|a| a.value.to_string());
    }
    None
}

fn text_of(node: &Handle, out: &mut String) {
    if let NodeData::Text { contents } = &node.data {
        out.push_str(&contents.borrow());
    }
    for ch in node.children.borrow().iter() {
        text_of(ch, out);
    }
}

impl<'a> Ctx<'a> {
    fn left(&self) -> f32 { self.margin + self.indent }

    fn flush(&mut self) {
        if !self.line.is_empty() {
            let size = self.line_size;
            for mut w in self.line.drain(..) {
                w.y = self.y + size;
                self.out.push(w);
            }
            self.y += size * 1.35;
        }
        self.x = self.left();
        self.line_size = 0.0;
        self.space = false;
    }

    fn gap(&mut self, px: f32) {
        self.flush();
        self.y += px;
    }

    fn place(&mut self, text: &str, st: &Style) {
        let w = self.fonts.width(text, st.size, st.bold);
        let mut sp = if !self.line.is_empty() && self.space {
            self.fonts.width(" ", st.size, st.bold)
        } else { 0.0 };
        if !st.pre && !self.line.is_empty() && self.x + sp + w > self.width - self.margin {
            self.flush();
            sp = 0.0;
        }
        let gap = if sp > 0.0 && st.link.is_some() && self.line.last().map_or(false, |p| p.link == st.link) { sp } else { 0.0 };
        self.x += sp;
        self.line.push(Word {
            text: text.to_string(), x: self.x, y: 0.0, w, size: st.size, bold: st.bold,
            color: st.color, link: st.link.clone(), gap,
        });
        self.x += w;
        self.line_size = self.line_size.max(st.size);
        self.space = false;
    }

    fn text(&mut self, s: &str, st: &Style) {
        if st.pre {
            for l in s.split('\n') {
                if !l.is_empty() { self.place(&l.replace('\t', "    "), st); }
                self.flush();
            }
            return;
        }
        if s.starts_with(char::is_whitespace) { self.space = true; }
        let mut first = true;
        for word in s.split_whitespace() {
            if !first { self.space = true; }
            first = false;
            self.place(word, st);
        }
        if !first && s.ends_with(char::is_whitespace) { self.space = true; }
    }

    fn walk(&mut self, node: &Handle, st: &Style) {
        match &node.data {
            NodeData::Text { contents } => {
                let s = contents.borrow().to_string();
                self.text(&s, st);
            }
            NodeData::Element { name, .. } => {
                let tag: &str = &name.local;
                let mut st = st.clone();
                match tag {
                    "script" | "style" | "noscript" | "template" | "svg" | "iframe" | "canvas" => return,
                    "title" => {
                        let mut t = String::new();
                        text_of(node, &mut t);
                        self.title = t.split_whitespace().collect::<Vec<_>>().join(" ");
                        return;
                    }
                    "br" => { self.flush(); return; }
                    "hr" => { self.gap(6.0); self.place(&"─".repeat(40), &st); self.gap(6.0); return; }
                    "a" => {
                        if let Some(h) = attr(node, "href") {
                            st.link = crate::net::resolve(self.base, &h);
                            st.color = self.link_color;
                        }
                    }
                    "b" | "strong" => st.bold = true,
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        let k = match tag { "h1" => 2.0, "h2" => 1.6, "h3" => 1.3, _ => 1.1 };
                        st.size = self.base_size * k;
                        st.bold = true;
                        self.gap(st.size * 0.5);
                    }
                    "p" | "ul" | "ol" | "blockquote" | "table" => self.gap(8.0),
                    "pre" => { self.gap(8.0); st.pre = true; }
                    "div" | "section" | "article" | "header" | "footer" | "nav" | "main"
                    | "aside" | "tr" | "form" | "figure" | "dl" | "dt" | "dd" => self.flush(),
                    "li" => {
                        self.flush();
                        self.place("•", &st);
                        self.space = true;
                    }
                    _ => {}
                }
                let indented = matches!(tag, "ul" | "ol" | "blockquote" | "dd");
                if indented { self.indent += 24.0; self.flush(); }
                for ch in node.children.borrow().iter() {
                    self.walk(ch, &st);
                }
                if indented { self.indent -= 24.0; }
                match tag {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.gap(st.size * 0.3),
                    "p" | "ul" | "ol" | "blockquote" | "pre" | "table" => self.gap(8.0),
                    "div" | "section" | "article" | "header" | "footer" | "nav" | "main"
                    | "aside" | "tr" | "form" | "figure" | "li" | "dl" | "dt" | "dd" => self.flush(),
                    _ => {}
                }
            }
            _ => {
                for ch in node.children.borrow().iter() {
                    self.walk(ch, st);
                }
            }
        }
    }
}
