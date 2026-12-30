mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{PASSWORD, SERVER, act, has, is_live, open, open_workspace, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use zooslack_core::{ConnectionState, api::Client};
use zooslack_desktop::{accounts::Accounts, login::Login};

fn type_into(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str, text: &str) {
    act(cx, window, |window, cx| {
        window.click(id, cx);
        window.input(text, cx);
    });
}

#[gpui_kit::test]
fn a_wrong_address_is_explained(cx: &mut TestAppContext) {
    start(cx);
    let (window, _) = open_workspace(cx);
    type_into(cx, window, "address", "not an address");
    act(cx, window, |window, cx| window.click("continue", cx));
    wait(cx, window, "error", has("login-error"));
    let text = act(cx, window, |window, _| {
        window.find("login-error").label().unwrap().to_string()
    });
    assert!(text.contains("chat.example.com"), "{text}");
}

fn active(cx: &mut TestAppContext) -> String {
    cx.update(|cx| {
        let accounts = Accounts::global(cx).read(cx);
        accounts.active().unwrap().email.clone()
    })
}

#[gpui_kit::test]
fn live_two_accounts_with_passwords(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    start(cx);
    let (window, _) = open_workspace(cx);
    for email in ["alice@zooslack.test", "bob@zooslack.test"] {
        type_into(cx, window, "address", SERVER);
        act(cx, window, |window, cx| window.press("enter", cx));
        wait(cx, window, "password field", has("password"));
        // the address is known now, so the email comes next
        act(cx, window, |window, cx| window.input(email, cx));
        type_into(cx, window, "password", "wrong");
        act(cx, window, |window, cx| window.press("enter", cx));
        wait(cx, window, "error", has("login-error"));
        type_into(cx, window, "password", "");
        act(cx, window, |window, cx| {
            window.press("secondary-a", cx);
            window.input(PASSWORD, cx);
            window.click("sign-in", cx);
        });
        wait(cx, window, "end of the login", |window, _| {
            window.try_find("password").is_none()
        });
        assert_eq!(active(cx), email);
        act(cx, window, |window, cx| window.click("add-account", cx));
        wait(cx, window, "login", has("address"));
    }
    let ids: Vec<_> = cx.update(|cx| {
        let rows = &Accounts::global(cx).read(cx).rows;
        rows.iter().map(|row| (row.id, row.email.clone())).collect()
    });
    assert_eq!(ids.len(), 2);
    for (id, email) in ids {
        wait(cx, window, "connection", |_, cx| {
            let rows = &Accounts::global(cx).read(cx).rows;
            let row = rows.iter().find(|row| row.id == id).unwrap();
            row.state == Some(ConnectionState::Live)
        });
        act(cx, window, |window, cx| {
            window.click(("account", id as u64), cx)
        });
        assert_eq!(active(cx), email);
    }
}

#[gpui_kit::test]
fn live_link_from_the_browser_is_pasted(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let (window, login) = open(cx, |window, cx| Login::new(None, window, cx));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    // the dev server has only passwords, so pretend that it offers a browser login
    let mut settings = runtime
        .block_on(core.server_settings(SERVER.into()))
        .unwrap();
    settings.external_authentication_methods =
        serde_json::from_str(r#"[{"name":"x","display_name":"X","login_url":"/login/x"}]"#)
            .unwrap();
    act(cx, window, |window, cx| {
        login.update(cx, |login, cx| {
            login.show_server(SERVER.into(), settings, window, cx)
        });
    });
    act(cx, window, |window, cx| {
        window.click(("method", 0usize), cx)
    });
    wait(cx, window, "link field", has("link"));

    // what the server does
    let url = cx.opened_url().unwrap();
    let otp = url.split_once("mobile_flow_otp=").unwrap().1.to_string();
    let key = runtime
        .block_on(async {
            let client = Client::new(SERVER.parse().unwrap(), None).unwrap();
            client.fetch_api_key("alice@zooslack.test", PASSWORD).await
        })
        .unwrap();
    let encrypted: String = (key.api_key.bytes().enumerate())
        .map(|(i, b)| {
            format!(
                "{:02x}",
                b ^ u8::from_str_radix(&otp[2 * i..][..2], 16).unwrap()
            )
        })
        .collect();
    let link = format!(
        "zulip://login?otp_encrypted_api_key={encrypted}&email=alice%40zooslack.test&user_id={}&realm={SERVER}",
        key.user_id
    );
    type_into(cx, window, "link", "zulip://login?wrong");
    act(cx, window, |window, cx| window.click("use-link", cx));
    wait(cx, window, "error", has("login-error"));
    act(cx, window, |window, cx| {
        window.click("link", cx);
        window.press("secondary-a", cx);
        window.input(&link, cx);
        window.click("use-link", cx);
    });
    wait(cx, window, "account", |_, cx| {
        Accounts::global(cx).read(cx).active().is_some()
    });
    assert_eq!(active(cx), "alice@zooslack.test");
}
