//! Finding, making and changing channels.

mod common;

use std::{prelude::v1::test, sync::Arc}; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use tokio::runtime::Runtime;
use zooslick_core::{
    Account, Core,
    vm::{ChannelDetails, ChannelLevel},
};
use zooslick_desktop::accounts::Accounts;

/// `inherit-policy`.
const QUIET: u64 = 4;

/// `me` has the window, and Alice looks on without one.
fn sign_in(
    cx: &mut TestAppContext,
    me: &str,
) -> (Arc<Core>, Runtime, [Account; 2], AnyWindowHandle) {
    let core = start(cx);
    let runtime = Runtime::new().unwrap();
    let accounts = ["alice", me].map(|name| {
        let name = format!("{name}@zooslick.test");
        let login = core.login_password(common::SERVER.into(), name, common::PASSWORD.into());
        runtime.block_on(login).unwrap()
    });
    core.connect(accounts[0].id).unwrap();
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&accounts[1], cx)));
    wait(cx, window, "sidebar", has("browse"));
    (core, runtime, accounts, window)
}

fn click(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    act(cx, window, |window, cx| window.click(id, cx));
}

fn confirm(cx: &mut TestAppContext, window: AnyWindowHandle) {
    wait(cx, window, "question", has("ok"));
    click(cx, window, "ok");
}

fn type_in(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str, text: &str) {
    act(cx, window, |window, cx| {
        window.click(id, cx);
        window.press("secondary-a", cx);
        window.input(text, cx);
    });
}

#[gpui_kit::test]
fn live_channels(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let (core, runtime, [alice, bob], window) = sign_in(cx, "bob");
    wait(cx, window, "alice", |_, _| {
        core.people_among(alice.id, &[], "").is_ok()
    });
    let person = |name: &str| core.people_beside(alice.id, &[], name).unwrap()[0].id;
    let (bob_id, carol_id) = (person("bob"), person("carol"));
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let (first, second) = (format!("ui {now}"), format!("ui new {now}"));

    // the key works from everywhere
    act(cx, window, |window, cx| {
        window.press("secondary-shift-l", cx)
    });
    wait(cx, window, "browse", has("browse-channels"));
    click(cx, window, "create-channel");
    wait(cx, window, "form", has("new-channel"));
    let is_ready = |cx: &mut TestAppContext, id: &'static str| {
        act(cx, window, |window, _| {
            window.find(id).disabled() != Some(true)
        })
    };
    assert!(!is_ready(cx, "create"));
    type_in(cx, window, "channel-name", "General");
    let problem = act(cx, window, |window, _| {
        window.find("problem").label().map(str::to_owned)
    });
    assert!(!problem.unwrap().is_empty());
    assert!(!is_ready(cx, "create"));
    type_in(cx, window, "channel-name", &first);
    type_in(cx, window, "channel-description", "made by a *test*");
    click(cx, window, "create");
    wait(cx, window, "new channel", has("channel-details"));

    let seen = |core: &Core| {
        let found = core.find_channels(alice.id, &now.to_string()).ok()?;
        core.channel_details(alice.id, found.first()?.id).ok()
    };
    let check = |cx: &mut TestAppContext, what: &str, done: &dyn Fn(&ChannelDetails) -> bool| {
        wait(cx, window, what, |_, _| {
            seen(&core).is_some_and(|c| done(&c))
        });
    };
    check(cx, "channel for Alice", &|c| {
        c.name == first && c.description_source == "made by a *test*" && c.members == 1
    });
    let id = seen(&core).unwrap().id;
    let mine = |what: &str, cx: &mut TestAppContext, done: &dyn Fn(&ChannelDetails) -> bool| {
        wait(cx, window, what, |_, _| {
            core.channel_details(bob.id, id).is_ok_and(|c| done(&c))
        });
    };

    wait(cx, window, "header", |window, _| {
        window.find("timeline-header").label() == Some(&*first)
    });
    click(cx, window, "channel-details");
    wait(cx, window, "details", has("channel-details-view"));
    for (button, level) in [
        ("level-all", ChannelLevel::All),
        ("level-muted", ChannelLevel::Muted),
        ("level-mentions", ChannelLevel::Mentions),
    ] {
        click(cx, window, button);
        mine(button, cx, &|c| c.level == Some(level));
    }
    click(cx, window, "star-channel");
    mine("star", cx, &|c| c.is_starred);

    click(cx, window, "edit-channel");
    type_in(cx, window, "channel-name", &second);
    click(cx, window, "save-channel");
    check(cx, "new name", &|c| c.name == second);
    // also where the channel is open
    wait(cx, window, "new header", |window, _| {
        window.find("timeline-header").label() == Some(&*second)
    });

    click(cx, window, "tab-members");
    wait(cx, window, "members", has(("person", bob_id)));
    click(cx, window, "add-people");
    type_in(cx, window, "find-people", "carol");
    wait(cx, window, "carol", has(("add", carol_id)));
    click(cx, window, ("add", carol_id));
    check(cx, "carol in it", &|c| c.members == 2);
    // no longer one to add
    wait(cx, window, "list without carol", |window, _| {
        window.try_find(("add", carol_id)).is_none()
    });
    click(cx, window, "done-adding");
    wait(cx, window, "carol", has(("remove", carol_id)));
    click(cx, window, ("remove", carol_id));
    check(cx, "carol out again", &|c| c.members == 1);

    click(cx, window, "tab-about");
    click(cx, window, "change-privacy");
    confirm(cx, window);
    check(cx, "private", &|c| c.is_private);
    click(cx, window, "change-privacy");
    confirm(cx, window);
    check(cx, "public", &|c| !c.is_private);
    click(cx, window, "leave-channel");
    check(cx, "nobody in it", &|c| c.members == 0);
    wait(cx, window, "join", has("join-channel"));
    click(cx, window, "join-channel");
    check(cx, "bob back", &|c| c.members == 1);

    wait(cx, window, "archive", has("archive-channel"));
    click(cx, window, "archive-channel");
    confirm(cx, window);
    wait(cx, window, "end", |window, _| {
        seen(&core).is_none()
            && window.try_find("channel-details-view").is_none()
            && window.try_find("timeline-header").is_none()
    });
    drop(runtime);
}

#[gpui_kit::test]
fn live_a_guest_sees_why_not(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let (.., window) = sign_in(cx, "dave");
    click(cx, window, ("channel", QUIET));
    wait(cx, window, "channel", has("channel-details"));
    click(cx, window, "channel-details");
    wait(cx, window, "details", has("channel-details-view"));
    // the reasons are tested in the core
    for id in ["edit-channel", "change-privacy", "archive-channel"] {
        let disabled = act(cx, window, |window, _| window.find(id).disabled());
        assert_eq!(disabled, Some(true), "{id}");
    }
}
