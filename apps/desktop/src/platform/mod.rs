//! What GPUI has no API for: the number on the app's icon, the tray, and clipboard HTML.

mod clipboard;
#[cfg(target_os = "macos")]
mod dock;
mod tray;

pub use clipboard::HTML_METADATA_PREFIX;
pub(crate) use clipboard::clipboard_html;

use gpui_kit::*;

use crate::{
    accounts::Accounts,
    settings::{Settings, can_choose_tray},
};

pub(crate) fn init(cx: &mut App) {
    tray::init(cx);
    let accounts = Accounts::global(cx);
    cx.observe(&accounts, |_, cx| show_unread(cx)).detach();
    cx.observe_global::<Settings>(apply).detach();
    apply(cx);
}

fn apply(cx: &mut App) {
    let settings = *cx.global::<Settings>();
    cx.set_quit_mode(match settings.keep_running {
        true => QuitMode::Explicit,
        false => QuitMode::LastWindowClosed,
    });
    // where there is no Dock, the tray is the way back to a closed window
    tray::set_visible(
        match can_choose_tray() {
            true => settings.tray,
            false => settings.keep_running,
        },
        cx,
    );
    show_unread(cx);
}

/// Mentions and direct messages of all accounts.
fn show_unread(cx: &mut App) {
    let accounts = Accounts::global(cx);
    let unread = accounts.read(cx).rows.iter().map(|row| row.badge).sum();
    #[cfg(target_os = "macos")]
    dock::set_badge(unread);
    tray::set_unread(unread, cx);
}
