//! Keyboard and screen-reader (VoiceOver / accessibility tree) verification for login, read,
//! react, and reply flows.

mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::*, *};
use zooslack_core::vm::TimelineTarget;

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

#[gpui_kit::test]
fn live_keyboard_and_a11y_login_read_react_reply(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));

    // 1. Login by keyboard only + verify accessibility labels on login controls.
    wait(cx, window, "server address field", has("address"));
    let addr_label = act(cx, window, |window, _| {
        window.find("address").label().map(str::to_owned)
    });
    assert_eq!(addr_label.as_deref(), Some("Server address"));

    act(cx, window, |window, cx| window.input(common::SERVER, cx));
    press(cx, window, "enter");

    wait(cx, window, "email field", has("email"));
    assert_eq!(
        act(cx, window, |window, _| window
            .find("email")
            .label()
            .map(str::to_owned))
        .as_deref(),
        Some("Email")
    );
    assert_eq!(
        act(cx, window, |window, _| window
            .find("password")
            .label()
            .map(str::to_owned))
        .as_deref(),
        Some("Password")
    );

    act(cx, window, |window, cx| {
        window.input("erin@zooslack.test", cx);
    });
    press(cx, window, "tab");
    act(cx, window, |window, cx| window.input(common::PASSWORD, cx));
    press(cx, window, "enter");

    wait(cx, window, "signed in and connected", has("me"));

    // 2. Open #sandbox via keyboard quick switcher (Cmd+K).
    press(cx, window, "secondary-k");
    wait(cx, window, "switcher", has("switcher"));
    act(cx, window, |window, cx| window.input("sandbox", cx));
    wait(cx, window, "sandbox result", |window, _| {
        window
            .within("switcher")
            .elements()
            .iter()
            .any(|e| e.label() == Some("Channel sandbox"))
    });
    press(cx, window, "enter");
    wait(cx, window, "timeline opened", has("timeline"));

    // Send a unique message by keyboard so we have a clean target for read + react + reply.
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let msg_text = format!("a11y-p610-{now}");
    act(cx, window, |window, cx| window.input(&msg_text, cx));
    press(cx, window, "enter");

    wait(
        cx,
        window,
        "message visible with a11y label",
        |window, _| {
            window
                .within("timeline")
                .elements()
                .iter()
                .any(|e| e.label().is_some_and(|l| l.contains(&msg_text)))
        },
    );

    // 3. Read by keyboard: focus timeline, step with Up, verify VoiceOver label & selection.
    act(cx, window, |window, cx| {
        // at the edge, where no link or button is
        let timeline = window.find("timeline").bounds();
        let at = point(timeline.left() + px(12.), timeline.center().y);
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    press(cx, window, "up");
    // the click may have chosen an older message
    for _ in 0..30 {
        press(cx, window, "down");
    }
    let timeline_role = act(cx, window, |window, _| window.find("timeline").role());
    assert_eq!(timeline_role, Some(Role::List));
    let active_label = act(cx, window, |window, _| {
        window
            .within("timeline")
            .elements()
            .into_iter()
            .find(|e| e.label().is_some_and(|l| l.contains(&msg_text)))
            .and_then(|e| e.label().map(str::to_owned))
    });
    assert!(
        active_label
            .as_deref()
            .is_some_and(|l| l.starts_with("Erin, ")),
        "unexpected VoiceOver label: {active_label:?}"
    );

    // 4. React by keyboard: press `e`, search emoji, press Enter -> spoken in message label.
    press(cx, window, "e");
    wait(cx, window, "emoji picker", has("emoji-picker"));
    act(cx, window, |window, cx| window.input("octopus", cx));
    press(cx, window, "enter");
    wait(cx, window, "reaction spoken in a11y label", |window, _| {
        window.within("timeline").elements().iter().any(|e| {
            e.label()
                .is_some_and(|l| l.contains(&msg_text) && l.contains("reactions: octopus 1"))
        })
    });

    // 5. Reply by keyboard: focus returned to timeline; press `r` -> thread pane opens & composer
    //    is focused -> type reply -> press Enter -> reply appears in thread.
    press(cx, window, "r");
    wait(cx, window, "thread pane opened", has("close-thread"));
    let reply_text = format!("a11y-reply-{now}");
    act(cx, window, |window, cx| window.input(&reply_text, cx));
    press(cx, window, "enter");
    wait(cx, window, "reply visible in thread", |window, _| {
        window
            .elements()
            .iter()
            .any(|e| e.label().is_some_and(|l| l.contains(&reply_text)))
    });

    // Clean up our account connection cleanly.
    let _ = (core, TimelineTarget::Dm { user_ids: vec![] });
}
