mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use zooslick_core::{
    content::{Block, Inline},
    vm::{self, MessageRow, Row, TimelineStart, TimelineTarget},
};
use zooslick_desktop::accounts::Accounts;

#[gpui_kit::test]
fn live_jitsi_call_in_dm_and_composer(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let [bob, alice] = ["bob", "alice"].map(|name| {
        let email = format!("{name}@zooslick.test");
        runtime
            .block_on(core.login_password(common::SERVER.into(), email, common::PASSWORD.into()))
            .unwrap()
    });
    core.connect(alice.id).unwrap();
    let alices_dm = core
        .timeline(
            alice.id,
            TimelineTarget::Dm {
                user_ids: vec![bob.user_id],
            },
            TimelineStart::Newest,
        )
        .unwrap();

    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&bob, cx)));

    // open a channel first: composer has the call button, channel header does not
    let quiet = ("channel", 4u64);
    wait(cx, window, "sidebar", has(quiet));
    act(cx, window, |w, cx| w.click(quiet, cx));
    wait(cx, window, "composer call button", has("start-call"));
    assert!(!act(cx, window, has("dm-start-call")));

    // open DM with Alice: both DM header and composer show the call button
    let dm_row = ElementId::Name(format!("dm-[{}]", alice.user_id).into());
    wait(cx, window, "dm row", has(dm_row.clone()));
    act(cx, window, |w, cx| w.click(dm_row, cx));
    wait(cx, window, "dm header call button", has("dm-start-call"));
    assert!(act(cx, window, has("start-call")));

    // click DM header call button -> inserts Jitsi markdown link into composer
    act(cx, window, |w, cx| w.click("dm-start-call", cx));
    let mut text = String::new();
    wait(cx, window, "jitsi link in composer", |w, _| {
        let all = w.within("composer").elements();
        text = all
            .iter()
            .find_map(|e| e.value().map(str::to_owned))
            .unwrap_or_default();
        text.contains("[Join video call.](https://meet.jit.si/")
    });
    let expected_url = text
        .split("](")
        .nth(1)
        .and_then(|s| s.split(')').next())
        .unwrap()
        .to_owned();

    // send it and verify Alice receives the exact same clickable Jitsi link
    act(cx, window, |w, cx| w.within("composer").click("send", cx));
    let mut rows = vec![];
    let mut received: Option<MessageRow> = None;
    wait(cx, window, "alice receives jitsi link", |_, _| {
        while let Ok(update) = alices_dm.updates().try_recv() {
            vm::apply(&mut rows, update.diffs);
        }
        received = rows.iter().rev().find_map(|row| match row {
            Row::Message(row)
                if row.content.iter().any(|b| match b {
                    Block::Paragraph(inlines) => inlines.iter().any(|inline| match inline {
                        Inline::Link { url, .. } => *url == expected_url,
                        _ => false,
                    }),
                    _ => false,
                }) =>
            {
                Some(row.clone())
            }
            _ => None,
        });
        received.is_some()
    });
    let received = received.unwrap();

    // composer call button also inserts a fresh Jitsi link
    act(cx, window, |w, cx| {
        w.within("composer").click("start-call", cx)
    });
    wait(cx, window, "second jitsi link", |w, _| {
        w.within("composer").elements().iter().any(|e| {
            e.value()
                .is_some_and(|v| v.contains("[Join video call.](https://meet.jit.si/"))
        })
    });

    runtime
        .block_on(core.delete_message(bob.id, received.id))
        .unwrap();
}
