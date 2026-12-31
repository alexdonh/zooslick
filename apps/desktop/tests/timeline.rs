mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use async_channel::Sender;
use common::{act, has, is_live, open, start, wait};
use gpui_kit::{
    test::{TestEventExt, TestQueryExt, TestWindowExt},
    *,
};
use zooslick_core::{
    content::{Block, Inline},
    vm::{self, ListDiff, MessageRow, Row, TimelineStart, TimelineTarget, TimelineUpdate},
};
use zooslick_desktop::timeline::{TimelineEvent, TimelineView};

const DAY: i64 = 1_798_453_980;

fn message(id: u64) -> MessageRow {
    MessageRow {
        id,
        sender_id: 9,
        sender_name: "Bob".into(),
        sender_is_bot: false,
        avatar_url: "https://example.com/bob.png".into(),
        sender_status: None,
        timestamp: DAY + id as i64,
        show_header: id.is_multiple_of(5),
        // of different heights
        content: (0..=id % 3)
            .map(|line| {
                Block::Paragraph(vec![Inline::Text {
                    text: format!("message {id} line {line}"),
                    mark: None,
                }])
            })
            .collect(),
        poll: None,
        todo: None,
        is_me_message: false,
        reactions: vec![],
        edited: false,
        collapsed: false,
        hides_previews: false,
        starred: false,
        unread: false,
        mentions_us: false,
        sender_muted: false,
        thread: None,
    }
}

fn messages(ids: std::ops::Range<u64>) -> Vec<Row> {
    ids.map(|id| Row::Message(message(id))).collect()
}

fn topic(name: &str) -> TimelineTarget {
    TimelineTarget::Topic {
        channel_id: 1,
        topic: name.into(),
    }
}

fn send(updates: &Sender<TimelineUpdate>, diffs: Vec<ListDiff<Row>>) {
    send_saved(updates, diffs, false);
}

fn send_saved(updates: &Sender<TimelineUpdate>, diffs: Vec<ListDiff<Row>>, is_outdated: bool) {
    let target = topic("a");
    updates
        .try_send(TimelineUpdate {
            is_linked: false,
            level: Default::default(),
            new_replies: 0,
            is_outdated,
            target,
            diffs,
        })
        .unwrap();
}

struct Setup {
    window: AnyWindowHandle,
    view: Entity<TimelineView>,
    updates: Sender<TimelineUpdate>,
    typing: Sender<Vec<String>>,
}

fn open_with(cx: &mut TestAppContext, from: TimelineStart, rows: Vec<Row>) -> Setup {
    start(cx);
    let (updates, received) = async_channel::unbounded();
    let (typing, names) = async_channel::unbounded();
    let (window, view) = open(cx, |window, cx| {
        TimelineView::new(1, topic("a"), from, received, names, window, cx)
    });
    send(&updates, vec![ListDiff::Reset(vec![Row::Loading])]);
    cx.run_until_parked();
    // as the core reports the first page
    let mut diffs = vec![ListDiff::Remove { index: 0, count: 1 }];
    diffs.push(ListDiff::Insert {
        index: 0,
        items: rows,
    });
    send(&updates, diffs);
    settle(cx, window);
    Setup {
        window,
        view,
        updates,
        typing,
    }
}

/// The place of the rows is final one frame after a change.
fn settle(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.run_until_parked();
    for _ in 0..3 {
        act(cx, window, |_, _| {});
    }
}

/// The top of a message on the screen.
fn top(cx: &mut TestAppContext, window: AnyWindowHandle, id: u64) -> Option<Pixels> {
    act(cx, window, |window, _| {
        let found = window.try_find(("message", id))?;
        Some(found.bounds().top())
    })
}

fn is_there(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    act(cx, window, has(id))
}

fn scroll(cx: &mut TestAppContext, window: AnyWindowHandle, by: f32) {
    act(cx, window, |window, cx| {
        let delta = ScrollDelta::Pixels(point(px(0.), px(by)));
        window.scroll("timeline", delta, cx);
    });
    settle(cx, window);
}

/// Until this message is there: the list goes only as far as it knows the heights.
fn scroll_up_to(cx: &mut TestAppContext, window: AnyWindowHandle, id: u64) -> Pixels {
    for _ in 0..200 {
        if let Some(top) = top(cx, window, id) {
            return top;
        }
        scroll(cx, window, 300.);
    }
    panic!("no message {id}");
}

#[gpui_kit::test]
fn stays_in_place(cx: &mut TestAppContext) {
    let mut rows = vec![Row::LoadOlder {
        failed: false,
        paused: false,
    }];
    rows.extend(messages(100..150));
    let s = open_with(cx, TimelineStart::Newest, rows);
    let window = s.window;
    assert!(top(cx, window, 149).is_some(), "starts at the end");
    assert!(!is_there(cx, window, "newest"));

    // at the end, new messages push the others up
    let insert = |index, ids| {
        vec![ListDiff::Insert {
            index,
            items: messages(ids),
        }]
    };
    send(&s.updates, insert(51, 150..151));
    settle(cx, window);
    assert!(top(cx, window, 150).is_some());
    assert!(!is_there(cx, window, "newest"));

    scroll(cx, window, 900.);
    assert!(is_there(cx, window, "newest"));
    let seen = |cx: &mut TestAppContext| {
        let ids = 100..151;
        ids.filter_map(|id| Some((id, top(cx, window, id)?)))
            .collect::<Vec<_>>()
    };
    let before = seen(cx);
    assert!(before.len() > 3 && before[0].0 > 100, "{before:?}");
    // the end, the start, and both at once
    send(&s.updates, insert(52, 151..152));
    settle(cx, window);
    assert_eq!(seen(cx), before);
    send(&s.updates, insert(1, 50..100));
    settle(cx, window);
    assert_eq!(seen(cx), before);

    // also when the row for loading is what the person looks at
    scroll_up_to(cx, window, 50);
    scroll(cx, window, 1000.);
    let before = top(cx, window, 50).unwrap();
    send(&s.updates, insert(1, 0..50));
    settle(cx, window);
    assert_eq!(top(cx, window, 50), Some(before));
    assert!(top(cx, window, 49).is_some(), "no gap above");
    // and when it goes away, because there is nothing older
    scroll_up_to(cx, window, 0);
    scroll(cx, window, 1000.);
    let before = top(cx, window, 3).unwrap();
    send(&s.updates, vec![ListDiff::Remove { index: 0, count: 1 }]);
    settle(cx, window);
    let moved = before - top(cx, window, 3).unwrap();
    assert!(moved <= px(40.), "{moved:?}");

    act(cx, window, |window, cx| window.click("newest", cx));
    settle(cx, window);
    assert!(top(cx, window, 151).is_some());
    assert!(!is_there(cx, window, "newest"));
}

#[gpui_kit::test]
fn scrolls_ten_thousand_mixed_messages(cx: &mut TestAppContext) {
    let rows: Vec<Row> = (1..=10_000u64)
        .flat_map(|id| {
            let mut out = vec![];
            if id % 200 == 1 {
                out.push(Row::DateSeparator {
                    timestamp: DAY + id as i64 * 60,
                });
            }
            let mut msg = message(id);
            if id.is_multiple_of(10) {
                msg.content.push(Block::CodeBlock {
                    language: Some("rust".into()),
                    spans: vec![zooslick_core::content::CodeSpan {
                        text: format!("fn row_{id}() -> u64 {{ {id} }}\n"),
                        style: zooslick_core::content::CodeStyle::Plain,
                        mark: None,
                    }],
                });
            }
            out.push(Row::Message(msg));
            out
        })
        .collect();
    let Setup { window, .. } = open_with(cx, TimelineStart::Newest, rows);

    // Virtual list draws only the visible window out of 10,000+ rows.
    let drawn = act(cx, window, |window, _| {
        window
            .elements()
            .iter()
            .filter(|e| e.role() == Some(Role::ListItem))
            .count()
    });
    assert!(
        (5..40).contains(&drawn),
        "expected virtualized rows, got {drawn}"
    );

    // Scroll up repeatedly with wheel steps and measure frame times.
    let mut times = vec![];
    for _ in 0..40 {
        let start = std::time::Instant::now();
        act(cx, window, |window, cx| {
            let delta = ScrollDelta::Pixels(point(px(0.), px(300.)));
            window.scroll("timeline", delta, cx);
        });
        times.push(start.elapsed());
    }
    times.sort();
    let median = times[times.len() / 2];
    let p95 = times[times.len() * 95 / 100];
    // Jump-to-latest button must appear when scrolled away from the bottom.
    assert!(is_there(cx, window, "newest"));
    // Click Jump to latest and confirm it brings the bottom message back.
    act(cx, window, |window, cx| window.click("newest", cx));
    settle(cx, window);
    assert!(top(cx, window, 10_000).is_some());
    eprintln!(
        "10k scroll median: {:.2}ms, p95: {:.2}ms, max: {:.2}ms",
        median.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0,
        times.last().unwrap().as_secs_f64() * 1000.0
    );
}

#[gpui_kit::test]
fn opens_where_it_should(cx: &mut TestAppContext) {
    let mut rows = messages(0..80);
    rows.insert(30, Row::UnreadMarker);
    let s = open_with(cx, TimelineStart::FirstUnread, rows.clone());
    assert!(is_there(cx, s.window, "unread-marker"));
    assert!(top(cx, s.window, 29).is_some(), "some context");
    assert!(is_there(cx, s.window, "newest"));

    // with few unread messages, the end
    let marker = rows.remove(30);
    rows.insert(78, marker);
    let s = open_with(cx, TimelineStart::FirstUnread, rows.clone());
    assert!(top(cx, s.window, 79).is_some());
    assert!(!is_there(cx, s.window, "newest"));
    send(
        &s.updates,
        vec![ListDiff::Insert {
            index: 81,
            items: messages(80..90),
        }],
    );
    settle(cx, s.window);
    assert!(top(cx, s.window, 89).is_some(), "follows new messages");

    let s = open_with(cx, TimelineStart::Message(10), rows);
    assert!(top(cx, s.window, 10).is_some());

    let s = open_with(cx, TimelineStart::FirstUnread, vec![]);
    assert!(!is_there(cx, s.window, "newest"), "an empty topic");
}

#[gpui_kit::test]
fn shows_and_hides(cx: &mut TestAppContext) {
    let mut rows = messages(0..6);
    if let Row::Message(row) = &mut rows[5] {
        row.sender_muted = true;
        row.content = vec![Block::Spoiler {
            header: vec![],
            body: vec![],
        }];
    }
    let s = open_with(cx, TimelineStart::Newest, rows);
    let window = s.window;
    let label = |cx: &mut TestAppContext, id: u64| {
        act(cx, window, |window, _| {
            let label = window.find(("message", id)).label().unwrap().to_string();
            label.split_once(": ").unwrap().1.to_owned()
        })
    };
    assert_eq!(label(cx, 0), "message 0 line 0");
    assert_eq!(label(cx, 5), "a message of a person you muted");
    act(cx, window, |window, cx| window.click(("reveal", 5u64), cx));
    assert_eq!(label(cx, 5), "Spoiler");

    // the buttons of a message come with the mouse and with the keyboard
    assert!(!is_there(cx, window, ("more", 1u64)));
    act(cx, window, |window, cx| window.hover(("message", 1u64), cx));
    assert!(is_there(cx, window, ("more", 1u64)));
    act(cx, window, |window, cx| {
        let focus = s.view.focus_handle(cx);
        window.focus(&focus, cx);
        window.press("down", cx);
    });
    assert!(is_there(cx, window, ("more", 2u64)));
    assert!(!is_there(cx, window, ("more", 1u64)));

    // which stay while something is open from them, wherever the mouse goes
    act(cx, window, |window, cx| window.click(("react", 2u64), cx));
    assert!(is_there(cx, window, "emoji-picker"));
    act(cx, window, |window, cx| window.hover(("message", 0u64), cx));
    assert!(is_there(cx, window, "emoji-picker"));
    act(cx, window, |window, cx| window.press("escape", cx));
    assert!(!is_there(cx, window, "emoji-picker"));

    act(cx, window, |window, cx| {
        s.view
            .update(cx, |view, cx| view.start_edit(1, "text".into(), window, cx));
    });
    assert!(is_there(cx, window, "save-edit"));
    act(cx, window, |window, cx| window.press("escape", cx));
    assert!(!is_there(cx, window, "save-edit"));

    let typing = |cx: &mut TestAppContext, names: &[&str]| {
        let names = names.iter().map(|name| name.to_string()).collect();
        s.typing.try_send(names).unwrap();
        cx.run_until_parked();
        act(cx, window, |window, _| {
            window.find("typing").label().unwrap().to_string()
        })
    };
    assert_eq!(typing(cx, &["Bob"]), "Bob is typing…");
    assert_eq!(typing(cx, &["Bob", "Eve"]), "Bob and Eve are typing…");
    assert_eq!(typing(cx, &["a", "b", "c"]), "Several people are typing…");
    assert_eq!(typing(cx, &[]), "");
}

#[gpui_kit::test]
fn saved_messages_do_not_use_up_the_place_to_start_at(cx: &mut TestAppContext) {
    start(cx);
    let (updates, received) = async_channel::unbounded();
    let (_typing, names) = async_channel::unbounded();
    let from = TimelineStart::FirstUnread;
    let (window, _view) = open(cx, |window, cx| {
        TimelineView::new(1, topic("a"), from, received, names, window, cx)
    });
    let saved = vec![ListDiff::Reset(messages(100..150))];
    send_saved(&updates, saved, true);
    settle(cx, window);
    assert!(is_there(cx, window, "outdated"));
    assert!(top(cx, window, 149).is_some(), "starts at the end");

    // an update without the server's answer does not take the person away
    scroll(cx, window, 900.);
    assert!(top(cx, window, 149).is_none());
    send_saved(&updates, vec![], true);
    settle(cx, window);
    assert!(top(cx, window, 149).is_none());

    let new = [vec![Row::UnreadMarker], messages(150..200)].concat();
    let new = ListDiff::Insert {
        index: 50,
        items: new,
    };
    send(&updates, vec![new]);
    settle(cx, window);
    assert!(!is_there(cx, window, "outdated"));
    assert!(top(cx, window, 150).is_some(), "at the first unread one");
    assert!(top(cx, window, 199).is_none());
}

#[gpui_kit::test]
fn follows_a_renamed_topic(cx: &mut TestAppContext) {
    let s = open_with(cx, TimelineStart::Newest, messages(0..3));
    let moved = std::rc::Rc::new(std::cell::RefCell::new(None));
    let log = moved.clone();
    let _events = cx.update(|cx| {
        cx.subscribe(&s.view, move |_, event, _| {
            if let TimelineEvent::Moved(target) = event {
                *log.borrow_mut() = Some(target.clone());
            }
        })
    });
    let target = topic("b");
    let diffs = vec![];
    s.updates
        .try_send(TimelineUpdate {
            is_linked: false,
            level: Default::default(),
            new_replies: 0,
            is_outdated: false,
            target,
            diffs,
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(*moved.borrow(), Some(topic("b")));
}

/// Alice does everything in the window; Bob sees it.
#[gpui_kit::test]
fn live_actions_from_the_window(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let sign_in = |name: &str| {
        let name = format!("{name}@zooslick.test");
        let login = core.login_password(common::SERVER.into(), name, common::PASSWORD.into());
        runtime.block_on(login).unwrap()
    };
    let (alice, bob) = (sign_in("alice"), sign_in("bob"));
    let _states = [alice.id, bob.id].map(|id| core.connect(id).unwrap());
    let to = |user_id| TimelineTarget::Dm {
        user_ids: vec![user_id],
    };
    let bobs = core
        .timeline(bob.id, to(alice.user_id), TimelineStart::Newest)
        .unwrap();
    let mut view = None;
    let (window, _) = open(cx, |window, cx| {
        let start = TimelineStart::Newest;
        let timeline = TimelineView::open(alice.id, to(bob.user_id), start, window, cx);
        view = Some(timeline.unwrap());
        Host(view.clone().unwrap())
    });

    let mut rows = vec![];
    let mut last = |cx: &mut TestAppContext, what: &str, want: &dyn Fn(&MessageRow) -> bool| {
        let mut found = None;
        wait(cx, window, what, |_, _| {
            while let Ok(update) = bobs.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            found = rows.iter().rev().find_map(|row| match row {
                Row::Message(row) => Some(row.clone()).filter(|row| want(row)),
                _ => None,
            });
            found.is_some()
        });
        found.unwrap()
    };
    let text = format!("from the window {:?}", std::time::SystemTime::now());
    let composer = core.composer(alice.id, to(bob.user_id)).unwrap();
    composer.edit(&text);
    assert!(composer.send(false).unwrap());
    let shows =
        |row: &MessageRow, text: &str| zooslick_core::content::plain_text(&row.content) == text;
    let id = last(cx, "message", &|row| shows(row, &text)).id;
    wait(cx, window, "own message", has(("message", id)));

    act(cx, window, |window, cx| window.hover(("message", id), cx));
    let quick = ElementId::Name(format!("quick-0-{id}").into());
    wait(cx, window, "emoji", has(quick.clone()));
    act(cx, window, |window, cx| window.click(quick, cx));
    let row = last(cx, "reaction", &|row| {
        row.id == id && !row.reactions.is_empty()
    });
    assert_eq!(row.reactions[0].names, ["Alice"]);
    let pill = ElementId::Name(format!("reaction-{id}-0").into());
    wait(cx, window, "own reaction", has(pill.clone()));
    act(cx, window, |window, cx| window.click(pill, cx));
    last(cx, "end of the reaction", &|row| {
        row.id == id && row.reactions.is_empty()
    });

    act(cx, window, |window, cx| window.click(("react", id), cx));
    act(cx, window, |window, cx| window.input("octopus", cx));
    act(cx, window, |window, cx| window.press("enter", cx));
    let row = last(cx, "reaction from the picker", &|row| {
        row.id == id && !row.reactions.is_empty()
    });
    assert_eq!(row.reactions[0].name, "octopus");
    assert!(!is_there(cx, window, "emoji-picker"));

    // only an active window means that someone looks
    let reply = core.composer(bob.id, to(alice.user_id)).unwrap();
    reply.edit("an answer");
    assert!(reply.send(false).unwrap());
    let answer = last(cx, "answer", &|row| row.id > id).id;
    wait(cx, window, "answer here", has(("message", answer)));
    let is_unread = move |window: &mut Window| {
        let message = window.find(("message", answer));
        message.label().unwrap().ends_with(", unread")
    };
    std::thread::sleep(std::time::Duration::from_millis(800));
    cx.run_until_parked();
    assert!(act(cx, window, |window, _| is_unread(window)));
    act(cx, window, |window, _| window.activate_window());
    wait(cx, window, "end of unread", move |window, _| {
        !is_unread(window)
    });
    runtime
        .block_on(core.delete_message(bob.id, answer))
        .unwrap();
    // or the message moves away from under the mouse
    wait(cx, window, "end of the answer", move |window, _| {
        window.try_find(("message", answer)).is_none()
    });

    let menu = |cx: &mut TestAppContext, entry: &str| {
        act(cx, window, |window, cx| window.hover(("message", id), cx));
        act(cx, window, |window, cx| window.click(("more", id), cx));
        act(cx, window, |window, cx| {
            // a submenu can be open too, where the mouse was
            let entry = window.find_by_label(entry);
            let at = entry.bounds().center();
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
    };
    menu(cx, "Edit message");
    wait(cx, window, "editor", has("save-edit"));
    act(cx, window, |window, cx| {
        window.press("secondary-a", cx);
        window.input("changed", cx);
        window.press("enter", cx);
    });
    let row = last(cx, "edit", &|row| row.id == id && row.edited);
    assert!(shows(&row, "changed"));
    wait(cx, window, "end of editing", |window, _| {
        window.try_find("save-edit").is_none()
    });

    menu(cx, "Delete message…");
    wait(cx, window, "question", has("ok"));
    act(cx, window, |window, cx| window.click("ok", cx));
    last(cx, "end of the message", &|row| row.id < id);
    wait(cx, window, "end of the message here", |window, _| {
        window.try_find(("message", id)).is_none()
    });
}

struct Host(Entity<TimelineView>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}
