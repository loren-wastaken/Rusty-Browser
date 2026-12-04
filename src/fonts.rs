//! Font chain with per-character fallback.
//!
//! Each character is drawn with the first font in the chain that has a glyph
//! for it. If none does (CJK, Arabic, ...), we ask fontconfig for a font that
//! covers that exact character, load it lazily, and remember it.

use crate::theme::Theme;
use fontdue::{Font, FontSettings};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

const STATIC_REGULAR: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
];
const STATIC_BOLD: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/noto/NotoSans-Bold.ttf",
];
const MAX_FC_SPAWNS: u32 = 24;

// Arimo (c) The Arimo Project Authors, SIL Open Font License 1.1 - see fonts/OFL.txt
const ARIMO_REGULAR: &[u8] = include_bytes!("../fonts/Arimo-Regular.ttf");
const ARIMO_BOLD: &[u8] = include_bytes!("../fonts/Arimo-Bold.ttf");

/// The font bundled inside the binary, selectable as `font = Arimo`.
fn embedded(name: &str, bold: bool) -> Option<Font> {
    if !name.trim().eq_ignore_ascii_case("arimo") { return None; }
    Font::from_bytes(if bold { ARIMO_BOLD } else { ARIMO_REGULAR }, FontSettings::default()).ok()
}

pub struct Fonts {
    regular: Vec<Rc<Font>>,
    bold: Vec<Rc<Font>>,
    extra: RefCell<Vec<Rc<Font>>>,
    extra_keys: RefCell<HashSet<String>>,
    cache: RefCell<HashMap<(char, bool), Rc<Font>>>,
    spawns: Cell<u32>,
    pub names: Vec<String>,
}

fn load_font(path: &Path, index: u32) -> Option<Font> {
    let bytes = std::fs::read(path).ok()?;
    let settings = FontSettings { collection_index: index, ..FontSettings::default() };
    Font::from_bytes(bytes, settings).ok()
}

fn fc_match(query: &str, want_family: Option<&str>) -> Option<(PathBuf, u32)> {
    let out = Command::new("fc-match")
        .args(["-f", "%{family}\n%{file}\n%{index}", query])
        .output().ok()?;
    if !out.status.success() { return None; }
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    let mut l = s.lines();
    let (fam, file, idx) = (l.next()?, l.next()?, l.next().unwrap_or("0"));
    if let Some(want) = want_family {
        let want = want.to_lowercase();
        if !fam.to_lowercase().split(',').any(|f| f.trim() == want) { return None; }
    }
    let idx = idx.trim().parse::<u32>().unwrap_or(0) & 0xffff;
    Some((PathBuf::from(file), idx))
}

/// Every installed font that covers `c`, best-looking first (regular sans before bold/mono/serif...).
fn fc_list_covering(c: char) -> Vec<(PathBuf, u32)> {
    let Ok(out) = Command::new("fc-list")
        .args([&format!(":charset={:x}", c as u32), "-f", "%{file}|%{index}|%{style}\n"])
        .output() else { return vec![] };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut v: Vec<(i32, PathBuf, u32)> = text.lines().filter_map(|l| {
        let mut it = l.splitn(3, '|');
        let (file, idx, style) = (it.next()?, it.next()?, it.next().unwrap_or(""));
        let key = format!("{} {}", file, style).to_lowercase();
        let mut score = 0;
        for bad in ["mono", "serif", "bold", "italic", "oblique", "light", "thin", "black", "medium", "condensed"] {
            if key.contains(bad) && !(bad == "serif" && key.contains("sans")) { score += 1; }
        }
        if style.to_lowercase().contains("regular") { score -= 1; }
        Some((score, PathBuf::from(file), idx.trim().parse::<u32>().unwrap_or(0) & 0xffff))
    }).collect();
    v.sort_by_key(|(s, _, _)| *s);
    v.into_iter().map(|(_, p, i)| (p, i)).collect()
}

fn expand(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(h) = std::env::var_os("HOME") { return PathBuf::from(h).join(rest); }
    }
    PathBuf::from(p)
}

fn looks_like_path(s: &str) -> bool {
    s.contains('/') || s.starts_with('~') || [".ttf", ".otf", ".ttc"].iter().any(|e| s.to_lowercase().ends_with(e))
}

/// Guess the bold sibling of a regular font file (Inter-Regular.ttf -> Inter-Bold.ttf).
fn bold_sibling(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().to_string();
    let mut tries = vec![];
    if s.contains("Regular") { tries.push(s.replace("Regular", "Bold")); }
    if let Some(dot) = s.rfind('.') { tries.push(format!("{}-Bold{}", &s[..dot], &s[dot..])); tries.push(format!("{}Bold{}", &s[..dot], &s[dot..])); }
    tries.into_iter().map(PathBuf::from).find(|t| t.exists()).unwrap_or_else(|| p.to_path_buf())
}

fn resolve(name: &str, bold: bool, derive_path_bold: bool) -> Option<(PathBuf, u32)> {
    let n = name.trim();
    if n.is_empty() { return None; }
    if looks_like_path(n) {
        let p = expand(n);
        if !p.exists() { eprintln!("rusty: font file not found: {n}"); return None; }
        return Some((if bold && derive_path_bold { bold_sibling(&p) } else { p }, 0));
    }
    let q = if bold { format!("{n}:bold") } else { n.to_string() };
    fc_match(&q, Some(n))
}

impl Fonts {
    pub fn load(theme: &Theme) -> Result<Fonts, String> {
        let (mut regular, mut bold, mut names) = (vec![], vec![], vec![]);
        for n in &theme.fonts {
            if let Some(f) = embedded(n, false) { regular.push(Rc::new(f)); names.push(n.clone()); continue; }
            if let Some((p, i)) = resolve(n, false, true) {
                if let Some(f) = load_font(&p, i) { regular.push(Rc::new(f)); names.push(n.clone()); }
            }
        }
        let (src, derive) = if theme.bold_fonts.is_empty() { (&theme.fonts, true) } else { (&theme.bold_fonts, false) };
        for n in src {
            if let Some(f) = embedded(n, true) { bold.push(Rc::new(f)); continue; }
            if let Some((p, i)) = resolve(n, true, derive) {
                if let Some(f) = load_font(&p, i) { bold.push(Rc::new(f)); }
            }
        }
        // last-resort system fonts
        if let Some(f) = STATIC_REGULAR.iter().find_map(|p| load_font(Path::new(p), 0)) { regular.push(Rc::new(f)); }
        if let Some(f) = STATIC_BOLD.iter().find_map(|p| load_font(Path::new(p), 0)) { bold.push(Rc::new(f)); }
        if regular.is_empty() {
            return Err("no usable font found - install fonts-dejavu-core or set `font =` in theme.conf".into());
        }
        if bold.is_empty() { bold = regular.clone(); }
        Ok(Fonts {
            regular, bold, names,
            extra: RefCell::new(vec![]), extra_keys: RefCell::new(HashSet::new()),
            cache: RefCell::new(HashMap::new()), spawns: Cell::new(0),
        })
    }

    /// The font that should draw `c`.
    pub fn pick(&self, c: char, bold: bool) -> Rc<Font> {
        if let Some(f) = self.cache.borrow().get(&(c, bold)) { return f.clone(); }
        let chain = if bold { &self.bold } else { &self.regular };
        let has = |f: &&Rc<Font>| f.lookup_glyph_index(c) != 0;
        let mut found = chain.iter().find(has).cloned();
        if found.is_none() { found = self.extra.borrow().iter().find(has).cloned(); }
        if found.is_none() && !c.is_control() && !c.is_whitespace() { found = self.discover(c); }
        let f = found.unwrap_or_else(|| chain[0].clone());
        self.cache.borrow_mut().insert((c, bold), f.clone());
        f
    }

    /// Ask fontconfig for fonts that cover `c` and load the first one that really has it.
    fn discover(&self, c: char) -> Option<Rc<Font>> {
        if self.spawns.get() >= MAX_FC_SPAWNS { return None; }
        self.spawns.set(self.spawns.get() + 1);
        let mut candidates: Vec<(PathBuf, u32)> = vec![];
        // fc-match gives fontconfig's preferred pick (respects the user's language settings)...
        if let Some(m) = fc_match(&format!("sans-serif:charset={:x}", c as u32), None) { candidates.push(m); }
        // ...but it can return a font that lacks the glyph or one we already tried,
        // so also take every font that really covers it.
        candidates.extend(fc_list_covering(c));
        for (path, idx) in candidates.into_iter().take(10) {
            let key = format!("{}#{}", path.display(), idx);
            if !self.extra_keys.borrow_mut().insert(key) { continue; }
            let Some(font) = load_font(&path, idx) else { continue };
            let font = Rc::new(font);
            self.extra.borrow_mut().push(font.clone());
            if font.lookup_glyph_index(c) != 0 { return Some(font); }
        }
        None
    }

    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        text.chars().map(|c| self.pick(c, bold).metrics(c, size).advance_width).sum()
    }

    pub fn fallback_count(&self) -> usize { self.extra.borrow().len() }
}