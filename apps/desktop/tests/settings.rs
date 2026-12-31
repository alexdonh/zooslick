//! Settings of this device.

mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, open_workspace, start, wait};
use gpui_kit::{component::Theme, test::TestWindowExt, *};
use zooslick_desktop::settings::{Appearance, Density, Settings, SidebarColor};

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

#[gpui_kit::test]
fn live_server_settings_sync_and_reflect_in_ui(cx: &mut TestAppContext) {
    if !common::is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dave = runtime
        .block_on(core.login_password(
            common::SERVER.into(),
            "dave@zooslick.test".into(),
            common::PASSWORD.into(),
        ))
        .unwrap();

    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(900.)));
    cx.update(|cx| {
        zooslick_desktop::accounts::Accounts::global(cx)
            .update(cx, |all, cx| all.signed_in(&dave, cx))
    });
    wait(cx, window, "connected", |_, _| {
        core.account_settings(dave.id).is_ok()
    });
    let initial = core.account_settings(dave.id).unwrap();

    // Open Settings dialog (Cmd+,) and verify all 4 tabs appear.
    act(cx, window, |w, cx| w.press("secondary-,", cx));
    wait(cx, window, "profile tab", has("tab-settings-profile"));

    // 1. Profile tab: toggle 24-hour clock & change time zone.
    act(cx, window, |w, cx| w.click("tab-settings-profile", cx));
    wait(cx, window, "profile settings", has("settings-profile"));
    let target_24h = !initial.twenty_four_hour_time;
    act(cx, window, |w, cx| {
        w.click(if target_24h { "time-24h" } else { "time-12h" }, cx);
    });
    wait(cx, window, "24h synced", |_, _| {
        core.account_settings(dave.id)
            .is_ok_and(|s| s.twenty_four_hour_time == target_24h)
    });
    // Change time zone via searchable picker.
    act(cx, window, |w, cx| w.click("toggle-tz-picker", cx));
    wait(cx, window, "tz search", has("tz-search"));
    act(cx, window, |w, cx| {
        w.click("tz-search", cx);
        w.input("Tokyo", cx);
    });
    wait(cx, window, "Asia/Tokyo option", has("tz-Asia/Tokyo"));
    act(cx, window, |w, cx| w.click("tz-Asia/Tokyo", cx));
    wait(cx, window, "timezone updated on server", |_, _| {
        core.account_settings(dave.id)
            .is_ok_and(|s| s.timezone == "Asia/Tokyo")
    });

    // 2. Notifications tab: add/remove an alert word and toggle mobile push.
    act(cx, window, |w, cx| {
        w.click("tab-settings-notifications", cx)
    });
    wait(
        cx,
        window,
        "notifications tab",
        has("settings-notifications"),
    );
    act(cx, window, |w, cx| {
        w.click("alert-word-input", cx);
        w.input("p619uiword", cx);
    });
    act(cx, window, |w, cx| w.click("add-alert-word", cx));
    wait(cx, window, "alert word chip", has("alert-word-p619uiword"));
    act(cx, window, |w, cx| w.click("remove-alert-p619uiword", cx));
    wait(cx, window, "alert word removed", |w, _| {
        w.try_find("alert-word-p619uiword").is_none()
    });
    let target_push = !initial.notifications.push_offline;
    act(cx, window, |w, cx| {
        w.scroll(
            "settings-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-400.))),
            cx,
        );
    });
    act(cx, window, |w, cx| w.click("srv-push-offline", cx));
    wait(cx, window, "push setting synced", |_, _| {
        core.account_settings(dave.id)
            .is_ok_and(|s| s.notifications.push_offline == target_push)
    });

    // 3. Privacy tab: toggle read receipts & mute/unmute Bob.
    runtime
        .block_on(core.mute_person(dave.id, 9, true))
        .unwrap();
    act(cx, window, |w, cx| w.click("tab-settings-privacy", cx));
    wait(cx, window, "muted bob row", has(("muted-person", 9u64)));
    let target_rr = !initial.privacy.send_read_receipts;
    act(cx, window, |w, cx| w.click("srv-read-receipts", cx));
    wait(cx, window, "read receipts synced", |_, _| {
        core.account_settings(dave.id)
            .is_ok_and(|s| s.privacy.send_read_receipts == target_rr)
    });
    act(cx, window, |w, cx| w.click(("unmute-person", 9u64), cx));
    wait(cx, window, "bob unmuted", |w, _| {
        w.try_find(("muted-person", 9u64)).is_none()
    });

    // Restore Dave's original server settings.
    let _ = runtime.block_on(core.set_server_bool_setting(
        dave.id,
        zooslick_core::vm::ServerBoolSetting::TwentyFourHourTime,
        initial.twenty_four_hour_time,
    ));
    let _ = runtime.block_on(core.set_timezone(dave.id, initial.timezone));
    let _ = runtime.block_on(core.set_server_bool_setting(
        dave.id,
        zooslick_core::vm::ServerBoolSetting::PushOffline,
        initial.notifications.push_offline,
    ));
    let _ = runtime.block_on(core.set_server_bool_setting(
        dave.id,
        zooslick_core::vm::ServerBoolSetting::SendReadReceipts,
        initial.privacy.send_read_receipts,
    ));
}
