mod common;

use std::{prelude::v1::test, sync::Arc}; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use zoolip_core::{
    Core,
    vm::{self, MessageRow, Row, Timeline, TimelineStart, TimelineTarget},
};
use zoolip_desktop::accounts::Accounts;

const GENERAL: u64 = 3;

struct Reader {
    timeline: Timeline,
    rows: Vec<Row>,
}

impl Reader {
    fn new(core: &Core, account: i64, topic: &str) -> Self {
        let topic = topic.to_owned();
        let target = TimelineTarget::Topic {
            channel_id: GENERAL,
            topic,
        };
        let timeline = core.timeline(account, target, TimelineStart::Newest);
        Self {
            timeline: timeline.unwrap(),
            rows: vec![],
        }
    }

    fn find(&mut self, wanted: impl Fn(&MessageRow) -> bool) -> Option<MessageRow> {
        while let Ok(update) = self.timeline.updates().try_recv() {
            vm::apply(&mut self.rows, update.diffs);
        }
        self.rows.iter().rev().find_map(|row| match row {
            Row::Message(row) => Some(row.clone()).filter(|row| wanted(row)),
            _ => None,
        })
    }
}

fn is_text(row: &MessageRow, text: &str) -> bool {
    zoolip_core::content::plain_text(&row.content).starts_with(text)
}

/// Alice starts a thread with the mouse and the keyboard, and Bob watches.
#[gpui_kit::test]
fn live_reply_in_thread(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core: Arc<Core> = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let sign_in = |name: &str| {
        let name = format!("{name}@zoolip.test");
        let login = core.login_password(common::SERVER.into(), name, common::PASSWORD.into());
        runtime.block_on(login).unwrap()
    };
    let (bob, alice) = (sign_in("bob"), sign_in("alice"));
    let _states = core.connect(bob.id).unwrap();
    let (window, _) = open_workspace(cx);
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&alice, cx)));
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    let channel = ("channel", GENERAL);
    wait(cx, window, "sidebar", has(channel));
    act(cx, window, |window, cx| window.click(channel, cx));
    wait(cx, window, "composer", has("composer"));

    let now = format!("{:?}", std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos());
    let (text, name) = (format!("Parent {now}"), format!("Named {now}"));
    let mut main = Reader::new(&core, bob.id, "");
    act(cx, window, |window, cx| window.input(&text, cx));
    act(cx, window, |window, cx| window.press("enter", cx));
    let mut parent = 0;
    wait(cx, window, "main message", |_, _| {
        let found = main.find(|row| is_text(row, &text));
        parent = found.map_or(0, |row| row.id);
        parent > 0
    });
    let open = |cx: &mut TestAppContext| {
        wait(cx, window, "button", |window, cx| {
            if window.try_find(("message", parent)).is_some() {
                window.hover(("message", parent), cx);
                window.render_frame(cx);
            }
            window.try_find(("reply", parent)).is_some()
        });
        act(cx, window, |window, cx| window.click(("reply", parent), cx));
        wait(cx, window, "pane", has("thread-pane"));
    };

    // closing without sending changes nothing
    open(cx);
    act(cx, window, |window, cx| window.input("half a thought", cx));
    act(cx, window, |window, cx| window.press("escape", cx));
    assert!(!act(cx, window, has("thread-pane")));
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(main.find(|row| row.id == parent).unwrap().thread, None);

    // the draft is still there, and the name can be another one
    open(cx);
    wait(cx, window, "name", has("thread-name"));
    act(cx, window, |window, cx| window.click("thread-name", cx));
    act(cx, window, |window, cx| window.input(&name, cx));
    act(cx, window, |window, cx| window.click("also-in-channel", cx));
    act(cx, window, |window, cx| {
        window.within("thread-pane").click("send", cx)
    });
    wait(cx, window, "topic", has("thread-topic"));
    let mut thread = None;
    wait(cx, window, "footer", |window, _| {
        let row = main.find(|row| row.id == parent);
        thread = row.and_then(|row| row.thread);
        window.try_find(("thread", parent)).is_some() && thread.is_some()
    });
    let label = act(cx, window, |window, _| {
        window.find(("thread", parent)).label().unwrap().to_string()
    });
    assert!(
        label.starts_with(&format!("{name}, 1 reply, Last reply today at ")),
        "{label}"
    );
    let mut copy = 0;
    wait(cx, window, "copy", |_, _| {
        let found = main.find(|row| row.id > parent && is_text(row, "half a thought"));
        copy = found.map_or(0, |row| row.id);
        copy > 0
    });

    let mut there = Reader::new(&core, bob.id, &name);
    let mut reply = 0;
    wait(cx, window, "reply", |_, _| {
        let found = there.find(|row| is_text(row, "half a thought"));
        reply = found.map_or(0, |row| row.id);
        reply > 0
    });
    for id in [parent, reply, copy] {
        runtime.block_on(core.delete_message(alice.id, id)).unwrap();
    }
}
