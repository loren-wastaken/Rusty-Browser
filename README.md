# Rusty Browser

A tiny web browser written from scratch in Rust. Still pretty early, but it actually works.

![Rust](https://img.shields.io/badge/made_with-Rust-orange?logo=rust&logoColor=white)
![Status](https://img.shields.io/badge/status-in_development-yellow)
![License](https://img.shields.io/badge/License-Apache--2.0-blue)

Rusty Browser is basically my attempt at making a browser without relying on an existing browser engine. It fetches pages, parses HTML, lays out text and draws everything itself.

It's not trying to replace Firefox or anything, just a small project to learn how browsers work under the hood.

## Running it

You'll need Rust 1.75+ installed. Recent stable is recommended.

```bash
# build and open the welcome page
cargo run --release

# open a website
cargo run --release -- https://example.com

# headless mode, prints the laid-out page text
cargo run --release -- --dump https://example.com
```

Arimo is bundled, so you don't need to install any fonts yourself. The release binary is around 5.5 MB.

## Controls

| Key | Action |
|---|---|
| Up / Down | Scroll |
| PageUp / PageDown | Scroll faster |
| Home / End | Jump to top / bottom |
| Mouse wheel | Scroll |
| Left click | Follow links |
| Backspace | Go back |
| Esc | Quit |

Nothing too complicated for now. More navigation stuff will come later.

## Theme & fonts

You can customize the colors and fonts by copying the example config:

```bash
cp theme.example.conf ~/.config/rusty-browser/theme.conf
```

The `font` setting accepts font family names or file paths. For example:

```ini
font = Segoe UI, Inter, ...
```

Downloaded Google Fonts should work too, as long as you point to the right file.

If a character isn't available in your selected font (CJK, Arabic, etc.), Rusty Browser tries to find a fallback automatically through fontconfig (`fc-match`).

For debugging, you can dump a page screenshot:

```bash
cargo run --release -- --dump https://example.com --shot out.ppm
```

## How it works

The browser is split into a few smaller parts. Nothing too fancy, each file handles its own thing.

Inside `src/`:

| File | What it does |
|---|---|
| `net.rs` | Fetches URLs using ureq + rustls and resolves links |
| `theme.rs` | Handles colors and font configuration |
| `fonts.rs` | Font chain with per-character fallback |
| `layout.rs` | Turns the html5ever DOM into positioned words, including block flow and inline wrapping |
| `render.rs` | CPU glyph rasterizer using fontdue, draws into a pixel buffer |
| `main.rs` | Window, softbuffer presentation, input handling and navigation |

The general idea is to keep things relatively simple and build up the browser engine piece by piece.

## What's planned

There's still quite a bit missing. Current ideas / roadmap:

- [ ] URL bar editing (type a URL + Enter)
- [ ] CSS parsing with cssparser + selector cascade
- [ ] Box model and flexbox through taffy
- [ ] Image support (PNG / JPEG)
- [ ] Async networking and a loading indicator
- [ ] JavaScript support through boa_engine
- [ ] SIMD optimizations and other performance stuff

Some of these are probably gonna take a while.

## Licenses

The project license (doesen't apply to the fonts and other things that have their own license)

[Apache License 2.0](LICENSE)

---

The bundled font is **Arimo**, © 2026 The Arimo Project Authors, licensed under the SIL Open Font License 1.1.

See `fonts/OFL.txt` for the full license. Please keep that file when redistributing.

---

That's pretty much it. It's a small browser project, still a work in progress, and there's a lot left to build.
