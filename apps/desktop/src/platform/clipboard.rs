//! Reads HTML from the system clipboard when the plain text matches what GPUI read.

use gpui_kit::{ClipboardEntry, ClipboardItem};

/// Prefix for HTML carried in `ClipboardItem` metadata by tests.
pub const HTML_METADATA_PREFIX: &str = "zooslack-html:";

/// Returns the HTML representation of `item`, if the clipboard holds one alongside its text.
pub(crate) fn clipboard_html(item: &ClipboardItem) -> Option<String> {
    for entry in item.entries() {
        if let ClipboardEntry::String(string) = entry
            && let Some(html) = string
                .metadata
                .as_deref()
                .and_then(|meta| meta.strip_prefix(HTML_METADATA_PREFIX))
        {
            return Some(html.to_owned());
        }
    }
    let plain = item.text()?;
    platform_html(&plain)
}

#[cfg(target_os = "macos")]
fn platform_html(plain: &str) -> Option<String> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::NSString;

    // tests run on worker threads and use GPUI's in-memory clipboard
    MainThreadMarker::new()?;
    let pasteboard = NSPasteboard::generalPasteboard();
    let plain_type = NSString::from_str("public.utf8-plain-text");
    let current = pasteboard.stringForType(&plain_type)?;
    if current.to_string() != plain {
        return None;
    }
    let html_type = NSString::from_str("public.html");
    pasteboard.stringForType(&html_type).map(|s| s.to_string())
}

#[cfg(target_os = "linux")]
fn platform_html(plain: &str) -> Option<String> {
    use std::process::Command;

    let read = |program: &str, args: &[&str]| -> Option<String> {
        let out = Command::new(program).args(args).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8(out.stdout).ok())
            .flatten()
    };
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let current = read("wl-paste", &["--no-newline"])?;
        if current != plain {
            return None;
        }
        return read("wl-paste", &["--no-newline", "--type", "text/html"]);
    }
    let current = read("xclip", &["-o", "-selection", "clipboard"])?;
    if current != plain {
        return None;
    }
    read(
        "xclip",
        &["-o", "-selection", "clipboard", "-t", "text/html"],
    )
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn platform_html(_plain: &str) -> Option<String> {
    // ponytail: Windows HTML clipboard needs Win32 FFI (unsafe) or a new crate; revisit in P6.11
    None
}
