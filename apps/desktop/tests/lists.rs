//! Activity, Later, and Drafts & sent.

mod common;

use std::{prelude::v1::test, sync::Arc}; // not the one of gpui_kit

use common::{act, device, has, is_live, open_workspace, start, wait};
use gpui_kit::{
    test::{TestEventExt, TestQueryExt, TestWindowExt},
    *,
};
use tokio::runtime::Runtime;
use zooslack_core::{
    Account, Core,
    content::plain_text,
    vm::{self, MessageRow, Row, Timeline, TimelineStart, TimelineTarget},
};
use zooslack_desktop::accounts::Accounts;

/// `inherit-policy`.
const QUIET: u64 = 4;

fn channel() -> TimelineTarget {
    TimelineTarget::Topic {
        channel_id: QUIET,
        topic: String::new(),
    }
}

fn log_in(core: &Core, runtime: &Runtime, name: &str) -> Account {
    let name = format!("{name}@zooslack.test");
    let login = core.login_password(common::SERVER.into(), name, common::PASSWORD.into());
    runtime.block_on(login).unwrap()
}

fn show(cx: &mut TestAppContext, account: &Account) {
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(account, cx)));
}

/// Dave has the window, and Alice does her part without one.
fn sign_in(cx: &mut TestAppContext) -> (Arc<Core>, Runtime, [Account; 2], AnyWindowHandle) {
    let core = start(cx);
    let runtime = Runtime::new().unwrap();
    let accounts = ["alice", "dave"].map(|name| log_in(&core, &runtime, name));
    core.connect(accounts[0].id).unwrap();
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    show(cx, &accounts[1]);
    wait(cx, window, "sidebar", has(("channel", QUIET)));
    (core, runtime, accounts, window)
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

fn click(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    act(cx, window, |window, cx| window.click(id, cx));
}

/// In what is on the screen of `place`.
fn click_label(cx: &mut TestAppContext, window: AnyWindowHandle, place: &'static str, label: &str) {
    act(cx, window, |window, cx| {
        let at = window.within(place).find_by_label(label).bounds().center();
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
}

fn is_open(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    act(cx, window, |window, _| {
        window.find(id).selected() == Some(true)
    })
}

/// The label of the card with this text in the list on the screen.
fn card(window: &mut Window, text: &str) -> Option<String> {
    let all = window.within("cards").elements();
    let mut labels = all.iter().filter_map(|card| card.label());
    let label = labels.find(|label| label.contains(text))?;
    Some(label.to_string())
}

/// What is in the text field for messages.
fn written(cx: &mut TestAppContext, window: AnyWindowHandle) -> String {
    act(cx, window, |window, _| {
        let all = window.within("composer").elements();
        let mut texts = all.iter().filter_map(|e| e.value());
        texts.next().unwrap_or_default().to_string()
    })
}

fn find(timeline: &Timeline, rows: &mut Vec<Row>, text: &str) -> Option<MessageRow> {
    while let Ok(update) = timeline.updates().try_recv() {
        vm::apply(rows, update.diffs);
    }
    rows.iter().rev().find_map(|row| match row {
        Row::Message(row) if plain_text(&row.content) == text => Some(row.clone()),
        _ => None,
    })
}

fn now() -> String {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap();
    now.as_nanos().to_string()
}

#[gpui_kit::test]
fn live_activity_and_later(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let (core, runtime, [alice, dave], window) = sign_in(cx);
    let timeline = core.timeline(alice.id, channel(), TimelineStart::Newest);
    let (timeline, mut rows) = (timeline.unwrap(), vec![]);
    let now = now();
    let send = |account: i64, text: &str| {
        let composer = core.composer(account, channel()).unwrap();
        composer.edit(text);
        assert!(composer.send(false).unwrap());
    };

    // the key works from the text field too
    click(cx, window, ("channel", QUIET));
    wait(cx, window, "composer", has("composer"));
    press(cx, window, "secondary-shift-m");
    assert!(is_open(cx, window, "activity"));
    assert!(act(cx, window, has("messages")));
    wait(cx, window, "connection", |_, _| {
        find(&timeline, &mut rows, "");
        !rows.is_empty()
    });
    send(alice.id, &format!("@**Dave** look {now}"));
    let mut mention = 0;
    wait(cx, window, "mention", |_, _| {
        let row = find(&timeline, &mut rows, &format!("@Dave look {now}"));
        mention = row.map_or(0, |row| row.id);
        mention > 0
    });
    wait(cx, window, "mention in the list", has(("hit", mention)));
    wait(cx, window, "its number", |window, _| {
        let row = window.find("activity");
        row.label().unwrap().contains(" unread")
    });
    // it is among the unread ones and the mentions, but it is in no thread
    click(cx, window, "tab-unread-activity");
    wait(cx, window, "unread mention", has(("hit", mention)));
    click(cx, window, "tab-mentions");
    wait(cx, window, "mention", has(("hit", mention)));
    click(cx, window, "tab-all-activity");
    wait(cx, window, "mention in the list", has(("hit", mention)));

    // the list is no conversation
    press(cx, window, "secondary-f");
    assert!(act(cx, window, has("search")));
    assert!(!act(cx, window, has("search-scope")));
    press(cx, window, "escape");
    wait(cx, window, "list after search", has(("hit", mention)));

    // the keyboard opens it in its place, and Back leads to the list
    press(cx, window, "down");
    press(cx, window, "enter");
    wait(cx, window, "its place", has(("message", mention)));
    assert!(is_open(cx, window, ("channel", QUIET)));
    press(cx, window, "secondary-[");
    wait(cx, window, "list again", has(("hit", mention)));

    // a reaction to something of Dave, and the end of it
    let text = format!("mine {now}");
    send(dave.id, &text);
    let mut mine = 0;
    wait(cx, window, "own message", |_, _| {
        mine = find(&timeline, &mut rows, &text).map_or(0, |row| row.id);
        mine > 0
    });
    let react = core.add_reaction(alice.id, mine, "tada".into());
    runtime.block_on(react).unwrap();
    // in the feed of everything too
    wait(cx, window, "reaction in the feed", has(("hit", mine)));
    click(cx, window, "tab-reactions");
    wait(cx, window, "reaction", has(("hit", mine)));
    let mut reaction = None;
    wait(cx, window, "reaction for Alice", |_, _| {
        let row = find(&timeline, &mut rows, &text);
        reaction = row.and_then(|row| row.reactions.first().cloned());
        reaction.is_some()
    });
    let undo = core.toggle_reaction(alice.id, mine, reaction.unwrap());
    runtime.block_on(undo).unwrap();
    let mut is_there = has(("hit", mine));
    wait(cx, window, "end of it", |window, cx| !is_there(window, cx));

    // another account with the same list open must not get in the way below
    let carol = log_in(&core, &runtime, "carol");
    show(cx, &carol);
    let mut is_there = has("messages");
    wait(cx, window, "end of Dave's", |window, cx| {
        !is_there(window, cx)
    });
    wait(cx, window, "other sidebar", has("later"));
    click(cx, window, "later");
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.activate(dave.id, cx)));

    // saved somewhere else, removed here with the keyboard; then the keys still work
    click(cx, window, "later");
    let star = core.star_message(dave.id, mention, true);
    runtime.block_on(star).unwrap();
    wait(cx, window, "saved message", has(("unsave", mention)));
    for _ in 0..20 {
        let button = |window: &mut Window, _: &mut App| {
            window.find(("unsave", mention)).focused() == Some(true)
        };
        if act(cx, window, button) {
            break;
        }
        press(cx, window, "tab");
    }
    press(cx, window, "enter");
    let mut is_there = has(("hit", mention));
    wait(cx, window, "removal", |window, cx| !is_there(window, cx));
    press(cx, window, "secondary-shift-m");
    assert!(is_open(cx, window, "activity"));

    // a reminder from the menu of a message
    wait(cx, window, "mention", has(("hit", mention)));
    click(cx, window, ("hit", mention));
    wait(cx, window, "menu", |window, cx| {
        if window.try_find(("message", mention)).is_some() {
            window.hover(("message", mention), cx);
            window.render_frame(cx);
        }
        window.try_find(("more", mention)).is_some()
    });
    click(cx, window, ("more", mention));
    act(cx, window, |window, cx| {
        let menu = window.within("popup-menu");
        let entry = menu.find_by_label("Remind me about this");
        window.pointer_move(entry.bounds().center(), None, cx);
    });
    act(cx, window, |window, cx| {
        let at = window.find_by_label("In 1 hour").bounds().center();
        window.pointer_move(at, None, cx);
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    click(cx, window, "later");
    click(cx, window, "tab-reminders");
    wait(cx, window, "reminder", |window, _| {
        card(window, &now).is_some()
    });
    let reminder = act(cx, window, |window, _| card(window, &now).unwrap());
    click_label(cx, window, "cards", &reminder);
    wait(cx, window, "its message", has(("message", mention)));
    press(cx, window, "secondary-[");
    click(cx, window, "tab-reminders");
    wait(cx, window, "reminder again", |window, _| {
        card(window, &now).is_some()
    });
    click_label(cx, window, "cards", "Delete reminder");
    wait(cx, window, "end of the reminder", |window, _| {
        card(window, &now).is_none()
    });

    for id in [mention, mine] {
        runtime.block_on(core.delete_message(alice.id, id)).unwrap();
    }
}

#[gpui_kit::test]
fn live_drafts_and_scheduled_messages(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let (core, _runtime, [_, dave], window) = sign_in(cx);
    let text = format!("Later {}", now());
    let list = |cx: &mut TestAppContext, tab: &'static str| {
        click(cx, window, "outgoing");
        click(cx, window, tab);
    };
    let is_there = |window: &mut Window, _: &mut App| card(window, &text).is_some();
    let is_gone = |window: &mut Window, _: &mut App| card(window, &text).is_none();

    click(cx, window, ("channel", QUIET));
    wait(cx, window, "composer", has("composer"));
    act(cx, window, |window, cx| window.input(&text, cx));

    // a draft, which opens where it was written
    list(cx, "tab-drafts");
    wait(cx, window, "draft", is_there);
    let draft = act(cx, window, |window, _| card(window, &text).unwrap());
    assert!(draft.starts_with("To inherit-policy, "), "{draft}");
    wait(cx, window, "number of drafts", |window, _| {
        let row = window.find("outgoing");
        row.label().unwrap().contains(" draft")
    });
    click_label(cx, window, "cards", &draft);
    assert_eq!(written(cx, window), text);

    // sent later: the text field is empty only when the server has it
    let schedule = |cx: &mut TestAppContext, time: &str| {
        wait(cx, window, "button", |window, _| {
            window.find("schedule").label().unwrap() == "Send later"
        });
        click(cx, window, "schedule");
        click_label(cx, window, "popup-menu", time);
        wait(cx, window, "empty text field", |window, _| {
            let all = window.within("composer").elements();
            let mut texts = all.iter().filter_map(|e| e.value());
            texts.next().is_none_or(|text| text.is_empty())
        });
    };
    schedule(cx, "In 1 hour");
    list(cx, "tab-scheduled");
    wait(cx, window, "scheduled", is_there);
    let before = act(cx, window, |window, _| card(window, &text));
    let updates = core.scheduled_messages(dave.id).unwrap();
    let mut rows = vec![];
    vm::apply(&mut rows, updates.recv_blocking().unwrap());
    let id = rows.iter().find(|row| row.text == text).unwrap().id;
    click(cx, window, ("change-time", id));
    click_label(cx, window, "popup-menu", "In 3 hours");
    wait(cx, window, "new time", |window, _| {
        let card = card(window, &text);
        card.is_some() && card != before
    });

    // any other time, with the keyboard: tomorrow at nine, a day and a quarter later
    click(cx, window, ("change-time", id));
    click_label(cx, window, "popup-menu", "Choose a time…");
    for key in ["down", "right", "tab", "enter"] {
        press(cx, window, key);
    }
    wait(cx, window, "chosen time", |window, _| {
        card(window, &text).is_some_and(|card| card.contains(", 9:15 AM, to "))
    });

    // editing makes it a draft again
    click(cx, window, ("edit-scheduled", id));
    assert_eq!(written(cx, window), text);
    list(cx, "tab-scheduled");
    wait(cx, window, "end of it", is_gone);

    // once more, and away with it: first asks
    click(cx, window, ("channel", QUIET));
    assert_eq!(written(cx, window), text);
    schedule(cx, "Tomorrow at 9:00 AM");
    list(cx, "tab-scheduled");
    wait(cx, window, "scheduled again", is_there);
    let label = act(cx, window, |window, _| card(window, &text).unwrap());
    assert!(label.starts_with("Tomorrow, 9:00 AM, to "), "{label}");
    click_label(cx, window, "cards", "Delete");
    press(cx, window, "escape");
    assert!(act(cx, window, is_there));
    click_label(cx, window, "cards", "Delete");
    press(cx, window, "tab"); // from Cancel
    press(cx, window, "enter");
    wait(cx, window, "deletion", is_gone);

    // a draft too, and the keys still work after its button is gone
    click(cx, window, ("channel", QUIET));
    act(cx, window, |window, cx| window.input(&text, cx));
    list(cx, "tab-drafts");
    wait(cx, window, "draft again", is_there);
    click_label(cx, window, "cards", "Delete draft");
    press(cx, window, "tab");
    press(cx, window, "enter");
    wait(cx, window, "deletion of the draft", is_gone);
    press(cx, window, "secondary-shift-m");
    assert!(is_open(cx, window, "activity"));
    click(cx, window, ("channel", QUIET));
    assert_eq!(written(cx, window), "");
}

/// Erin writes here and with another app. Only for her does the server keep drafts.
#[gpui_kit::test]
fn live_drafts_of_two_apps(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let (other, runtime) = (device(), Runtime::new().unwrap());
    let there = log_in(&other, &runtime, "erin").id;
    let _states = other.connect(there).unwrap();
    let here = log_in(&core, &runtime, "erin");
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    show(cx, &here);
    let general = TimelineTarget::Topic {
        channel_id: 3,
        topic: String::new(),
    };
    wait(cx, window, "sidebar", has(("channel", 3u64)));
    let now = now();
    let [one, two, theirs] = ["one", "two", "theirs"].map(|word| format!("{word} {now}"));
    let composer = other.composer(there, general).unwrap();

    // theirs shows up here
    composer.edit(&one);
    click(cx, window, "outgoing");
    wait(cx, window, "draft", |window, _| {
        card(window, &one).is_some()
    });
    let label = act(cx, window, |window, _| card(window, &one).unwrap());
    click_label(cx, window, "cards", &label);
    assert_eq!(written(cx, window), one);

    // also in the open text field
    composer.edit(&two);
    let shows = |window: &mut Window, text: &str| {
        let all = window.within("composer").elements();
        all.iter()
            .any(|e| e.value().is_some_and(|value| value == text))
    };
    wait(cx, window, "change", |window, _| shows(window, &two));

    // both change it: now there are two, and opening theirs brings them together
    // (not in the same moment, for which the server has no protection)
    composer.edit(&theirs);
    std::thread::sleep(std::time::Duration::from_secs(1));
    act(cx, window, |window, cx| window.input(" mine", cx));
    let mine = format!("{two} mine");
    click(cx, window, "outgoing");
    wait(cx, window, "two drafts", |window, _| {
        card(window, &mine).is_some() && card(window, &theirs).is_some()
    });
    let label = act(cx, window, |window, _| card(window, &theirs).unwrap());
    click_label(cx, window, "cards", &label);
    let both = format!("{mine}\n\n{theirs}");
    wait(cx, window, "both texts", |window, _| shows(window, &both));
    click(cx, window, "outgoing");
    wait(cx, window, "one draft", |window, _| {
        let all = window.within("cards").elements();
        let labels = all.iter().filter_map(|card| card.label());
        labels.filter(|label| label.contains(&now)).count() == 1
    });

    // deleted everywhere
    let drafts = other.drafts(there).unwrap();
    let mut rows = vec![];
    let mut text = || {
        while let Ok(diffs) = drafts.try_recv() {
            vm::apply(&mut rows, diffs);
        }
        let texts = rows.iter().map(|row: &vm::DraftRow| row.text.clone());
        texts.collect::<Vec<_>>()
    };
    wait(cx, window, "both texts there", |_, _| {
        text() == [both.clone()]
    });
    click_label(cx, window, "cards", "Delete draft");
    press(cx, window, "tab");
    press(cx, window, "enter");
    wait(cx, window, "deletion there", |_, _| text().is_empty());
}

#[gpui_kit::test]
fn live_notifications(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let (core, _runtime, [alice, dave], window) = sign_in(cx);
    let timeline = core.timeline(alice.id, channel(), TimelineStart::Newest);
    let (timeline, mut rows) = (timeline.unwrap(), vec![]);
    wait(cx, window, "connection", |_, _| {
        find(&timeline, &mut rows, "");
        !rows.is_empty()
    });
    let mut say = |cx: &mut TestAppContext, text: String| {
        let composer = core.composer(alice.id, channel()).unwrap();
        composer.edit(&format!("@**Dave** {text}"));
        assert!(composer.send(false).unwrap());
        let mut id = 0;
        wait(cx, window, "message", |_, _| {
            let row = find(&timeline, &mut rows, &format!("@Dave {text}"));
            id = row.map_or(0, |row| row.id);
            id > 0
        });
        id
    };
    // tests run at the same time, so there can be notices of others
    let banner = |cx: &mut TestAppContext, id: u64| {
        let tag = format!("{}:{id}", dave.id);
        let shown = cx.shown_system_notifications();
        shown.into_iter().find(|banner| banner.tag == tag)
    };
    let now = now();

    // quiet while the person is here, and while they do not want to be disturbed
    act(cx, window, |window, _| window.activate_window());
    let quiet = say(cx, format!("quiet {now}"));
    wait(cx, window, "unread mention", |window, _| {
        let row = window.find("activity");
        row.label().unwrap().contains(" unread")
    });
    VisualTestContext::from_window(window, cx).deactivate_window();
    let later = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64 + 600;
    core.pause_notifications(Some(later)).unwrap();
    let paused = say(cx, format!("paused {now}"));
    // the next banner comes after these, so they had their chance
    std::thread::sleep(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    core.pause_notifications(None).unwrap();
    let loud = say(cx, format!("loud {now}"));
    let mut found = None;
    for _ in 0..500 {
        cx.run_until_parked();
        found = banner(cx, loud);
        if found.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let found = found.expect("no banner");
    assert_eq!(found.title, "Alice in #inherit-policy");
    assert_eq!(found.body, format!("@Dave loud {now}"));
    assert_eq!((banner(cx, quiet), banner(cx, paused)), (None, None));

    // another organization is on the screen, or nothing at all
    show(cx, &alice);
    cx.run_until_parked();
    let click = |cx: &mut TestAppContext| {
        cx.simulate_system_notification_response(SystemNotificationResponse {
            tag: found.tag.clone(),
            action_id: None,
        });
        cx.run_until_parked();
    };
    click(cx);
    wait(cx, window, "the message", has(("message", loud)));
    let active = cx.update(|cx| Accounts::global(cx).read(cx).active().unwrap().id);
    assert_eq!(active, dave.id);

    let _ = window.update(cx, |_, window, _| window.remove_window());
    cx.run_until_parked();
    click(cx);
    let window = cx.windows()[0];
    wait(cx, window, "the message again", has(("message", loud)));
}
