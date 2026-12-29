//! Dialogs about people: who they are, their groups, our own status, and whom to write to.

mod browse;
mod new_message;
mod profile;
mod status;

use gpui_kit::{component::ActiveTheme, prelude::*, *};
use zoolip_core::vm::{Availability, PersonRow, StatusEmoji};

pub(crate) use browse::People;
pub(crate) use new_message::NewMessage;
pub(crate) use profile::Profile;
pub(crate) use status::SetStatus;

use crate::{emoji_picker::emoji_image, image_loader::Picture};

/// Of the account in the window.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = zoolip, no_json)]
pub struct ShowPerson(pub u64);

/// Its members.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = zoolip, no_json)]
pub struct ShowGroup(pub u64);

pub(crate) fn describe(availability: Availability) -> &'static str {
    match availability {
        Availability::Active => "active",
        Availability::Idle => "away",
        Availability::Offline => "offline",
    }
}

/// Goes over the corner of a picture. `background` is what is around it.
pub(crate) fn presence_dot(availability: Availability, background: Hsla, cx: &App) -> Div {
    let theme = cx.theme();
    let dot = div()
        .absolute()
        .right(px(-3.))
        .bottom(px(-3.))
        .size(px(11.))
        .rounded_full()
        .border_2()
        .border_color(background);
    // not only by color: full, half and empty
    match availability {
        Availability::Active => dot.bg(theme.success),
        Availability::Idle => dot.bg(background).child(
            div()
                .size_full()
                .rounded_full()
                .border_2()
                .border_color(theme.warning),
        ),
        Availability::Offline => dot.bg(background).child(
            div()
                .size_full()
                .rounded_full()
                .border_1()
                .border_color(theme.muted_foreground),
        ),
    }
}

pub(crate) fn status_image(account: i64, status: &StatusEmoji, size: Pixels) -> Div {
    let image = status.image_url.as_deref();
    emoji_image(account, status.emoji.as_deref(), image, size)
}

/// Picture, name and status, to go in a row.
pub(crate) fn person_line(account: i64, row: &PersonRow, cx: &App) -> [Div; 3] {
    let theme = cx.theme();
    let note = match (row.is_me, row.is_bot, &row.status_text) {
        (.., Some(text)) => text.clone(),
        (true, ..) => "You".into(),
        (_, true, _) => "Bot".into(),
        _ => String::new(),
    };
    let dot = row.availability;
    let dot = dot.map(|availability| presence_dot(availability, theme.background, cx));
    [
        div()
            .relative()
            .size(px(28.))
            .flex_none()
            .child(Picture::new(account, row.avatar_url.clone()).round(px(6.)))
            .children(dot),
        div()
            .flex()
            .items_center()
            .gap_1()
            .min_w_0()
            .child(div().min_w_0().truncate().child(row.name.clone()))
            .children(
                row.status_emoji
                    .as_ref()
                    .map(|status| status_image(account, status, px(16.))),
            ),
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .child(note),
    ]
}

/// What a screen reader says of it.
pub(crate) fn person_label(row: &PersonRow) -> String {
    let mut label = row.name.clone();
    if let Some(availability) = row.availability {
        label += &format!(", {}", describe(availability));
    }
    if let Some(text) = &row.status_text {
        label += &format!(", {text}");
    }
    label
}
