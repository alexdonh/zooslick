mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, open_workspace, start};
use gpui_kit::{test::TestWindowExt, *};
use zooslick_core::{ConnectionState, vm::AccountRow};
use zooslick_desktop::accounts::Accounts;

fn set_state(cx: &mut TestAppContext, id: i64, state: ConnectionState) {
    cx.update(|cx| {
        Accounts::global(cx).update(cx, |accounts, cx| {
            accounts.rows.retain(|row| row.id != id);
            accounts.rows.push(AccountRow {
                id,
                name: format!("Organization {id}"),
                // nobody answers there
                realm_url: "https://127.0.0.1:1".into(),
                email: "alice@example.com".into(),
                icon_url: String::new(),
                state: Some(state),
                has_unread: false,
                badge: 0,
            });
            cx.notify();
        });
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn each_state_has_its_screen(cx: &mut TestAppContext) {
    start(cx);
    set_state(cx, 1, ConnectionState::Live);
    let (window, _) = open_workspace(cx);
    let shown = |cx: &mut TestAppContext| {
        ["reconnecting", "unsupported", "address"].map(|id| act(cx, window, has(id)))
    };
    assert_eq!(shown(cx), [false; 3]);
    set_state(cx, 1, ConnectionState::Reconnecting);
    assert_eq!(shown(cx), [true, false, false]);
    set_state(
        cx,
        1,
        ConnectionState::UnsupportedServer { feature_level: 400 },
    );
    assert_eq!(shown(cx), [false, true, false]);
    let text = act(cx, window, |window, _| {
        window.find("unsupported").label().unwrap().to_string()
    });
    assert!(text.contains("12.0"), "{text}");

    set_state(cx, 1, ConnectionState::LoggedOut);
    assert_eq!(shown(cx), [false, false, true]);
    // with the known address, which can be typed over
    let address = act(cx, window, |window, _| {
        window.find("address").value().unwrap().to_string()
    });
    assert_eq!(address, "https://127.0.0.1:1");
    // adding another one is a new form
    act(cx, window, |window, cx| window.click("add-account", cx));
    let address = act(cx, window, |window, _| {
        window
            .find("address")
            .value()
            .unwrap_or_default()
            .to_string()
    });
    assert_eq!(address, "");
    act(cx, window, |window, cx| window.click(("account", 1u64), cx));
    assert_eq!(shown(cx), [false, false, true]);
    set_state(cx, 1, ConnectionState::Live);
    assert_eq!(shown(cx), [false; 3]);
}
