mod common;

use std::{prelude::v1::test, sync::Arc}; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{
    test::{TestEventExt, TestWindowExt},
    *,
};
use zooslick_core::{
    Core,
    vm::{self, MessageRow, Row, Timeline, TimelineStart, TimelineTarget},
};
use zooslick_desktop::accounts::Accounts;

const GENERAL: u64 = 3;
/// `inherit-policy`. Opening `general` takes a third of the requests that Alice has per minute.
const QUIET: u64 = 4;

struct Reader {
    timeline: Timeline,
    rows: Vec<Row>,
}

impl Reader {
    fn new(core: &Core, account: i64, channel_id: u64, topic: &str) -> Self {
        let topic = topic.to_owned();
        let target = TimelineTarget::Topic { channel_id, topic };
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
    zooslick_core::content::plain_text(&row.content).starts_with(text)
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
        let name = format!("{name}@zooslick.test");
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
    let mut main = Reader::new(&core, bob.id, GENERAL, "");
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
    // it is there before the reply is
    let mut label = String::new();
    wait(cx, window, "count", |window, _| {
        label = window.find(("thread", parent)).label().unwrap().to_string();
        !label.ends_with(", Reply")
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

    let mut there = Reader::new(&core, bob.id, GENERAL, &name);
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

/// Bob answers Alice, who finds that in all the places it should be.
#[gpui_kit::test]
fn live_threads_view(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core: Arc<Core> = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let sign_in = |name: &str| {
        let name = format!("{name}@zooslick.test");
        let login = core.login_password(common::SERVER.into(), name, common::PASSWORD.into());
        runtime.block_on(login).unwrap()
    };
    let (bob, alice) = (sign_in("bob"), sign_in("alice"));
    let _states = core.connect(bob.id).unwrap();
    let (window, _) = open_workspace(cx);
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&alice, cx)));
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    wait(cx, window, "sidebar", has(("channel", QUIET)));

    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let text = format!("Question {now}");
    let mut main = Reader::new(&core, bob.id, QUIET, "");
    let send = |account: i64, target: TimelineTarget, text: &str| {
        let composer = core.composer(account, target).unwrap();
        composer.edit(text);
        assert!(composer.send(false).unwrap());
    };
    let topic = |topic: &str| TimelineTarget::Topic {
        channel_id: QUIET,
        topic: topic.into(),
    };
    send(alice.id, topic(""), &text);
    let mut parent = 0;
    wait(cx, window, "main message", |_, _| {
        parent = main.find(|row| is_text(row, &text)).map_or(0, |row| row.id);
        parent > 0
    });
    let thread = TimelineTarget::NewThread {
        channel_id: QUIET,
        message_id: parent,
        name: String::new(),
    };
    send(bob.id, thread, "an answer");

    // the threads of everyone
    act(cx, window, |window, cx| window.click("threads", cx));
    let row = |topic: &str| ElementId::Name(format!("thread-{QUIET}-{topic}").into());
    wait(cx, window, "row", has(row(&text)));
    let label = act(cx, window, |window, _| {
        window.find(row(&text)).label().unwrap().to_string()
    });
    let wanted = format!("{text} in inherit-policy, 1 unread, Bob: an answer");
    assert_eq!(label, wanted);

    // of the channel
    act(cx, window, |window, cx| {
        window.click(("channel", QUIET), cx)
    });
    wait(cx, window, "bar", has("new-replies"));
    act(cx, window, |window, cx| window.click("new-replies", cx));
    wait(cx, window, "row of the channel", has(row(&text)));
    assert!(!act(cx, window, has("composer")));
    act(cx, window, |window, cx| window.click(row(&text), cx));
    wait(cx, window, "pane", has("thread-topic"));

    let menu = |cx: &mut TestAppContext, entry: &str| {
        act(cx, window, |window, cx| window.click("thread-menu", cx));
        act(cx, window, |window, cx| {
            let entry = window.within("popup-menu").find_by_label(entry);
            let at = entry.bounds().center();
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
    };
    let is_followed = |followed: bool| {
        let state = core.thread_state(alice.id, &topic(&text)).unwrap().unwrap();
        (state.level == vm::ThreadLevel::Followed) == followed
    };
    menu(cx, "Unfollow thread");
    wait(cx, window, "end of following", |_, _| is_followed(false));
    menu(cx, "Follow thread");
    wait(cx, window, "following", |_, _| is_followed(true));

    menu(cx, "Rename thread…");
    wait(cx, window, "name", has("rename-thread"));
    act(cx, window, |window, cx| window.press("escape", cx));
    assert!(!act(cx, window, has("rename-thread")));
    assert!(act(cx, window, has("thread-pane")));
    menu(cx, "Rename thread…");
    act(cx, window, |window, cx| {
        // all of the old name is selected
        window.input(&format!("{text} again"), cx);
        window.press("enter", cx);
    });
    let name = format!("{text} again");
    wait(cx, window, "new name", has(row(&name)));
    menu(cx, "Mark as resolved");
    let name = format!("✔ {name}");
    wait(cx, window, "resolved", has(row(&name)));
    let title =
        |window: &mut Window, _: &mut App| window.find("thread-topic").label().unwrap() == name;
    wait(cx, window, "title", title);

    act(cx, window, |window, cx| window.click("tab-messages", cx));
    assert!(!act(cx, window, has("thread-list")));
    let mut there = Reader::new(&core, bob.id, QUIET, &name);
    wait(cx, window, "all messages", |_, _| {
        there.find(|_| true);
        there
            .rows
            .iter()
            .filter(|row| matches!(row, Row::Message(_)))
            .count()
            == 3
    });
    for row in &there.rows {
        if let Row::Message(row) = row {
            runtime
                .block_on(core.delete_message(alice.id, row.id))
                .unwrap();
        }
    }
}
