//! Settings of this device.

mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, open_workspace, start, wait};
use gpui_kit::{component::Theme, test::TestWindowExt, *};
use zoolip_desktop::settings::{Appearance, Density, Settings, SidebarColor};

#[gpui_kit::test]
fn changes_apply_at_once_and_stay(cx: &mut TestAppContext) {
    let core = start(cx);
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(900.)));
    let click = |cx: &mut TestAppContext, id: &'static str| {
        act(cx, window, |window, cx| window.click(id, cx));
    };
    let look = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let theme = Theme::global(cx);
            (theme.is_dark(), theme.sidebar)
        })
    };
    act(cx, window, |window, cx| window.press("secondary-,", cx));
    wait(cx, window, "settings", has("settings"));

    click(cx, "appearance-light");
    let (is_dark, standard) = look(cx);
    assert!(!is_dark);
    click(cx, "sidebar-forest");
    let (_, forest) = look(cx);
    assert_ne!(forest, standard);
    click(cx, "appearance-dark");
    assert_eq!(look(cx), (true, forest), "also in the other theme");
    click(cx, "density-compact");
    for id in [
        "enter-sends",
        "banners",
        "previews",
        "sounds",
        "keep-running",
    ] {
        click(cx, id);
    }
    if cfg!(target_os = "macos") {
        click(cx, "tray");
    }
    let wanted = Settings {
        appearance: Appearance::Dark,
        sidebar: SidebarColor::Forest,
        density: Density::Compact,
        enter_sends: false,
        banners: false,
        sounds: false,
        previews: false,
        keep_running: false,
        tray: cfg!(target_os = "macos"),
    };
    assert_eq!(cx.update(|cx| *cx.global::<Settings>()), wanted);
    // what the next start reads
    assert_eq!(Settings::load(&core), wanted);

    click(cx, "sidebar-standard");
    click(cx, "appearance-light");
    assert_eq!(look(cx), (false, standard));
    click(cx, "banners");
    assert!(Settings::load(&core).banners);
}
