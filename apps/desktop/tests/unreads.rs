mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::*, *};
use zooslack_core::vm::{ChannelLevel, SidebarRow, TimelineTarget, apply};
use zooslack_desktop::accounts::Accounts;

fn press_at(window: &mut Window, at: Point<Pixels>, cx: &mut App) {
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

#[gpui_kit::test]
fn live_unreads_feed_sidebar_filter_and_context_menus(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let [carol, alice] = ["carol", "alice"].map(|name| {
        let email = format!("{name}@zooslack.test");
        runtime
            .block_on(core.login_password(common::SERVER.into(), email, common::PASSWORD.into()))
            .unwrap()
    });
    core.connect(alice.id).unwrap();

    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&carol, cx)));

    let sandbox = ("channel", 2u64);
    wait(cx, window, "sidebar", has(sandbox));
    wait(cx, window, "alice connected", |_, _| {
        core.channel_details(alice.id, 2).is_ok()
    });

    // Create a temporary channel sorted first ("00-...") and add Alice so its unread topic appears
    // at the very top of Unreads view and leaves seeded channels clean.
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let temp_name = format!("00-p617-{now}");
    let temp_id = runtime
        .block_on(core.create_channel(carol.id, &temp_name, "", false))
        .unwrap();
    let temp_row = ("channel", temp_id);
    wait(cx, window, "temp channel in sidebar", has(temp_row));
    runtime
        .block_on(core.add_members(carol.id, temp_id, vec![alice.user_id]))
        .unwrap();
    wait(cx, window, "alice sees temp channel", |_, _| {
        core.channel_details(alice.id, temp_id)
            .is_ok_and(|d| d.is_joined)
    });

    // Alice sends a fresh message in a unique topic in temp_id.
    let topic = format!("topic-{now}");
    let composer = core
        .composer(
            alice.id,
            TimelineTarget::Topic {
                channel_id: temp_id,
                topic: topic.clone(),
            },
        )
        .unwrap();
    composer.edit("p617 live unread check");
    assert!(composer.send(false).unwrap());

    // Open Unreads view from sidebar and wait for the topic row to appear.
    act(cx, window, |w, cx| w.click("unreads", cx));
    let topic_row_id = ElementId::Name(format!("unread-topic-{temp_id}-{topic}").into());
    wait(cx, window, "unreads topic row", has(topic_row_id.clone()));

    // Check Unreads view total matches core's inbox count.
    let expected_total = core.unreads(carol.id).unwrap().total;
    assert!(expected_total >= 1);
    let total_text = act(cx, window, |w, _| {
        w.find("unreads-total").label().unwrap_or("").to_owned()
    });
    assert!(
        total_text.contains(&expected_total.to_string()),
        "total={total_text} expected={expected_total}"
    );

    // Mark just this topic as read from Unreads view.
    let mark_btn = ElementId::Name(format!("mark-topic-read-{temp_id}-{topic}").into());
    act(cx, window, |w, cx| w.click(mark_btn, cx));
    wait(cx, window, "topic cleared from unreads", |w, _| {
        w.try_find(topic_row_id.clone()).is_none()
    });

    // Open "All messages" feed and switch to "Recent conversations".
    act(cx, window, |w, cx| w.click("feed", cx));
    wait(cx, window, "all messages view", has("messages"));
    act(cx, window, |w, cx| w.click("tab-recent", cx));
    let recent_row = ElementId::Name(format!("recent-topic-{temp_id}-{topic}").into());
    wait(cx, window, "recent topic row", has(recent_row.clone()));
    // Clicking the recent conversation opens it.
    act(cx, window, |w, cx| w.click(recent_row, cx));
    wait(cx, window, "opened timeline", has("composer"));

    // The button of the section leads to the direct messages, each with its last one.
    act(cx, window, |w, cx| w.click("all-dms", cx));
    wait(cx, window, "direct messages", |w, _| {
        if w.try_find("recent-list").is_none() {
            return false;
        }
        let rows = w.within("recent-list").elements();
        let mut labels = rows.iter().filter_map(|row| row.label());
        labels.any(|label| label.starts_with("Alice"))
    });

    // Sidebar filter narrows visible channels; Escape clears filter.
    act(cx, window, |w, cx| {
        w.click("sidebar-filter", cx);
        w.input("sand", cx);
    });
    wait(cx, window, "filtered to sandbox", |w, _| {
        w.try_find(sandbox).is_some() && w.try_find(("channel", 3u64)).is_none()
    });
    act(cx, window, |w, cx| w.press("escape", cx));
    wait(cx, window, "filter cleared", has(("channel", 3u64)));

    // Sidebar "unread only" toggle hides read channels like temp_id and restores them when off.
    act(cx, window, |w, cx| w.click("sidebar-unread-only", cx));
    wait(cx, window, "temp hidden when unread only", |w, _| {
        w.try_find(temp_row).is_none()
    });
    act(cx, window, |w, cx| w.click("sidebar-unread-only", cx));
    wait(cx, window, "temp restored", has(temp_row));

    let click_menu = |cx: &mut TestAppContext, label: &str| {
        act(cx, window, |w, cx| w.right_click(temp_row, cx));
        wait(cx, window, label, |w, _| {
            w.try_find_by_label(label).is_some()
        });
        act(cx, window, |w, cx| {
            let at = w.find_by_label(label).bounds().center();
            press_at(w, at, cx);
        });
    };

    // Subscribe to Core's sidebar diffs to observe live color change directly.
    let sidebar_rx = core.sidebar(carol.id).unwrap();
    let mut sidebar_rows = vec![];

    // 1. Copy link
    click_menu(cx, "Copy link");
    let copied = cx
        .update(|cx| cx.read_from_clipboard())
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(
        copied.contains(&format!("#narrow/channel/{temp_id}-")),
        "copied={copied}"
    );

    // 2. Pin to top
    click_menu(cx, "Pin to top");
    wait(cx, window, "channel pinned on server", |_, _| {
        core.channel_details(carol.id, temp_id)
            .is_ok_and(|d| d.is_starred)
    });

    // 3. Mute channel
    click_menu(cx, "Mute channel");
    wait(cx, window, "channel muted on server", |_, _| {
        core.channel_details(carol.id, temp_id)
            .is_ok_and(|d| d.level == Some(ChannelLevel::Muted))
    });

    // 4. Color submenu -> pick Blue (#4f8de4)
    act(cx, window, |w, cx| w.right_click(temp_row, cx));
    wait(cx, window, "color submenu", |w, _| {
        w.try_find_by_label("Color").is_some()
    });
    act(cx, window, |w, cx| {
        let at = w.find_by_label("Color").bounds().center();
        w.pointer_move(at, None, cx);
    });
    wait(cx, window, "blue swatch", |w, _| {
        w.try_find_by_label("Blue").is_some()
    });
    act(cx, window, |w, cx| {
        let at = w.find_by_label("Blue").bounds().center();
        press_at(w, at, cx);
    });
    wait(cx, window, "channel color updated on server", |_, _| {
        while let Ok(diffs) = sidebar_rx.try_recv() {
            apply(&mut sidebar_rows, diffs);
        }
        sidebar_rows.iter().any(|row| {
            matches!(
                row,
                SidebarRow::Channel(c)
                    if c.id == temp_id && c.color.eq_ignore_ascii_case("#4f8de4")
            )
        })
    });

    // 5. Leave channel
    click_menu(cx, "Leave channel");
    wait(cx, window, "left channel on server", |_, _| {
        core.channel_details(carol.id, temp_id)
            .is_ok_and(|d| !d.is_joined)
    });

    // Clean up temporary channel.
    let _ = runtime.block_on(core.archive_channel(carol.id, temp_id));
}
