mod common;

use std::prelude::v1::test; // not the one of gpui_kit
use std::sync::Arc;

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use tokio::runtime::Runtime;
use zooslick_core::{
    Account, Core,
    content::plain_text,
    vm::{self, Row, SearchQuery, TimelineStart, TimelineTarget},
};
use zooslick_desktop::accounts::Accounts;

const CHAT_ONLY: &str = "chat-only";
/// `inherit-policy`.
const QUIET: u64 = 4;

fn sign_in(core: &Core, runtime: &Runtime, name: &str) -> Account {
    let login = core.login_password(
        common::SERVER.into(),
        format!("{name}@zooslick.test"),
        common::PASSWORD.into(),
    );
    runtime.block_on(login).unwrap()
}

/// Shows an account with its channels.
fn show(cx: &mut TestAppContext, window: AnyWindowHandle, account: &Account) {
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(account, cx)));
    wait(cx, window, "sidebar", has(("channel", QUIET)));
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

/// Of a mouse, over the messages.
fn side_button(cx: &mut TestAppContext, window: AnyWindowHandle, to: NavigationDirection) {
    let event = MouseDownEvent {
        button: MouseButton::Navigate(to),
        position: point(px(800.), px(400.)),
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    };
    act(cx, window, |window, cx| {
        window.dispatch_event(PlatformInput::MouseDown(event), cx);
    });
}

fn input(cx: &mut TestAppContext, window: AnyWindowHandle, text: &str) {
    act(cx, window, |window, cx| window.input(text, cx));
}

/// Of the rows in the sidebar, and which one is open.
fn sidebar(cx: &mut TestAppContext, window: AnyWindowHandle) -> (Vec<String>, Option<usize>) {
    act(cx, window, |window, _| {
        let rows = window.within("sidebar").elements();
        let mut rows: Vec<_> = rows
            .iter()
            .filter(|row| row.role() == Some(Role::TreeItem))
            .collect();
        rows.sort_by_key(|row| f32::from(row.bounds().top()) as i32);
        let labels = rows.iter().map(|row| row.label().unwrap().to_string());
        let open = rows.iter().position(|row| row.selected() == Some(true));
        (labels.collect(), open)
    })
}

fn name(label: &str) -> &str {
    label.split(", ").next().unwrap()
}

fn is_unread(label: &str) -> bool {
    label.contains(" unread") && !["Unreads", "Threads", "Activity"].contains(&name(label))
}

fn assert_open(cx: &mut TestAppContext, window: AnyWindowHandle, wanted: &str) {
    let (labels, open) = sidebar(cx, window);
    assert_eq!(open.map(|i| name(&labels[i])), Some(wanted), "{labels:?}");
}

fn tab_to(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str) {
    // links and mentions in the messages on the way are stops too
    for _ in 0..150 {
        if act(cx, window, |window, _| {
            window.find(id).focused() == Some(true)
        }) {
            return;
        }
        press(cx, window, "tab");
    }
    panic!("Tab does not reach {id}");
}

/// What is in the text field for messages.
fn written(cx: &mut TestAppContext, window: AnyWindowHandle) -> String {
    act(cx, window, |window, _| {
        let all = window.within("composer").elements();
        let mut texts = all.iter().filter_map(|e| e.value());
        texts.next().unwrap_or_default().to_string()
    })
}

#[gpui_kit::test]
fn live_going_places(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core: Arc<Core> = start(cx);
    let runtime = Runtime::new().unwrap();
    let (dave, carol) = (
        sign_in(&core, &runtime, "dave"),
        sign_in(&core, &runtime, "carol"),
    );
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    show(cx, window, &carol);
    show(cx, window, &dave);

    // nothing is open and nothing was clicked
    press(cx, window, "alt-down");
    assert_open(cx, window, CHAT_ONLY);
    press(cx, window, "alt-up");
    assert_open(cx, window, CHAT_ONLY);
    // from the text field, which has its own use for some of these keys
    press(cx, window, "alt-down");
    let (labels, open) = sidebar(cx, window);
    let second = name(&labels[open.unwrap()]).to_owned();
    assert_ne!(second, CHAT_ONLY);
    press(cx, window, "alt-up");
    assert_open(cx, window, CHAT_ONLY);

    press(cx, window, "secondary-[");
    assert_open(cx, window, &second);
    press(cx, window, "secondary-shift-t");
    assert_open(cx, window, "Threads");
    press(cx, window, "secondary-]");
    assert_open(cx, window, "Threads"); // a new way forgets the old one
    press(cx, window, "secondary-[");
    assert_open(cx, window, &second);
    press(cx, window, "secondary-]");
    assert_open(cx, window, "Threads");
    side_button(cx, window, NavigationDirection::Back);
    assert_open(cx, window, &second);
    side_button(cx, window, NavigationDirection::Forward);
    assert_open(cx, window, "Threads");
    act(cx, window, |window, cx| window.click("go-back", cx));
    assert_open(cx, window, &second);
    act(cx, window, |window, cx| window.click("go-forward", cx));
    assert_open(cx, window, "Threads");
    press(cx, window, "secondary-[");
    press(cx, window, "secondary-[");
    assert_open(cx, window, CHAT_ONLY);

    // another account (the one that signed in last is first), and all keys still work there
    press(cx, window, "secondary-1");
    let active = cx.update(|cx| Accounts::global(cx).read(cx).active().unwrap().id);
    assert_eq!(active, carol.id);
    press(cx, window, "alt-down");
    assert_open(cx, window, CHAT_ONLY);
    press(cx, window, "secondary-k");
    assert!(act(cx, window, has("switcher")));
    press(cx, window, "escape");
    wait(cx, window, "end of the switcher", |window, _| {
        window.try_find("switcher").is_none()
    });
    press(cx, window, "secondary-9"); // there is none
    press(cx, window, "secondary-2");
    let active = cx.update(|cx| Accounts::global(cx).read(cx).active().unwrap().id);
    assert_eq!(active, dave.id);

    press(cx, window, "secondary-k");
    input(cx, window, "no-mov");
    let label = |window: &mut Window, index: usize| {
        let row = window.find(("place", index));
        (row.label().unwrap().to_string(), row.selected())
    };
    let first = act(cx, window, |window, _| label(window, 0));
    assert_eq!(first, ("Channel no-moving".into(), Some(true)));
    press(cx, window, "enter");
    assert!(!act(cx, window, has("switcher")));
    // the text field has the focus at once
    input(cx, window, "typed");
    assert_open(cx, window, "no-moving");
    assert_eq!(written(cx, window), "typed");
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");

    press(cx, window, "secondary-k");
    input(cx, window, "@");
    input(cx, window, "a");
    let second = act(cx, window, |window, _| label(window, 1).0);
    press(cx, window, "down");
    assert_eq!(act(cx, window, |window, _| label(window, 1).1), Some(true));
    press(cx, window, "enter");
    let title = act(cx, window, |window, _| {
        let all = window.within("composer").elements();
        all.iter()
            .filter_map(|e| e.label())
            .find(|label| label.starts_with("Message "))
            .unwrap()
            .to_string()
    });
    assert_eq!(title, format!("Message {second}"));

    press(cx, window, "secondary-/");
    let line = act(cx, window, |window, _| {
        window.find("Quick switcher").label().unwrap().to_string()
    });
    assert!(line.ends_with('K'), "{line}");
    press(cx, window, "escape");

    // a new window finds the accounts connected already
    let _ = window.update(cx, |_, window, _| window.remove_window());
    cx.run_until_parked();
    let (window, _) = open_workspace(cx);
    wait(cx, window, "sidebar again", has(("channel", QUIET)));
    press(cx, window, "alt-down");
    assert_open(cx, window, CHAT_ONLY);
}

#[gpui_kit::test]
fn live_marking_and_editing(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core: Arc<Core> = start(cx);
    let runtime = Runtime::new().unwrap();
    let (alice, dave) = (
        sign_in(&core, &runtime, "alice"),
        sign_in(&core, &runtime, "dave"),
    );
    core.connect(alice.id).unwrap();
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let text = format!("For Dave {now}");
    let send = |target| {
        let composer = core.composer(alice.id, target).unwrap();
        composer.edit(&text);
        assert!(composer.send(false).unwrap());
        composer
    };
    let thread = TimelineTarget::Topic {
        channel_id: QUIET,
        topic: format!("unread {now}"),
    };
    let to_dave = TimelineTarget::Dm {
        user_ids: vec![dave.user_id],
    };
    let channel = || TimelineTarget::Topic {
        channel_id: QUIET,
        topic: String::new(),
    };
    let _sent = [send(thread.clone()), send(to_dave.clone())];

    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    show(cx, window, &dave);
    let unread = |cx: &mut TestAppContext, wanted: &str| {
        let (labels, _) = sidebar(cx, window);
        labels.iter().any(|l| name(l) == wanted && is_unread(l))
    };
    wait(cx, window, "messages", |window, _| {
        let rows = window.within("sidebar").elements();
        ["inherit-policy", "Alice"].iter().all(|wanted| {
            let mut labels = rows.iter().filter_map(|row| row.label());
            labels.any(|label| name(label) == *wanted && is_unread(label))
        })
    });

    // the next one below, then the one above it
    let (labels, _) = sidebar(cx, window);
    let all: Vec<_> = labels.iter().filter(|l| is_unread(l)).collect();
    assert!(all.len() > 1);
    press(cx, window, "alt-shift-down");
    assert_open(cx, window, name(all[0]));
    press(cx, window, "alt-shift-up"); // goes round
    let last = labels.iter().rfind(|label| is_unread(label)).unwrap();
    assert_open(cx, window, name(last));

    // its thread is unread, which opening the channel does not change
    act(cx, window, |window, cx| {
        window.click(("channel", QUIET), cx)
    });
    wait(cx, window, "composer", has("composer"));
    let quiet = "inherit-policy";

    // Escape closes what is open first
    wait(cx, window, "names", |window, cx| {
        window.press("secondary-a", cx);
        window.press("backspace", cx);
        window.input("@car", cx);
        window.render_frame(cx);
        window.try_find("completions").is_some()
    });
    press(cx, window, "escape");
    assert!(!act(cx, window, has("completions")));
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    act(cx, window, |window, cx| {
        window.within("composer").click("composer-emoji", cx)
    });
    wait(cx, window, "picker", has("emoji-picker"));
    tab_to(cx, window, "tab-Flags");
    press(cx, window, "escape");
    assert!(!act(cx, window, has("emoji-picker")));

    // write, then change it with the keyboard alone
    let timeline = core.timeline(dave.id, channel(), TimelineStart::Newest);
    let (timeline, mut rows) = (timeline.unwrap(), vec![]);
    let mut find = |text: &str| {
        while let Ok(update) = timeline.updates().try_recv() {
            vm::apply(&mut rows, update.diffs);
        }
        rows.iter().rev().find_map(|row| match row {
            Row::Message(row) if plain_text(&row.content) == text => Some(row.id),
            _ => None,
        })
    };
    let (wrong, right) = (format!("wrong {now}"), format!("right {now}"));
    input(cx, window, &wrong);
    press(cx, window, "up");
    assert!(!act(cx, window, has("save-edit")), "there is text");
    press(cx, window, "enter");
    let mut id = 0;
    wait(cx, window, "own message", |window, _| {
        id = find(&wrong).unwrap_or_default();
        window.try_find(("message", id)).is_some()
    });
    press(cx, window, "up");
    wait(cx, window, "editor", has("save-edit"));
    // also from its buttons
    tab_to(cx, window, "save-edit");
    press(cx, window, "escape");
    assert!(!act(cx, window, has("save-edit")));
    input(cx, window, "back");
    assert_eq!(written(cx, window), "back", "the focus is back");
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    press(cx, window, "up");
    wait(cx, window, "editor again", has("save-edit"));
    press(cx, window, "secondary-a");
    input(cx, window, &right);
    press(cx, window, "enter");
    wait(cx, window, "change", |_, _| find(&right) == Some(id));

    wait(cx, window, "button", |window, cx| {
        window.hover(("message", id), cx);
        window.render_frame(cx);
        window.try_find(("reply", id)).is_some()
    });
    act(cx, window, |window, cx| window.click(("reply", id), cx));
    wait(cx, window, "pane", has("thread-pane"));
    act(cx, window, |window, cx| {
        window.within("thread-pane").click("composer-emoji", cx)
    });
    wait(cx, window, "picker of the thread", has("emoji-picker"));
    press(cx, window, "escape");
    assert!(!act(cx, window, has("emoji-picker")));
    assert!(
        act(cx, window, has("thread-pane")),
        "only the picker closes"
    );
    press(cx, window, "escape");
    assert!(!act(cx, window, has("thread-pane")));

    // longer than an answer takes: nothing above marked the channel
    std::thread::sleep(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    assert!(unread(cx, quiet), "nothing marked it");
    press(cx, window, "escape");
    wait(cx, window, "end of unread", |window, _| {
        let row = window.find(("channel", QUIET));
        !is_unread(row.label().unwrap())
    });

    // everything: asks first
    assert!(unread(cx, "Alice"));
    press(cx, window, "shift-escape");
    press(cx, window, "escape");
    std::thread::sleep(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    assert!(unread(cx, "Alice"));
    press(cx, window, "shift-escape");
    press(cx, window, "enter");
    wait(cx, window, "end of all unread", |window, _| {
        let rows = window.within("sidebar").elements();
        let mut rows = rows.iter().filter(|row| row.role() == Some(Role::TreeItem));
        !rows.any(|row| is_unread(row.label().unwrap()))
    });
    runtime.block_on(core.delete_message(alice.id, id)).unwrap();
    for target in [thread, to_dave] {
        let timeline = core.timeline(alice.id, target, TimelineStart::Newest);
        let (timeline, mut rows) = (timeline.unwrap(), vec![]);
        let mut id = None;
        wait(cx, window, "message to delete", |_, _| {
            while let Ok(update) = timeline.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            id = rows.iter().find_map(|row| match row {
                Row::Message(row) if plain_text(&row.content) == text => Some(row.id),
                _ => None,
            });
            id.is_some()
        });
        let deleted = core.delete_message(alice.id, id.unwrap());
        runtime.block_on(deleted).unwrap();
    }
}

#[gpui_kit::test]
fn live_searching(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core: Arc<Core> = start(cx);
    let runtime = Runtime::new().unwrap();
    let (alice, dave) = (
        sign_in(&core, &runtime, "alice"),
        sign_in(&core, &runtime, "dave"),
    );
    core.connect(alice.id).unwrap();
    let find = |account: i64, text: &str| {
        let query = SearchQuery {
            text: text.into(),
            scope: None,
        };
        let page = runtime.block_on(core.search(account, &query, None));
        page.map(|page| page.hits).unwrap_or_default()
    };
    // unread in a thread, which opening the channel does not change
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let topic = format!("unread {now}");
    let composer = core.composer(
        alice.id,
        TimelineTarget::Topic {
            channel_id: QUIET,
            topic: topic.clone(),
        },
    );
    let composer = composer.unwrap();
    composer.edit("For Dave");
    assert!(composer.send(false).unwrap());

    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    show(cx, window, &dave);
    let quiet = "inherit-policy";
    let is_quiet_unread = |cx: &mut TestAppContext| {
        let (labels, _) = sidebar(cx, window);
        labels.iter().any(|l| name(l) == quiet && is_unread(l))
    };
    wait(cx, window, "message", |_, _| {
        find(dave.id, "in:inherit-policy from:alice")
            .iter()
            .any(|hit| hit.place.topic.as_ref() == Some(&topic))
    });
    act(cx, window, |window, cx| {
        window.click(("channel", QUIET), cx)
    });
    wait(cx, window, "composer", has("composer"));

    // this channel, from the text field
    let scope = |cx: &mut TestAppContext| {
        act(cx, window, |window, _| {
            let scope = window.try_find("search-scope")?;
            Some(scope.label()?.to_string())
        })
    };
    press(cx, window, "secondary-f");
    assert!(act(cx, window, has("search")));
    assert_eq!(scope(cx).unwrap(), "Only in #inherit-policy");
    assert_eq!(sidebar(cx, window).1, None);
    input(cx, window, "meeting");
    press(cx, window, "enter");
    let expected = find(dave.id, "meeting in:#inherit-policy");
    let (first, second) = (expected[0].message_id, expected[1].message_id);
    wait(cx, window, "hits", has(("hit", second)));
    let label = act(cx, window, |window, _| {
        window.find(("hit", first)).label().unwrap().to_string()
    });
    assert!(label.contains(" in inherit-policy, "), "{label}");

    // the keyboard opens the message in its place, and Back leads to the same list
    press(cx, window, "down");
    press(cx, window, "down");
    press(cx, window, "enter");
    assert!(!act(cx, window, has("search")));
    wait(cx, window, "message in place", has(("message", second)));
    assert_open(cx, window, quiet);
    press(cx, window, "secondary-[");
    assert!(act(cx, window, has(("hit", second))));

    // Escape closes the search and does nothing else
    press(cx, window, "escape");
    assert!(!act(cx, window, has("search")));
    assert_open(cx, window, quiet);
    assert!(is_quiet_unread(cx));
    input(cx, window, "typed");
    assert_eq!(written(cx, window), "typed", "the focus is back");
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");

    // everywhere, and a mistake is told
    press(cx, window, "secondary-g");
    assert_eq!(scope(cx), None);
    input(cx, window, "from:zoe");
    press(cx, window, "enter");
    wait(cx, window, "problem", |window, _| {
        let problem = window.try_find("search-problem");
        let text = problem.and_then(|problem| Some(problem.label()?.to_string()));
        text.is_some_and(|text| text.contains("nobody called “zoe”"))
    });
    // each search starts at the top of its list
    let with_links = "italic gone has:link";
    for text in ["deploy", with_links] {
        press(cx, window, "secondary-a");
        input(cx, window, text);
        press(cx, window, "enter");
        let hits = find(dave.id, text);
        assert!(hits.len() >= 15, "{text}");
        wait(cx, window, "top", has(("hit", hits[0].message_id)));
        press(cx, window, "down");
    }
    // more of them, with the keyboard alone
    press(cx, window, "secondary-a");
    input(cx, window, "from:me");
    press(cx, window, "enter");
    let query = SearchQuery {
        text: "from:me".into(),
        scope: None,
    };
    let page = |before| runtime.block_on(core.search(dave.id, &query, before));
    let first = page(None).unwrap();
    let next = page(first.next).unwrap().hits;
    let (next, after) = (next[0].message_id, next[1].message_id);
    wait(cx, window, "own", has(("hit", first.hits[0].message_id)));
    for _ in &first.hits {
        press(cx, window, "down");
    }
    wait(cx, window, "next page", |window, cx| {
        window.press("down", cx);
        window.render_frame(cx);
        window.try_find(("hit", next)).is_some()
    });
    // the button, after which the keys still work
    wait(cx, window, "button", |window, cx| {
        window.scroll("search", ScrollDelta::Pixels(point(px(0.), px(-9000.))), cx);
        window.render_frame(cx);
        window.try_find("more-hits").is_some()
    });
    act(cx, window, |window, cx| window.click("more-hits", cx));
    press(cx, window, "down");
    press(cx, window, "enter");
    wait(cx, window, "one of the next page", has(("message", after)));
    press(cx, window, "secondary-[");
    press(cx, window, "secondary-a");
    input(cx, window, with_links);
    press(cx, window, "enter");
    let first = find(dave.id, with_links)[0].message_id;
    wait(cx, window, "links again", has(("hit", first)));
    // a link in a message does not open the message
    let with_link = find(dave.id, with_links)[0].message_id;
    act(cx, window, |window, cx| {
        window.within(("hit", with_link)).click("spot-0-0", cx)
    });
    for _ in 0..500 {
        if cx.opened_url().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    assert_eq!(cx.opened_url().unwrap(), "https://zulip.com/");
    assert!(act(cx, window, has("search")));
    press(cx, window, "secondary-g"); // back in the text field
    press(cx, window, "secondary-a");
    input(cx, window, "from:bob has:image has:reaction in:general");
    press(cx, window, "enter");
    let picture = find(dave.id, "from:bob has:image has:reaction in:general")[0].message_id;
    wait(cx, window, "picture", has(("hit", picture)));
    act(cx, window, |window, cx| window.click(("hit", picture), cx));
    assert!(!act(cx, window, has("search")));
    wait(cx, window, "picture in place", has(("message", picture)));
    assert_open(cx, window, "general");

    // both keys also work inside the search
    press(cx, window, "secondary-g");
    // filters without typing them, and the search again later
    input(cx, window, "meeting");
    act(cx, window, |window, cx| window.click("filter-from", cx));
    wait(cx, window, "people", has(("place", 0usize)));
    input(cx, window, "alice");
    press(cx, window, "enter");
    let from_alice = find(dave.id, "meeting from:alice")[0].message_id;
    wait(cx, window, "from Alice", has(("hit", from_alice)));
    act(cx, window, |window, cx| window.click("filter-in", cx));
    wait(cx, window, "channels", has(("place", 0usize)));
    input(cx, window, "#inherit-policy");
    press(cx, window, "enter");
    let both = find(dave.id, "meeting from:alice in:#inherit-policy")[0].message_id;
    wait(cx, window, "from Alice in the channel", has(("hit", both)));
    // a click takes one away
    act(cx, window, |window, cx| window.click("filter-in", cx));
    wait(cx, window, "everywhere again", has(("hit", from_alice)));
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    wait(
        cx,
        window,
        "earlier searches",
        has(("recent-search", 0usize)),
    );
    act(cx, window, |window, cx| {
        window.click(("recent-search", 0usize), cx)
    });
    wait(cx, window, "the last one", has(("hit", from_alice)));
    assert_eq!(scope(cx), None);
    press(cx, window, "secondary-f");
    assert_eq!(scope(cx).unwrap(), "Only in #general");
    press(cx, window, "secondary-g");
    assert_eq!(scope(cx), None);

    for hit in find(alice.id, "in:inherit-policy from:me after:yesterday") {
        if hit.place.topic.as_ref() == Some(&topic) {
            let delete = core.delete_message(alice.id, hit.message_id);
            runtime.block_on(delete).unwrap();
        }
    }
}
