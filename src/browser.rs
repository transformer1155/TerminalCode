//! Terminal browser: fetch a URL and render it in the terminal using
//! either text extraction or Chrome headless screenshot → half-block image.

use std::path::PathBuf;
use std::process::Command;

/// Browser page state.
#[derive(Debug, Clone)]
pub struct BrowserPage {
    pub url: String,
    /// Text-mode rendering (HTML stripped to plain text).
    pub text_lines: Vec<String>,
    /// Screenshot image path (for image-mode rendering).
    pub screenshot: Option<PathBuf>,
    pub status: BrowserStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserStatus {
    Loading,
    Loaded,
    Error(String),
}

/// Fetch a URL and extract readable text (strip HTML tags, collapse whitespace).
pub fn fetch_text(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args(["-s", "-L", "-m", "30", "--compressed", "-H", "User-Agent: Mozilla/5.0"])
        .arg(url)
        .output()
        .map_err(|e| format!("fetch failed: {e}"))?;

    if !output.status.success() {
        return Err(format!("HTTP {}", output.status));
    }

    let html = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(html_to_text(&html))
}

/// Strip HTML tags, decode entities, collapse whitespace into readable text.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 3);
    let mut in_tag = false;
    let mut in_script = false;
    let mut in_style = false;
    let chars: Vec<char> = html.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];

        // Detect <script> and <style> blocks.
        if !in_tag && c == '<' && i + 8 < chars.len() {
            let lower: String = chars[i..i + 8].iter().collect::<String>().to_lowercase();
            if lower.starts_with("<script") { in_script = true; in_tag = true; i += 1; continue; }
            if lower.starts_with("<style") { in_style = true; in_tag = true; i += 1; continue; }
        }
        if in_script || in_style {
            if c == '<' && i + 2 < chars.len() && chars[i+1] == '/' {
                let close: String = chars[i..i + 10].iter().collect::<String>().to_lowercase();
                if close.starts_with("</script") { in_script = false; in_tag = false; i += 9; continue; }
                if close.starts_with("</style") { in_style = false; in_tag = false; i += 8; continue; }
            }
            i += 1;
            continue;
        }

        if c == '<' {
            in_tag = true;
            i += 1;
            continue;
        }
        if c == '>' {
            in_tag = false;
            // Block-level tags → newline.
            i += 1;
            continue;
        }

        if in_tag {
            i += 1;
            continue;
        }

        // Decode common HTML entities.
        if c == '&' {
            let entity: String = chars[i..(i + 10).min(chars.len())].iter().collect();
            if entity.starts_with("&amp;") { out.push('&'); i += 5; continue; }
            if entity.starts_with("&lt;") { out.push('<'); i += 4; continue; }
            if entity.starts_with("&gt;") { out.push('>'); i += 4; continue; }
            if entity.starts_with("&quot;") { out.push('"'); i += 6; continue; }
            if entity.starts_with("&nbsp;") { out.push(' '); i += 6; continue; }
            if entity.starts_with("&#39;") { out.push('\''); i += 5; continue; }
        }

        // Collapse whitespace but keep line structure.
        if c == '\n' || c == '\r' {
            if !out.ends_with('\n') && !out.ends_with(' ') {
                out.push('\n');
            }
        } else if !c.is_whitespace() || !out.ends_with(' ') {
            out.push(c);
        }
        i += 1;
    }

    // Trim excessive blank lines.
    let mut result = String::new();
    let mut blank = 0;
    for line in out.lines() {
        if line.trim().is_empty() {
            blank += 1;
            if blank <= 2 {
                result.push('\n');
            }
        } else {
            blank = 0;
            result.push_str(line);
            result.push('\n');
        }
    }
    result
}

/// Take a Chrome headless screenshot of a URL and return the image path.
pub fn chrome_screenshot(url: &str, out_path: &PathBuf, width: u32, height: u32) -> Result<(), String> {
    let chrome = find_chrome().ok_or_else(|| "Chrome not found".to_string())?;
    let output = Command::new(chrome)
        .args([
            "--headless", "--disable-gpu", "--no-sandbox",
            "--hide-scrollbars", "--disable-extensions",
            &format!("--window-size={},{}", width, height),
            &format!("--screenshot={}", out_path.display()),
            url,
        ])
        .output()
        .map_err(|e| format!("Chrome headless failed: {e}"))?;

    if !output.status.success() {
        return Err("Chrome headless returned non-zero".to_string());
    }
    if !out_path.exists() {
        return Err("Screenshot not created".to_string());
    }
    Ok(())
}

/// Find Chrome/Chromium/Edge executable on Windows.
fn find_chrome() -> Option<String> {
    let paths = [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Chromium\Application\chrome.exe",
    ];
    for p in &paths {
        if std::path::Path::new(p).exists() {
            return Some(p.to_string());
        }
    }
    // Also check PATH.
    if let Ok(output) = Command::new("where").arg("chrome.exe").output() {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !path.is_empty() {
            return Some(path);
        }
    }
    None
}

/// Open a URL in the system browser (fallback).
pub fn open_in_system_browser(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("cmd")
            .args(["/c", "start", "", url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_strips_tags() {
        let html = "<html><body><h1>Hello</h1><p>World &amp; more</p><script>var x = 1;</script></body></html>";
        let text = html_to_text(html);
        assert!(text.contains("Hello"), "got: {text}");
        assert!(text.contains("World & more"), "got: {text}");
        assert!(!text.contains("<h1>"), "tags not stripped");
        assert!(!text.contains("var x"), "script not stripped");
    }

    #[test]
    fn html_to_text_handles_entities() {
        let text = html_to_text("<p>&quot;quoted&quot; &lt;tag&gt;</p>");
        assert!(text.contains("\"quoted\" <tag>"), "got: {text}");
    }

    #[test]
    fn find_chrome_returns_something_or_none() {
        // Just verify it doesn't panic.
        let _ = find_chrome();
    }
}