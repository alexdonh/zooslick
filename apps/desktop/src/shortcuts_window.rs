//! Lists the shortcuts.

use gpui_kit::{
    component::{ActiveTheme, WindowExt, h_flex, kbd::Kbd, v_flex},
    prelude::*,
    *,
};

use crate::keymap::{SHORTCUTS, Shortcut};

pub fn show(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, |dialog, _, cx| {
        let groups = SHORTCUTS.iter().map(|(name, shortcuts)| {
            let rows = shortcuts.iter().map(|shortcut| row(shortcut, cx));
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().muted_foreground)
                        .child(*name),
                )
                .children(rows)
        });
        dialog.title("Keyboard shortcuts").w(px(460.)).child(
            v_flex()
                .id("shortcuts")
                .test_support()
                .gap_4()
                .children(groups),
        )
    });
}

fn row(shortcut: &Shortcut, cx: &App) -> impl IntoElement + use<> {
    let keys = |keys: &str| {
        let stroke = key_stroke(keys, cx);
        (Kbd::format(&stroke), Kbd::new(stroke))
    };
    let (first, last) = (shortcut.keys[0], shortcut.keys[shortcut.keys.len() - 1]);
    let (mut label, first_keys) = keys(first);
    let last_keys = (first != last).then(|| {
        let (text, last) = keys(last);
        label += &format!(" to {text}");
        last
    });
    h_flex()
        .id(shortcut.name)
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{}: {label}", shortcut.name))
        .h(px(28.))
        .gap_1()
        .child(div().flex_1().child(shortcut.name))
        .child(first_keys)
        .children(last_keys.map(|last| h_flex().gap_1().child("to").child(last)))
}

fn key_stroke(keys: &str, cx: &App) -> Keystroke {
    let binding = crate::key(keys, NoAction, None, cx);
    binding.keystrokes()[0].inner().clone()
}
