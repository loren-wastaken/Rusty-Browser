# Rusty Browser

A tiny web browser written from scratch in Rust (X11 + Wayland).

![Rust](https://img.shields.io/badge/made_with-Rust-orange?logo=rust&logoColor=white)
![Status](https://img.shields.io/badge/status-in_development-yellow)
![License](https://img.shields.io/badge/License-Apache--2.0-blue)

## Build & run
    cargo run --release                       # welcome page
    cargo run --release -- https://example.com
    cargo run --release -- --dump <url>       # headless: print laid-out text

Needs Rust 1.75+ (recent stable recommended). Arimo is built in, so no system
fonts are required. Release binary is ~5.5 MB.

## Keys
Up/Down/PageUp/PageDown/Home/End/mouse wheel scroll, click links, Backspace = back, Esc = quit.

## Theme & fonts
Copy `theme.example.conf` to `~/.config/rusty-browser/theme.conf`.
`font = Segoe UI, Inter, ...` takes family names or file paths (e.g. a downloaded
Google Font). Characters missing from your fonts (CJK, Arabic...) are looked up
automatically through fontconfig (`fc-match`). Debug: `--dump <url> --shot out.ppm`.

## Licenses
Bundled font: Arimo, (c) 2026 The Arimo Project Authors, SIL Open Font License 1.1
(`fonts/OFL.txt`). Keep that file when redistributing.

## Architecture (src/)
- net.rs     fetch URL (ureq + rustls), resolve links
- theme.rs   colors + font list, loaded from theme.conf
- fonts.rs   font chain with per-character fallback
- css.rs     CSS parser, selectors (combinators, attributes, :not, :first-child...), colors
- style.rs   cascade: specificity, inheritance, !important, var(), shorthands, UA stylesheet
- layout.rs  loads HTML + <style>/<link> sheets; box layout (margin collapsing, wrapping, text-align, lists, tables)
- render.rs  CPU glyph rasterizer (fontdue) into a pixel buffer, toolbar
- main.rs    winit window, softbuffer presentation, input, navigation

## CSS support (v0.2)
Supported: type/class/id/attribute selectors, descendant/child/sibling combinators, specificity,
inheritance, !important, inline style="", var(), @media (min/max-width), colors (named/hex/rgb/hsl),
display, margin/padding/border, width/max-width/min-width/height, box-sizing, background(-color),
color, font-size/weight/shorthand, line-height, text-align/decoration/transform, white-space,
list-style, presentational attrs (bgcolor, align, width, <font color>, <center>).
Not yet: float, position, images/background images, real table layout (rows split equally),
italic, font-family, pseudo-elements, :hover, calc(), flex/grid (rows are approximated).

## Roadmap
1. URL bar editing (type + Enter)      4. Images (PNG/JPEG decoders)
2. Async networking + loading state    5. float / basic flexbox, real table columns
3. Italic + monospace fonts            6. JavaScript (boa_engine), SIMD hot paths
