//! Software painter: rasterizes glyphs into a 0x00RRGGBB pixel buffer.

use crate::fonts::Fonts;
use crate::layout::{Item, Page};
use crate::theme::Theme;
use fontdue::Metrics;
use std::collections::HashMap;

pub const BAR_H: usize = 34;

#[derive(Default)]
pub struct Painter {
    cache: HashMap<(char, u32, bool), (Metrics, Vec<u8>)>,
}

fn blend(dst: u32, src: u32, a: u32) -> u32 {
    let mix = |d: u32, s: u32| (s * a + d * (255 - a)) / 255;
    let r = mix((dst >> 16) & 255, (src >> 16) & 255);
    let g = mix((dst >> 8) & 255, (src >> 8) & 255);
    let b = mix(dst & 255, src & 255);
    (r << 16) | (g << 8) | b
}

pub struct Surface<'a> {
    pub buf: &'a mut [u32],
    pub w: usize,
    pub h: usize,
}

impl<'a> Surface<'a> {
    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        for yy in y.max(0)..(y + h).min(self.h as i32) {
            for xx in x.max(0)..(x + w).min(self.w as i32) {
                self.buf[yy as usize * self.w + xx as usize] = color;
            }
        }
    }
}

impl Painter {
    pub fn text(&mut self, s: &mut Surface, fonts: &Fonts, text: &str, x: f32, baseline: f32, size: f32, bold: bool, color: u32) {
        let mut pen = x;
        for c in text.chars() {
            let key = (c, (size * 4.0) as u32, bold);
            let (m, bitmap) = self.cache.entry(key).or_insert_with(|| fonts.pick(c, bold).rasterize(c, size));
            let gx = pen as i32 + m.xmin;
            let gy = baseline as i32 - m.ymin - m.height as i32;
            for row in 0..m.height {
                let py = gy + row as i32;
                if py < 0 || py >= s.h as i32 { continue; }
                for col in 0..m.width {
                    let px = gx + col as i32;
                    if px < 0 || px >= s.w as i32 { continue; }
                    let a = bitmap[row * m.width + col] as u32;
                    if a == 0 { continue; }
                    let i = py as usize * s.w + px as usize;
                    s.buf[i] = blend(s.buf[i], color, a);
                }
            }
            pen += m.advance_width;
        }
    }

    pub fn draw(&mut self, buf: &mut [u32], w: usize, h: usize, fonts: &Fonts, theme: &Theme, page: &Page, scroll: f32, url: &str) {
        let mut s = Surface { buf, w, h };
        s.fill_rect(0, 0, w as i32, h as i32, page.bg.unwrap_or(theme.bg));
        let top = BAR_H as f32;
        for item in &page.items {
            match item {
                Item::Rect { x, y, w: rw, h: rh, color } => {
                    let ry = y - scroll + top;
                    if ry > h as f32 || ry + rh < top { continue; }
                    s.fill_rect(x.round() as i32, ry.round() as i32, rw.round().max(0.0) as i32, rh.round().max(0.0) as i32, *color);
                }
                Item::Word { text, x, y, w: ww, size, bold, color, underline, gap } => {
                    let by = y - scroll + top;
                    if by < top - size * 2.0 || by > h as f32 + size { continue; }
                    self.text(&mut s, fonts, text, *x, by, *size, *bold, *color);
                    if *underline { s.fill_rect((x - gap) as i32, by as i32 + 2, (ww + gap).ceil() as i32, 1, *color); }
                }
            }
        }
        // toolbar drawn last so content scrolls underneath it
        s.fill_rect(0, 0, w as i32, BAR_H as i32, theme.bar);
        s.fill_rect(0, BAR_H as i32 - 1, w as i32, 1, theme.bar_border);
        s.fill_rect(8, 6, w as i32 - 16, BAR_H as i32 - 13, theme.url_box);
        self.text(&mut s, fonts, url, 14.0, 22.0, 14.0, false, theme.url_text);
    }
}