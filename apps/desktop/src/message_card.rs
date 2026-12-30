//! A message outside of its conversation, with where it is from.

use std::{collections::HashSet, rc::Rc};

use gpui_kit::{
    base::ObservedElement,
    component::{ActiveTheme, Icon, Sizable, h_flex, v_flex},
    prelude::*,
    *,
};
use zooslack_core::{
    content::{local_clock, local_day, plain_text},
    vm::{SearchHit, Title},
};

use crate::{
    content::{ContentEvent, message_content},
    icons::IconName,
    message_row::{avatar, with_name},
    people::bot_badge,
};

pub(crate) type Handler = Rc<dyn Fn(ContentEvent, &mut Window, &mut App)>;

pub(crate) type Card = ObservedElement<Stateful<Div>>;

/// Such as `5:33 PM`, or `Tomorrow, 9:00 AM`.
pub(crate) fn day_and_time(seconds: i64) -> String {
    let clock = local_clock(seconds);
    match local_day(seconds).as_str() {
        "Today" => clock,
        day => format!("{day}, {clock}"),
    }
}

/// The frame of an item in a list.
pub(crate) fn card(id: impl Into<ElementId>, is_chosen: bool, cx: &App) -> Card {
    let theme = cx.theme();
    v_flex()
        .id(id)
        .test_support()
        .w_full()
        .p_3()
        .gap_1()
        .rounded(px(8.))
        .border_1()
        .border_color(if is_chosen { theme.ring } else { theme.border })
}

/// Where a message is from. `thread` is drawn after the name of the channel.
pub(crate) fn place_line(place: &Title, thread: Option<AnyElement>, cx: &App) -> Div {
    let icon = match (place.is_direct, place.is_private) {
        (true, _) => IconName::AtSign,
        (_, true) => IconName::Lock,
        _ => IconName::Hash,
    };
    h_flex()
        .gap_1()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(icon).xsmall())
        .child(div().flex_none().child(place.name.clone()))
        .children(thread.map(|thread| {
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child("›")
                .child(div().flex_1().min_w_0().child(thread))
        }))
}

/// The caller adds what a click does.
pub(crate) fn message_card(
    account: i64,
    hit: &SearchHit,
    is_chosen: bool,
    open_spoilers: &HashSet<SharedString>,
    handler: &Handler,
    cx: &App,
) -> Card {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    let id = hit.message_id;
    let when = day_and_time(hit.timestamp);
    let name = match hit.sender_muted {
        true => "Muted person".to_owned(),
        false => hit.sender_name.clone(),
    };
    let draw = |id: String, blocks: &[_]| {
        message_content(
            id,
            blocks,
            Some(account),
            open_spoilers,
            handler.clone(),
            cx,
        )
    };

    let thread = plain_text(&hit.thread);
    let mut label = format!("{name} in {}", hit.place.name);
    if !thread.is_empty() {
        label += &format!(", {thread}");
    }
    label += &format!(", {when}");
    let content = if hit.sender_muted {
        div().text_color(muted).child("You muted this person.")
    } else {
        label += &format!(": {}", plain_text(&hit.content));
        let me = hit
            .is_me_message
            .then(|| with_name(&hit.sender_name, &hit.content));
        draw(format!("hit-{id}"), me.as_deref().unwrap_or(&hit.content))
    };
    let thread = (!thread.is_empty())
        .then(|| draw(format!("hit-thread-{id}"), &hit.thread).into_any_element());
    let header = h_flex()
        .gap_2()
        .child(div().font_weight(FontWeight::BOLD).truncate().child(name))
        .when(!hit.sender_muted && hit.sender_is_bot, |line| {
            line.child(bot_badge(cx))
        })
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(muted)
                .child(when),
        );
    card(("hit", id), is_chosen, cx)
        .role(Role::ListBoxOption)
        .aria_label(label)
        .aria_selected(is_chosen)
        .cursor_pointer()
        .hover(|style| style.border_color(theme.muted_foreground))
        .child(place_line(&hit.place, thread, cx))
        .child(
            h_flex()
                .items_start()
                .gap_2()
                .child(avatar(account, &hit.sender_name, &hit.avatar_url, cx))
                .child(v_flex().flex_1().min_w_0().child(header).child(content)),
        )
}
