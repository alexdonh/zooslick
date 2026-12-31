//! Quoting, forwarding, moving, reporting and shortening messages.

mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, device, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::*, *};
use tokio::runtime::Runtime;
use zooslack_core::{
    content::plain_text,
    vm::{self, MessageRow, Row, TimelineStart, TimelineTarget},
};
use zooslack_desktop::accounts::Accounts;

fn topic(name: &str) -> TimelineTarget {
    TimelineTarget::Topic {
        channel_id: 3,
        topic: name.into(),
    }
}

/// Alice has the window, and Bob another device.
#[gpui_kit::test]
fn live_message_actions(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let (core, phone) = (start(cx), device());
    let [alice, bob] = [(&core, "alice"), (&phone, "bob")].map(|(core, name)| {
        let email = format!("{name}@zooslack.test");
        let login = core.login_password(common::SERVER.into(), email, common::PASSWORD.into());
        let account = runtime.block_on(login).unwrap();
        core.connect(account.id).unwrap();
        account
    });
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    act(cx, window, |window, _| window.activate_window());
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&alice, cx)));
    wait(cx, window, "everyone connected", |window, _| {
        window.try_find("me").is_some() && phone.me(bob.id).is_ok()
    });
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    // as Bob sees it
    let find = |cx: &mut TestAppContext, target: &TimelineTarget, text: &str| -> MessageRow {
        let timeline = phone.timeline(bob.id, target.clone(), TimelineStart::Newest);
        let (timeline, mut rows, mut found) = (timeline.unwrap(), vec![], None);
        wait(cx, window, text, |_, _| {
            while let Ok(update) = timeline.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            found = rows.iter().rev().find_map(|row| match row {
                Row::Message(row) if plain_text(&row.content).contains(text) => Some(row.clone()),
                _ => None,
            });
            found.is_some()
        });
        found.unwrap()
    };
    let click = |cx: &mut TestAppContext, id: ElementId| {
        act(cx, window, |window, cx| window.click(id, cx));
    };
    let press_at = |cx: &mut TestAppContext, at: Point<Pixels>| {
        act(cx, window, |window, cx| {
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
    };
    let menu = |cx: &mut TestAppContext, id: u64, entry: &str| {
        act(cx, window, |window, cx| window.hover(("message", id), cx));
        act(cx, window, |window, cx| window.click(("more", id), cx));
        let at = act(cx, window, |window, _| {
            let menu = window.within("popup-menu");
            menu.find_by_label(entry).bounds().center()
        });
        press_at(cx, at);
    };
    // what the composer quotes
    let quoted = |cx: &mut TestAppContext, what: &str| {
        let mut quoted = String::new();
        wait(cx, window, what, |window, _| {
            let all = window.within("composer").elements();
            let mut texts = all.iter().filter_map(|e| e.value());
            let text = texts.find_map(|text| text.split_once("```quote\n"));
            quoted = text.map_or(String::new(), |(_, text)| {
                text.split("\n```").next().unwrap().into()
            });
            !quoted.is_empty()
        });
        quoted
    };

    let to_alice = TimelineTarget::Dm {
        user_ids: vec![alice.user_id],
    };
    let to_bob = TimelineTarget::Dm {
        user_ids: vec![bob.user_id],
    };
    let word = format!("word{now}");
    let lines: Vec<_> = (0..60).map(|i| format!("line {i}")).collect();
    let long = format!("long{now}\n{}", lines.join("\n"));
    for text in [&long, &word] {
        phone
            .send_message(bob.id, to_alice.clone(), text.clone())
            .unwrap();
        find(cx, &to_alice, text.lines().next().unwrap());
    }
    let long = find(cx, &to_alice, &format!("long{now}")).id;
    let short = find(cx, &to_alice, &word).id;
    // so that it opens at the end
    runtime
        .block_on(core.mark_read(alice.id, Some(to_bob)))
        .unwrap();
    let dm = ElementId::Name(format!("dm-{:?}", [bob.user_id]).into());
    wait(cx, window, "conversation", has(dm.clone()));
    click(cx, dm);
    wait(cx, window, "short message", has(("message", short)));

    // what is too tall is cut off
    wait(cx, window, "button for more", has(("show-more", long)));
    assert!(!act(cx, window, has(("show-more", short))));
    let height = |cx: &mut TestAppContext, id: u64| {
        act(cx, window, |window, _| {
            window.find(("message", id)).bounds().size.height
        })
    };
    let cut = height(cx, long);
    assert!(cut < px(700.), "{cut:?}");
    menu(cx, short, "Collapse");
    wait(cx, window, "collapsed message", has(("show-more", short)));
    click(cx, ("show-more", short).into());
    wait(cx, window, "message in full", |window, _| {
        window.try_find(("show-more", short)).is_none()
    });

    menu(cx, short, "View source…");
    wait(cx, window, "source", has("message-details"));
    act(cx, window, |window, cx| window.press("escape", cx));
    wait(cx, window, "end of the source", |window, _| {
        window.try_find("message-details").is_none()
    });

    menu(cx, short, "Report…");
    wait(cx, window, "report", has("report"));
    click(cx, "reason-other".into());
    let sends = |window: &mut Window| window.find("send-report").disabled();
    assert_eq!(act(cx, window, |window, _| sends(window)), Some(true));
    click(cx, "reason-spam".into());
    click(cx, "send-report".into());
    wait(cx, window, "end of the report", |window, _| {
        window.try_find("report").is_none()
    });

    // a part of it, chosen with the mouse
    let bounds = act(cx, window, |window, _| {
        window.find(("message", short)).bounds()
    });
    act(cx, window, |window, cx| {
        let y = bounds.bottom() - px(12.);
        let (from, to) = (bounds.left() + px(64.), bounds.left() + px(90.));
        window.pointer_move(point(from, y), None, cx);
        window.pointer_down(point(from, y), MouseButton::Left, cx);
        window.pointer_move(point(to, y), Some(MouseButton::Left), cx);
        window.pointer_up(point(to, y), MouseButton::Left, cx);
    });
    menu(cx, short, "Quote selection");
    let part = quoted(cx, "quoted part");
    assert!(word.contains(&part) && part.len() < word.len(), "{part}");
    act(cx, window, |window, cx| window.press("secondary-a", cx));
    act(cx, window, |window, cx| window.press("backspace", cx));

    menu(cx, short, "Quote");
    assert_eq!(quoted(cx, "quote"), word);
    act(cx, window, |window, cx| {
        window.input(&format!("answer{now}"), cx)
    });
    act(cx, window, |window, cx| window.press("enter", cx));
    let answer = find(cx, &to_alice, &format!("answer{now}"));
    let text = plain_text(&answer.content);
    assert_eq!(text, format!("Bob said:\n{word}\nanswer{now}"));

    menu(cx, short, "Forward…");
    wait(cx, window, "places", has("switcher"));
    act(cx, window, |window, cx| window.input("#general", cx));
    act(cx, window, |window, cx| window.press("enter", cx));
    wait(cx, window, "comment", has("forward"));
    act(cx, window, |window, cx| {
        window.input(&format!("look{now}"), cx)
    });
    act(cx, window, |window, cx| window.press("enter", cx));
    let forwarded = find(cx, &topic(""), &format!("look{now}"));
    assert!(plain_text(&forwarded.content).contains(&word));
    // it leads there
    let id = forwarded.id;
    wait(cx, window, "forwarded message", has(("message", id)));

    menu(cx, id, "Move to…");
    wait(cx, window, "move", has("move"));
    act(cx, window, |window, cx| {
        window.input(&format!("moved {now}"), cx)
    });
    act(cx, window, |window, cx| window.press("enter", cx));
    let moved = find(cx, &topic(&format!("moved {now}")), &word);
    assert_eq!(moved.id, id);
    wait(cx, window, "end of the dialog", |window, _| {
        window.try_find("move").is_none()
    });

    // far away and back; the messages of today can fill the screen
    let day = |window: &mut Window| {
        window.elements().into_iter().rfind(|element| {
            let last = element.path().last();
            matches!(last, Some(ElementId::NamedInteger(name, _)) if name.as_ref() == "jump")
        })
    };
    for _ in 0..2000 {
        let is_open = act(cx, window, |window, cx| {
            let label = Some("The very beginning");
            if window.elements().iter().any(|e| e.label() == label) {
                return true;
            }
            match day(window).map(|day| day.bounds().center()) {
                Some(at) => {
                    window.pointer_move(at, None, cx);
                    window.pointer_down(at, MouseButton::Left, cx);
                    window.pointer_up(at, MouseButton::Left, cx);
                }
                None => {
                    // less than what is on screen, to pass no day
                    let up = ScrollDelta::Pixels(point(px(0.), px(550.)));
                    window.scroll("timeline", up, cx);
                }
            }
            false
        });
        if is_open {
            break;
        }
        // older ones load, and can move the day away from the pointer
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let at = act(cx, window, |window, _| {
        window.find_by_label("The very beginning").bounds().center()
    });
    press_at(cx, at);
    let first = runtime
        .block_on(core.message_at(alice.id, &topic(""), None))
        .unwrap()
        .unwrap();
    wait(cx, window, "first message", has(("message", first)));
    assert!(!act(cx, window, has(("message", id))));
    click(cx, "newest".into());
    wait(cx, window, "newest message", has(("message", id)));
}
