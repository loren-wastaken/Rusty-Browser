//! UI theme: fonts + colors. Defaults can be overridden in
//! ~/.config/rusty-browser/theme.conf  (see theme.example.conf).

use std::path::PathBuf;

#[derive(Clone)]
pub struct Theme {
    /// Font families ("Arimo" is built in; others resolved through fontconfig) or file paths, in priority order.
    pub fonts: Vec<String>,
    /// Optional explicit bold fonts; if empty, bold is derived from `fonts`.
    pub bold_fonts: Vec<String>,
    pub font_size: f32,
    pub bg: u32,
    pub text: u32,
    pub link: u32,
    pub bar: u32,
    pub bar_border: u32,
    pub url_box: u32,
    pub url_text: u32,
}

impl Default for Theme {
    fn default() -> Theme {
        Theme {
            fonts: ["Arimo", "Noto Sans", "DejaVu Sans"]
                .iter().map(|s| s.to_string()).collect(),
            bold_fonts: vec![],
            font_size: 16.0,
            bg: 0xffffff,
            text: 0x1f1f1f,
            link: 0x0b5cd5,
            bar: 0xf3f3f3,
            bar_border: 0xd0d0d0,
            url_box: 0xffffff,
            url_text: 0x333333,
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("rusty-browser").join("theme.conf"))
}

fn color(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().trim_start_matches('#'), 16).ok().filter(|v| *v <= 0xffffff)
}

fn list(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

impl Theme {
    pub fn load() -> Theme {
        let mut t = Theme::default();
        let Some(path) = config_path() else { return t };
        let Ok(text) = std::fs::read_to_string(&path) else { return t };
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') { continue; }
            let Some((k, v)) = line.split_once('=') else {
                eprintln!("theme.conf:{}: expected key = value", n + 1);
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "font" => t.fonts = list(v),
                "bold_font" => t.bold_fonts = list(v),
                "font_size" => if let Ok(s) = v.parse::<f32>() { t.font_size = s.clamp(8.0, 48.0) },
                "bg" => if let Some(c) = color(v) { t.bg = c },
                "text" => if let Some(c) = color(v) { t.text = c },
                "link" => if let Some(c) = color(v) { t.link = c },
                "bar" => if let Some(c) = color(v) { t.bar = c },
                "bar_border" => if let Some(c) = color(v) { t.bar_border = c },
                "url_box" => if let Some(c) = color(v) { t.url_box = c },
                "url_text" => if let Some(c) = color(v) { t.url_text = c },
                _ => eprintln!("theme.conf:{}: unknown key '{}'", n + 1, k),
            }
        }
        t
    }
}