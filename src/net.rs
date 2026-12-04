//! Networking: fetch a URL and return its body as text.

use std::time::Duration;

pub const HOME_HTML: &str = r#"<html><head><title>Rusty Browser</title></head><body>
<h1>Rusty Browser</h1>
<p>Welcome! This is a tiny browser written from scratch in Rust.</p>
<h2>Try it</h2>
<ul>
<li><a href="https://example.com/">example.com</a></li>
<li><a href="https://info.cern.ch/">info.cern.ch - the first website</a></li>
<li><a href="https://www.rust-lang.org/">rust-lang.org</a></li>
</ul>
<h2>Keys</h2>
<p>Up / Down / PageUp / PageDown / Home / End / mouse wheel: scroll.
Backspace: go back. Click links to navigate.</p>
</body></html>"#;

pub fn fetch(url: &str) -> Result<String, String> {
    if url == "about:home" {
        return Ok(HOME_HTML.to_string());
    }
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::read_to_string(path).map_err(|e| e.to_string());
    }
    let resp = ureq::get(url)
        .set("User-Agent", "RustyBrowser/0.1")
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| e.to_string())?;
    resp.into_string().map_err(|e| e.to_string())
}

pub fn resolve(base: &str, href: &str) -> Option<String> {
    if base == "about:home" {
        return url::Url::parse(href).ok().map(|u| u.to_string());
    }
    url::Url::parse(base).ok()?.join(href).ok().map(|u| u.to_string())
}
