//! What dialogs have in common.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    component::{Disableable, WindowExt, button::Button, button::ButtonVariant},
    prelude::*,
    *,
};
use zooslick_core::vm::{TimelineStart, TimelineTarget};

use crate::core;

pub(crate) type Open = Rc<dyn Fn(TimelineTarget, TimelineStart, &mut Window, &mut App)>;

pub(crate) enum DialogEvent {
    Close,
    /// Closes too.
    Go(TimelineTarget, TimelineStart),
}

impl DialogEvent {
    pub fn channel(channel_id: u64) -> Self {
        let topic = String::new();
        Self::Go(
            TimelineTarget::Topic { channel_id, topic },
            TimelineStart::FirstUnread,
        )
    }
}

pub(crate) fn show<V: Render + Focusable + EventEmitter<DialogEvent>>(
    view: Entity<V>,
    title: impl Fn(&V) -> SharedString + 'static,
    open: Open,
    window: &mut Window,
    cx: &mut App,
) {
    let (content, is_new) = (view.clone(), Cell::new(true));
    let dialog = window.open_dialog(cx, move |dialog, window, cx| {
        if is_new.replace(false) {
            content.focus_handle(cx).focus(window, cx);
        }
        dialog
            .title(title(content.read(cx)))
            .w(px(560.))
            .margin_top(px(80.))
            // Enter is for the content, which closes it when it is done
            .on_ok(|_, _, _| false)
            .child(content.clone())
    });
    let events = window.subscribe(&view, cx, move |_, event, window, cx| {
        // gives the focus back first, so that the conversation can take it
        window.close_dialog_by_id(dialog, cx);
        if let DialogEvent::Go(target, start) = event {
            let (open, target, start) = (open.clone(), target.clone(), *start);
            window.defer(cx, move |window, cx| open(target, start, window, cx));
        }
    });
    events.detach();
}

/// Asks anew after everything that happens.
pub(crate) fn follow<V: 'static>(
    account: i64,
    refresh: fn(&mut V, &mut Context<V>),
    cx: &mut Context<V>,
) -> Task<()> {
    let changes = core(cx).changes(account);
    cx.spawn(async move |this, cx| {
        let Ok(changes) = changes else {
            return;
        };
        while changes.recv().await.is_ok() && this.update(cx, refresh).is_ok() {}
    })
}

/// Says why it cannot be used, if so.
pub(crate) fn allowed(button: Button, refusal: &Option<String>) -> Button {
    match refusal {
        Some(why) => button.disabled(true).tooltip(why.clone()),
        None => button,
    }
}

pub(crate) fn confirm(
    title: String,
    text: &'static str,
    ok: &'static str,
    is_danger: bool,
    act: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let act = Rc::new(act);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let act = act.clone();
        dialog
            .confirm()
            .title(title.clone())
            .description(text)
            .ok_text(ok)
            .when(is_danger, |dialog| dialog.ok_variant(ButtonVariant::Danger))
            .on_ok(move |_, _, cx| {
                act(cx);
                true
            })
    });
}
