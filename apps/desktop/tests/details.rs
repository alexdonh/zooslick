//! Polls, who read a message, and how it was before.

mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, device, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::*, *};
use tokio::runtime::Runtime;
use zooslick_core::{
    content::plain_text,
    vm::{self, MessageRow, Poll, Row, TimelineStart, TimelineTarget},
};
use zooslick_desktop::accounts::Accounts;

fn press_at(window: &mut Window, at: Point<Pixels>, cx: &mut App) {
    window.pointer_move(at, None, cx);
    window.pointer_down(at, MouseButton::Left, cx);
    window.pointer_up(at, MouseButton::Left, cx);
}

/// Bob has the window, and Alice another device.
#[gpui_kit::test]
fn live_message_details(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let (core, phone) = (start(cx), device());
    let [bob, alice] = [(&core, "bob"), (&phone, "alice")].map(|(core, name)| {
        let email = format!("{name}@zooslick.test");
        let login = core.login_password(common::SERVER.into(), email, common::PASSWORD.into());
        let account = runtime.block_on(login).unwrap();
        core.connect(account.id).unwrap();
        account
    });
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    // only an active window marks messages as read
    act(cx, window, |window, _| window.activate_window());
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&bob, cx)));
    wait(cx, window, "everyone connected", |window, _| {
        window.try_find("me").is_some() && phone.me(alice.id).is_ok()
    });

    let to_bob = TimelineTarget::Dm {
        user_ids: vec![bob.user_id],
    };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let timeline = phone.timeline(alice.id, to_bob.clone(), TimelineStart::Newest);
    let (timeline, mut rows) = (timeline.unwrap(), vec![]);
    // as Alice sees it
    let mut find = |cx: &mut TestAppContext, what: &str, is_it: &dyn Fn(&MessageRow) -> bool| {
        let mut found = None;
        wait(cx, window, what, |_, _| {
            while let Ok(update) = timeline.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            found = rows.iter().rev().find_map(|row| match row {
                Row::Message(row) if is_it(row) => Some(row.clone()),
                _ => None,
            });
            found.is_some()
        });
        found.unwrap()
    };
    let is_poll = |row: &MessageRow, done: &dyn Fn(&Poll) -> bool| {
        let poll = row.poll.as_ref();
        poll.is_some_and(|poll| poll.question.ends_with(&now.to_string()) && done(poll))
    };
    let click = |cx: &mut TestAppContext, id: ElementId| {
        act(cx, window, |window, cx| window.click(id, cx));
    };
    let named = |name: String| ElementId::Name(name.into());

    // else it opens at what an earlier run left unread
    let to_alice = TimelineTarget::Dm {
        user_ids: vec![alice.user_id],
    };
    runtime
        .block_on(core.mark_read(bob.id, Some(to_alice)))
        .unwrap();

    // a poll, with votes in both directions
    let poll = format!("/poll Lunch {now}\nPho\nPizza");
    phone.send_message(alice.id, to_bob.clone(), poll).unwrap();
    let id = find(cx, "poll of Alice", &|row| {
        is_poll(row, &|poll| poll.options.len() == 2)
    })
    .id;
    let dm = named(format!("dm-{:?}", [alice.user_id]));
    wait(cx, window, "conversation", has(dm.clone()));
    click(cx, dm);
    let vote = |index: usize| named(format!("vote-{id}-{index}"));
    wait(cx, window, "poll", has(vote(1)));
    click(cx, vote(1));
    let row = find(cx, "vote of Bob", &|row| {
        is_poll(row, &|poll| poll.options[1].voters == ["Bob"])
    });
    let pizza = row.poll.unwrap().options[1].clone();
    assert!(!pizza.mine);
    runtime.block_on(phone.vote(alice.id, id, pizza)).unwrap();
    wait(cx, window, "vote of Alice", |window, _| {
        window.find(vote(1)).label() == Some("Pizza, 2")
    });
    click(cx, vote(1));
    find(cx, "one vote less", &|row| {
        is_poll(row, &|poll| poll.options[1].voters == ["Alice"])
    });

    // only its author changes the question
    assert!(!act(cx, window, has(named(format!("edit-question-{id}")))));
    click(cx, named(format!("add-option-{id}")));
    act(cx, window, |window, cx| {
        window.input("Pho", cx);
        window.press("enter", cx);
    });
    assert!(act(cx, window, has("poll-input")), "there already");
    act(cx, window, |window, cx| {
        window.press("secondary-a", cx);
        window.input("Rice", cx);
        window.press("enter", cx);
    });
    find(cx, "new option", &|row| {
        is_poll(row, &|poll| {
            poll.options.last().is_some_and(|o| o.text == "Rice")
        })
    });
    wait(cx, window, "new option", has(vote(2)));
    assert!(!act(cx, window, has("poll-input")));

    // Bob has read what Alice wrote and changed
    let first = format!("first {now}");
    phone.send_message(alice.id, to_bob, first.clone()).unwrap();
    let id = find(cx, "message", &|row| plain_text(&row.content) == first).id;
    let second = format!("second {now}");
    runtime
        .block_on(phone.edit_message(alice.id, id, second.clone()))
        .unwrap();
    wait(cx, window, "edited message", |window, _| {
        let row = window.try_find(("message", id));
        row.is_some_and(|row| row.label().is_some_and(|l| l.contains(&second)))
    });
    let start = std::time::Instant::now();
    loop {
        let readers = runtime.block_on(phone.readers(alice.id, id)).unwrap();
        if readers.iter().any(|reader| reader.id == bob.user_id) {
            break;
        }
        assert!(start.elapsed().as_secs() < 20, "not read");
        act(cx, window, |_, _| {});
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let menu = |cx: &mut TestAppContext, label: &str| {
        act(cx, window, |window, cx| {
            window.hover(("message", id), cx);
        });
        click(cx, ("more", id).into());
        wait(cx, window, label, |window, _| {
            window.try_find_by_label(label).is_some()
        });
        act(cx, window, |window, cx| {
            let place = window.find_by_label(label).bounds().center();
            press_at(window, place, cx);
        });
    };
    menu(cx, "Edit history…");
    wait(cx, window, "history", has(("version", 1usize)));
    let title = act(cx, window, |window, _| {
        let row = window.find(("version", 1usize));
        row.label().unwrap().to_owned()
    });
    assert!(title.starts_with("Edited by Alice, "), "{title}");
    act(cx, window, |window, cx| window.press("escape", cx));
    wait(cx, window, "no dialog", |window, _| {
        window.try_find("message-details").is_none()
    });
    menu(cx, "Read by…");
    // Alice wrote it, and Bob is the one other person here
    wait(cx, window, "readers", has(("reader", bob.user_id)));
    assert!(!act(cx, window, has(("reader", alice.user_id))));
}

#[gpui_kit::test]
fn live_todo_list_syncs_between_two_clients(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let (core, phone) = (start(cx), device());
    let [bob, alice] = [(&core, "bob"), (&phone, "alice")].map(|(core, name)| {
        let email = format!("{name}@zooslick.test");
        let login = core.login_password(common::SERVER.into(), email, common::PASSWORD.into());
        let account = runtime.block_on(login).unwrap();
        core.connect(account.id).unwrap();
        account
    });
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    act(cx, window, |window, _| window.activate_window());
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&bob, cx)));
    wait(cx, window, "everyone connected", |window, _| {
        window.try_find("me").is_some() && phone.me(alice.id).is_ok()
    });

    let to_bob = TimelineTarget::Dm {
        user_ids: vec![bob.user_id],
    };
    let to_alice = TimelineTarget::Dm {
        user_ids: vec![alice.user_id],
    };
    runtime
        .block_on(core.mark_read(bob.id, Some(to_alice)))
        .unwrap();

    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let timeline = phone
        .timeline(alice.id, to_bob.clone(), TimelineStart::Newest)
        .unwrap();
    let mut rows = vec![];
    let mut find = |cx: &mut TestAppContext, what: &str, pred: &dyn Fn(&vm::TodoList) -> bool| {
        let mut found = None;
        wait(cx, window, what, |_, _| {
            while let Ok(update) = timeline.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            found = rows.iter().rev().find_map(|row| match row {
                Row::Message(row)
                    if row
                        .todo
                        .as_ref()
                        .is_some_and(|t| t.title.ends_with(&now.to_string()) && pred(t)) =>
                {
                    Some(row.clone())
                }
                _ => None,
            });
            found.is_some()
        });
        found.unwrap()
    };

    let msg = format!("/todo Checklist {now}\nBuild: release\nShip");
    phone.send_message(alice.id, to_bob, msg).unwrap();
    let id = find(cx, "todo sent", &|t| t.tasks.len() == 2).id;

    let named = |name: String| ElementId::Name(name.into());
    let click = |cx: &mut TestAppContext, id: ElementId| {
        act(cx, window, |window, cx| window.click(id, cx));
    };
    let dm = named(format!("dm-{:?}", [alice.user_id]));
    wait(cx, window, "dm row", has(dm.clone()));
    click(cx, dm);

    let task0 = named(format!("todo-task-{id}-0"));
    let task1 = named(format!("todo-task-{id}-1"));
    wait(cx, window, "todo rendered", has(task0.clone()));

    // Bob ticks task 0 in the UI -> Alice sees it completed live
    click(cx, task0.clone());
    find(cx, "alice sees bob tick", &|t| t.tasks[0].completed);

    // Alice ticks task 1 via core -> Bob sees it completed in UI
    runtime
        .block_on(phone.toggle_todo(alice.id, id, "1,canned".into()))
        .unwrap();
    wait(cx, window, "bob sees alice tick", |window, _| {
        window.find(task1.clone()).label() == Some("Ship, completed")
    });

    // Bob adds a new task via UI -> Alice sees it live
    click(cx, named(format!("add-task-{id}")));
    wait(cx, window, "todo input", has("todo-input"));
    act(cx, window, |window, cx| {
        window.input("Celebrate", cx);
        window.press("enter", cx);
    });
    find(cx, "alice sees new task", &|t| {
        t.tasks.last().is_some_and(|task| task.task == "Celebrate")
    });
}
