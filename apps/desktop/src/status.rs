//! What the window says when an account has no working connection. A key that is no longer
//! valid leads to [`crate::login`].

use gpui_kit::{
    component::{
        ActiveTheme,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{Error, api};

use crate::accounts::Accounts;

/// A line above the content, which stays usable.
pub(crate) fn reconnecting(cx: &App) -> impl IntoElement + use<> {
    let theme = cx.theme();
    h_flex()
        .id("reconnecting")
        .test_support()
        .role(Role::Status)
        .aria_label("Reconnecting…")
        .flex_none()
        .justify_center()
        .py_1()
        .bg(theme.muted)
        .text_color(theme.muted_foreground)
        .text_size(px(13.))
        .child("Reconnecting…")
}

/// In place of the content.
pub(crate) fn unsupported(account: i64, feature_level: u32) -> impl IntoElement {
    let text: SharedString = Error::from(api::Error::UnsupportedServer { feature_level })
        .message()
        .into();
    v_flex()
        .id("unsupported")
        .test_support()
        .role(Role::Alert)
        .aria_label(text.clone())
        .size_full()
        .items_center()
        .justify_center()
        .gap_4()
        .child(div().font_weight(FontWeight::BOLD).child(text))
        .child("Ask the people who run it to update it.")
        .child(
            Button::new("try-again")
                .primary()
                .label("Try again")
                .on_click(move |_, _, cx| {
                    Accounts::global(cx).update(cx, |accounts, cx| accounts.connect(account, cx));
                }),
        )
}
