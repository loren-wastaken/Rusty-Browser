//! Rusty Browser - a tiny from-scratch browser. Linux first.

mod css;
mod fonts;
mod layout;
mod net;
mod render;
mod style;
mod theme;

use fonts::Fonts;
use layout::{Doc, Item, Page};
use theme::Theme;
use softbuffer::GraphicsContext;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Event, MouseButton, MouseScrollDelta, VirtualKeyCode, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop};
use winit::window::{Window, WindowBuilder};

struct Tab {
    url: String,
    history: Vec<String>,
    doc: Doc,
    page: Page,
    scroll: f32,
}

fn error_page(url: &str, err: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;");
    format!("<h1>Could not load page</h1><p>{}</p><p>{}</p>", esc(url), esc(err))
}

fn load(url: &str, fonts: &Fonts, theme: &Theme, width: f32) -> (Doc, Page) {
    let html = net::fetch(url).unwrap_or_else(|e| error_page(url, &e));
    let doc = layout::load_doc(&html, url, theme);
    let page = layout::layout(&doc, fonts, theme, width);
    (doc, page)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let headless = args.iter().any(|a| a == "--dump");
    let start = args.iter().find(|a| !a.starts_with("--")).cloned().unwrap_or_else(|| "about:home".into());
    let theme = Theme::load();
    let fonts = Fonts::load(&theme).unwrap_or_else(|e| { eprintln!("rusty: {e}"); std::process::exit(1) });

    if headless {
        // Debug mode: print the laid-out text, no window needed.
        let (_, page) = load(&start, &fonts, &theme, 900.0);
        println!("title: {}", page.title);
        println!("fonts: {:?}", fonts.names);
        let mut last = f32::MIN;
        let mut words = 0;
        for it in &page.items {
            if let Item::Word { text, y, .. } = it {
                if (y - last).abs() > 0.5 { println!(); last = *y; }
                print!("{} ", text);
                words += 1;
            }
        }
        println!("\n\n{} words, {} items, page height {:.0}px, {} fallback fonts loaded", words, page.items.len(), page.height, fonts.fallback_count());
        if let Some(out) = args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1)) {
            save_ppm(out, &fonts, &theme, &page, &start);
        }
        return;
    }

    let event_loop = EventLoop::new();
    let window: Window = WindowBuilder::new()
        .with_title("Rusty Browser")
        .with_inner_size(LogicalSize::new(1000.0, 720.0))
        .build(&event_loop)
        .expect("cannot create window");
    let mut gc = unsafe { GraphicsContext::new(&window, &window) }.expect("cannot create surface");

    let size = window.inner_size();
    let (doc, page) = load(&start, &fonts, &theme, size.width as f32);
    window.set_title(&title_for(&page));
    let mut tab = Tab { url: start.clone(), history: vec![], doc, page, scroll: 0.0 };
    let mut painter = render::Painter::default();
    let mut mouse = (0.0f32, 0.0f32);
    let (mut w, mut h) = (size.width as usize, size.height as usize);
    let mut buf = vec![0u32; w * h];

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let view_h = |h: usize| (h.saturating_sub(render::BAR_H)) as f32;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *flow = ControlFlow::Exit,
                WindowEvent::Resized(s) => {
                    if s.width == 0 || s.height == 0 { return; }
                    w = s.width as usize;
                    h = s.height as usize;
                    buf.resize(w * h, 0);
                    tab.page = layout::layout(&tab.doc, &fonts, &theme, w as f32);
                    window.request_redraw();
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let dy = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y * 48.0,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32,
                    };
                    tab.scroll -= dy;
                    clamp(&mut tab, view_h(h));
                    window.request_redraw();
                }
                WindowEvent::CursorMoved { position, .. } => mouse = (position.x as f32, position.y as f32),
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                    if mouse.1 >= render::BAR_H as f32 {
                        let cy = mouse.1 - render::BAR_H as f32 + tab.scroll;
                        let hit = tab.page.links.iter().find(|l| {
                            mouse.0 >= l.x && mouse.0 <= l.x + l.w && cy >= l.y - l.size && cy <= l.y + l.size * 0.35
                        }).map(|l| l.url.to_string());
                        if let Some(link) = hit {
                            navigate(&mut tab, &fonts, &theme, w as f32, link, true);
                            window.set_title(&title_for(&tab.page));
                            window.request_redraw();
                        }
                    }
                }
                WindowEvent::KeyboardInput { input, .. } if input.state == ElementState::Pressed => {
                    let vh = view_h(h);
                    match input.virtual_keycode {
                        Some(VirtualKeyCode::Down) => tab.scroll += 48.0,
                        Some(VirtualKeyCode::Up) => tab.scroll -= 48.0,
                        Some(VirtualKeyCode::PageDown) | Some(VirtualKeyCode::Space) => tab.scroll += vh * 0.9,
                        Some(VirtualKeyCode::PageUp) => tab.scroll -= vh * 0.9,
                        Some(VirtualKeyCode::Home) => tab.scroll = 0.0,
                        Some(VirtualKeyCode::End) => tab.scroll = f32::MAX,
                        Some(VirtualKeyCode::Back) => {
                            if let Some(prev) = tab.history.pop() {
                                navigate(&mut tab, &fonts, &theme, w as f32, prev, false);
                                window.set_title(&title_for(&tab.page));
                            }
                        }
                        Some(VirtualKeyCode::Escape) => *flow = ControlFlow::Exit,
                        _ => return,
                    }
                    clamp(&mut tab, vh);
                    window.request_redraw();
                }
                _ => {}
            },
            Event::RedrawRequested(_) => {
                painter.draw(&mut buf, w, h, &fonts, &theme, &tab.page, tab.scroll, &tab.url);
                gc.set_buffer(&buf, w as u16, h as u16);
            }
            _ => {}
        }
    });
}

fn title_for(p: &Page) -> String {
    if p.title.is_empty() { "Rusty Browser".into() } else { format!("{} - Rusty Browser", p.title) }
}

fn clamp(tab: &mut Tab, view_h: f32) {
    let max = (tab.page.height - view_h).max(0.0);
    tab.scroll = tab.scroll.clamp(0.0, max);
}

fn navigate(tab: &mut Tab, fonts: &Fonts, theme: &Theme, width: f32, url: String, push: bool) {
    if push { tab.history.push(tab.url.clone()); }
    let (doc, page) = load(&url, fonts, theme, width);
    tab.url = url;
    tab.doc = doc;
    tab.page = page;
    tab.scroll = 0.0;
}

/// Debug helper: render the page to a PPM image (used with `--dump --shot out.ppm`).
fn save_ppm(path: &str, fonts: &Fonts, theme: &Theme, page: &Page, url: &str) {
    let (w, h) = (900usize, 600usize);
    let mut buf = vec![0u32; w * h];
    render::Painter::default().draw(&mut buf, w, h, fonts, theme, page, 0.0, url);
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    for px in buf { out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, px as u8]); }
    std::fs::write(path, out).expect("cannot write screenshot");
}