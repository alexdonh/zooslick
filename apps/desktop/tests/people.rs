//! Profiles, status, presence, groups and new direct messages.

mod common;

use std::{prelude::v1::test, sync::Arc}; // not the one of gpui_kit

use common::{act, device, has, is_live, open_workspace, start, wait};
use gpui_kit::{
    test::{TestQueryExt, TestWindowExt},
    *,
};
use tokio::runtime::Runtime;
use zoolip_core::{
    Core,
    content::plain_text,
    vm::{self, Availability, PersonRow, Row, TimelineStart, TimelineTarget},
};
use zoolip_desktop::accounts::Accounts;

/// Someone on a device of their own.
struct Client {
    core: Arc<Core>,
    account: i64,
    id: u64,
}

impl Client {
    fn new(runtime: &Runtime, core: Arc<Core>, name: &str) -> Self {
        let email = format!("{name}@zoolip.test");
        let login = core.login_password(common::SERVER.into(), email, common::PASSWORD.into());
        let account = runtime.block_on(login).unwrap();
        core.connect(account.id).unwrap();
        Self {
            core,
            account: account.id,
            id: account.user_id,
        }
    }

    fn see(&self, id: u64) -> Option<PersonRow> {
        Some(self.core.profile(self.account, id).ok()?.person)
    }
}

fn click(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    act(cx, window, |window, cx| window.click(id, cx));
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

fn wait_label(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    id: impl Into<ElementId>,
    what: &str,
    is_it: impl Fn(&str) -> bool,
) {
    let id = id.into();
    wait(cx, window, what, |window, _| {
        let found = window.try_find(id.clone());
        found.is_some_and(|row| row.label().is_some_and(&is_it))
    });
}

#[gpui_kit::test]
fn live_people(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let core = start(cx);
    let erin = Client::new(&runtime, core.clone(), "erin");
    let carol = Client::new(&runtime, device(), "carol");
    let dave = Client::new(&runtime, device(), "dave");
    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    let account = core.accounts().unwrap();
    let account = account.iter().find(|a| a.id == erin.account).unwrap();
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(account, cx)));
    wait(cx, window, "everyone connected", |window, _| {
        window.try_find("me").is_some()
            && carol.see(erin.id).is_some()
            && dave.see(erin.id).is_some()
    });
    runtime
        .block_on(carol.core.set_invisible(carol.account, false))
        .unwrap();

    carol.core.person_is_here();

    // who is there, and what they say about themselves
    press(cx, window, "secondary-shift-e");
    wait(cx, window, "people", has("people-view"));
    wait_label(cx, window, ("person", carol.id), "carol active", |l| {
        l.starts_with("Carol, active")
    });
    let set = carol
        .core
        .set_status(carol.account, "At sea", Some("ship".into()));
    runtime.block_on(set).unwrap();
    wait_label(cx, window, ("person", carol.id), "her status", |l| {
        l == "Carol, active, At sea"
    });
    runtime
        .block_on(carol.core.set_invisible(carol.account, true))
        .unwrap();
    wait_label(cx, window, ("person", carol.id), "carol gone", |l| {
        l == "Carol, offline, At sea"
    });
    runtime
        .block_on(carol.core.set_invisible(carol.account, false))
        .unwrap();
    click(cx, window, ("person", carol.id));
    wait_label(cx, window, "profile", "her profile", |l| {
        l.starts_with("Carol, ") && l.ends_with(", At sea")
    });
    runtime
        .block_on(carol.core.set_status(carol.account, "", None))
        .unwrap();
    wait_label(cx, window, "profile", "no status", |l| {
        !l.contains("At sea")
    });
    press(cx, window, "escape");

    // ours, for the others
    click(cx, window, "me");
    wait(cx, window, "menu", |window, _| {
        window
            .elements()
            .iter()
            .any(|e| e.label() == Some("Set a status…"))
    });
    press(cx, window, "down");
    press(cx, window, "enter");
    wait(cx, window, "status form", has("status-form"));
    click(cx, window, "status-bus");
    click(cx, window, "save-status");
    wait(cx, window, "status for carol", |_, _| {
        carol.see(erin.id).is_some_and(|erin| {
            erin.status_text.as_deref() == Some("Commuting")
                && erin.status_emoji.is_some_and(|emoji| emoji.name == "bus")
        })
    });
    wait_label(cx, window, "me", "status in the sidebar", |l| {
        l.ends_with(", Commuting")
    });
    runtime
        .block_on(core.set_status(erin.account, "", None))
        .unwrap();

    // one message to two people
    press(cx, window, "secondary-n");
    wait(cx, window, "new message", has("new-message-view"));
    act(cx, window, |window, cx| window.input("carol", cx));
    wait(cx, window, "carol", has(("person", carol.id)));
    press(cx, window, "enter");
    act(cx, window, |window, cx| window.input("dave", cx));
    wait(cx, window, "dave", has(("person", dave.id)));
    press(cx, window, "enter");
    wait(cx, window, "both", has(("chosen", dave.id)));
    // nobody is typed any more, so this starts it
    press(cx, window, "enter");
    wait_label(cx, window, "timeline-header", "conversation", |l| {
        l == "Carol, Dave"
    });
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let text = format!("hello both {now}");
    act(cx, window, |window, cx| window.input(&text, cx));
    press(cx, window, "enter");
    let everyone = |user_ids: &[u64]| TimelineTarget::Dm {
        user_ids: user_ids.to_vec(),
    };
    let mut ids = [erin.id, carol.id, dave.id];
    ids.sort_unstable();
    let find = |cx: &mut TestAppContext, other: &Client, text: &str| {
        let timeline = other
            .core
            .timeline(other.account, everyone(&ids), TimelineStart::Newest)
            .unwrap();
        let (mut rows, mut found) = (vec![], None);
        wait(cx, window, "message", |_, _| {
            while let Ok(update) = timeline.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            found = rows.iter().find_map(|row| match row {
                Row::Message(row) if plain_text(&row.content) == text => Some(row.id),
                _ => None,
            });
            found.is_some()
        });
        found.unwrap()
    };
    for other in [&carol, &dave] {
        find(cx, other, &text);
    }

    // those who are mentioned, and a group
    dave.core
        .send_message(
            dave.account,
            everyone(&ids),
            format!("@**Dave** and @_*makers* {now}"),
        )
        .unwrap();
    let mention = find(cx, &carol, &format!("@Dave and makers {now}"));
    let click_in = |cx: &mut TestAppContext, id: &'static str| {
        wait(cx, window, id, |window, _| {
            let message = window.try_find(("message", mention));
            message.is_some() && window.within(("message", mention)).try_find(id).is_some()
        });
        act(cx, window, |window, cx| {
            window.within(("message", mention)).click(id, cx)
        });
    };
    click_in(cx, "spot-0-0");
    wait_label(cx, window, "profile", "dave", |l| l.starts_with("Dave"));
    press(cx, window, "escape");
    wait(cx, window, "no profile", |window, _| {
        window.try_find("profile").is_none()
    });
    click_in(cx, "spot-1-0");
    wait(cx, window, "group", has("all-groups"));
    let is_in = |cx: &mut TestAppContext, id: u64| {
        act(cx, window, |window, _| {
            window
                .within("people-view")
                .try_find(("person", id))
                .is_some()
        })
    };
    assert!(!is_in(cx, dave.id));
    click(cx, window, "all-groups");
    wait(cx, window, "groups", |window, _| {
        let all = window.within("people-view").elements();
        all.iter().any(|e| e.label() == Some("makers, 2 members"))
    });
    assert_ne!(
        carol.see(carol.id).unwrap().availability,
        Some(Availability::Offline)
    );
}
