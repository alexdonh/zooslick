mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{open_workspace, start};
use gpui_kit::{component::Theme, *};
use zooslick_desktop::theme;

#[gpui_kit::test]
fn a_window_remembers_its_size(cx: &mut TestAppContext) {
    let core = start(cx);
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(910.), px(610.)));
    cx.run_until_parked();
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let saved = core.setting("window").unwrap().unwrap();
    assert!(saved.contains("910.0,610.0"), "{saved}");
}

/// WCAG relative luminance
fn luminance(color: Hsla) -> f32 {
    let c = color.to_rgb();
    let [r, g, b] = [c.r, c.g, c.b].map(|v| match v {
        v if v <= 0.04045 => v / 12.92,
        v => ((v + 0.055) / 1.055).powf(2.4),
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[gpui_kit::test]
fn text_is_readable_on_every_background(cx: &mut TestAppContext) {
    start(cx);
    for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
        cx.update(|cx| {
            Theme::change(appearance, None, cx);
            let t = Theme::global(cx);
            for (name, text, background) in [
                ("text", t.foreground, t.background),
                ("text on hover", t.foreground, t.accent),
                ("muted text", t.muted_foreground, t.background),
                ("muted text on muted", t.muted_foreground, t.muted),
                ("link", t.link, t.background),
                ("mention", t.foreground, theme::mention(cx)),
                ("primary button", t.primary_foreground, t.primary),
                ("sidebar", t.sidebar_foreground, t.sidebar),
                (
                    "sidebar hover",
                    t.sidebar_accent_foreground,
                    t.sidebar_accent,
                ),
                (
                    "sidebar selected",
                    t.sidebar_primary_foreground,
                    t.sidebar_primary,
                ),
                ("badge", white(), theme::badge()),
            ] {
                let (a, b) = (luminance(text), luminance(background));
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contrast >= 4.5, "{name} in {appearance:?}: {contrast}");
            }
        });
    }
}
