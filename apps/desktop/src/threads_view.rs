//! A list of threads: those we follow, or all of one channel.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable, button::Button, h_flex, scroll::ScrollableElement,
        spinner::Spinner, v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{
    Result,
    content::{local_clock, local_day},
    vm::{
        self, ThreadItem, ThreadLevel, ThreadList, ThreadScope, ThreadsKey, ThreadsRow,
        TimelineTarget,
    },
};

use crate::{core, icons::IconName, image_loader::Picture, key, rail::badge};

actions!(threads, [Previous, Next, Open]);

const CONTEXT: &str = "Threads";

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        key("up", Previous, Some(CONTEXT), cx),
        key("down", Next, Some(CONTEXT), cx),
        key("enter", Open, Some(CONTEXT), cx),
        key("space", Open, Some(CONTEXT), cx),
    ]);
}

pub struct OpenThread(pub TimelineTarget);

pub struct ThreadsView {
    account: i64,
    scope: ThreadScope,
    list: ThreadList,
    rows: Vec<ThreadsRow>,
    /// Where the arrow keys are.
    cursor: Option<ThreadsKey>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _updates: Task<()>,
}

impl EventEmitter<OpenThread> for ThreadsView {}

impl ThreadsView {
    /// Fails until the account is connected.
    pub fn open(account: i64, scope: ThreadScope, cx: &mut App) -> Result<Entity<Self>> {
        let list = core(cx).threads(account, scope)?;
        let updates = list.updates();
        Ok(cx.new(|cx| {
            let follow = cx.spawn(async move |this, cx| {
                while let Ok(diffs) = updates.recv().await {
                    let update = |this: &mut Self, cx: &mut Context<Self>| {
                        vm::apply(&mut this.rows, diffs);
                        cx.notify();
                    };
                    if this.update(cx, update).is_err() {
                        break;
                    }
                }
            });
            Self {
                account,
                scope,
                list,
                rows: vec![],
                cursor: None,
                focus: cx.focus_handle(),
                scroll: UniformListScrollHandle::new(),
                _updates: follow,
            }
        }))
    }

    fn cursor_index(&self) -> Option<usize> {
        let cursor = self.cursor.as_ref()?;
        self.rows.iter().position(|row| row.key() == *cursor)
    }

    fn move_cursor(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return;
        };
        let index = match (self.cursor_index(), down) {
            (None, _) => 0,
            (Some(i), true) => (i + 1).min(last),
            (Some(i), false) => i.saturating_sub(1),
        };
        self.cursor = Some(self.rows[index].key());
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn activate(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        self.cursor = Some(row.key());
        match row {
            ThreadsRow::Thread(row) => cx.emit(OpenThread(row.target())),
            ThreadsRow::LoadMore { .. } => self.list.load_more(),
            ThreadsRow::Loading => {}
        }
        cx.notify();
    }

    fn rows(&self, range: Range<usize>, has_focus: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let draw = |index: usize| {
            let row = &self.rows[index];
            let has_cursor = has_focus && self.cursor.as_ref() == Some(&row.key());
            let place = div().h(px(68.)).w_full().px_3();
            let row = match row {
                ThreadsRow::Thread(row) => row,
                ThreadsRow::Loading => {
                    let place = place.flex().items_center().justify_center();
                    return place.child(Spinner::new().small()).into_any_element();
                }
                ThreadsRow::LoadMore { failed } => {
                    let (text, label) = match failed {
                        true => (Some("Cannot load threads."), "Try again"),
                        false => (None, "Load more"),
                    };
                    let more = Button::new("more-threads").small().label(label);
                    let more = more.on_click(cx.listener(move |this, _, _, cx| {
                        this.activate(index, cx);
                    }));
                    let place = place.flex().items_center().justify_center().gap_2();
                    return place.children(text).child(more).into_any_element();
                }
            };
            place
                .child(
                    h_flex()
                        .id(ElementId::Name(
                            format!("thread-{}-{}", row.channel_id, row.topic).into(),
                        ))
                        .test_support()
                        .role(Role::ListItem)
                        .aria_label(self.label(row))
                        .size_full()
                        .px_2()
                        .gap_3()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(transparent_black())
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.muted))
                        .when(has_cursor, |div| div.border_color(theme.ring))
                        .when(row.level == ThreadLevel::Muted, |div| div.opacity(0.6))
                        .child(self.content(row, cx))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.focus, cx);
                            this.activate(index, cx);
                        })),
                )
                .into_any_element()
        };
        range.map(draw).collect()
    }

    /// What a screen reader says.
    fn label(&self, row: &ThreadItem) -> String {
        let mut label = row.name.clone();
        if self.scope == ThreadScope::Followed {
            label += &format!(" in {}", row.channel_name);
        }
        for (is_so, text) in [
            (row.is_resolved, "resolved"),
            (row.level == ThreadLevel::Muted, "muted"),
        ] {
            if is_so {
                label += &format!(", {text}");
            }
        }
        if row.unread > 0 {
            label += &format!(", {} unread", row.unread);
        }
        label + &format!(", {}: {}", row.sender_name, row.text)
    }

    fn content(&self, row: &ThreadItem, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let picture = Picture::new(self.account, row.avatar_url.clone());
        let when = match local_day(row.timestamp).as_str() {
            "Today" => local_clock(row.timestamp),
            day => day.to_owned(),
        };
        let quiet = || {
            div()
                .flex_none()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
        };
        let first = h_flex()
            .gap_2()
            .when(row.is_resolved, |line| {
                line.child(Icon::new(IconName::Check).small())
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(row.unread > 0, |name| name.font_weight(FontWeight::BOLD))
                    .child(row.name.clone()),
            )
            .when(self.scope == ThreadScope::Followed, |line| {
                line.child(quiet().child(format!("#{}", row.channel_name)))
            })
            .when(row.level == ThreadLevel::Muted, |line| {
                line.child(quiet().child("Muted"))
            })
            .child(div().flex_1())
            .child(quiet().child(when));
        let second = h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(format!("{}: {}", row.sender_name, row.text)),
            )
            .when(row.unread > 0, |line| line.child(badge(row.unread)));
        h_flex()
            .size_full()
            .gap_3()
            .child(div().flex_none().size(px(36.)).child(picture.round(px(6.))))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(first)
                    .child(second),
            )
    }
}

impl Focusable for ThreadsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ThreadsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_focus = self.focus.is_focused(window);
        let theme = cx.theme();
        let is_followed = self.scope == ThreadScope::Followed;
        let content = if self.rows.is_empty() {
            let text = match is_followed {
                true => "Threads you start, answer or follow show up here.",
                false => "No threads yet. Reply to a message in a thread to start one.",
            };
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .child(text)
                .into_any_element()
        } else {
            let rows = cx.processor(move |this, range, _, cx| this.rows(range, has_focus, cx));
            uniform_list("threads", self.rows.len(), rows)
                .track_scroll(&self.scroll)
                .size_full()
                .py_2()
                .into_any_element()
        };
        v_flex()
            .id("thread-list")
            .test_support()
            .key_context(CONTEXT)
            .role(Role::List)
            .aria_label("Threads")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.move_cursor(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.move_cursor(true, cx)))
            .on_action(cx.listener(|this, _: &Open, _, cx| {
                if let Some(index) = this.cursor_index() {
                    this.activate(index, cx);
                }
            }))
            .size_full()
            .when(is_followed, |view| {
                view.child(
                    h_flex()
                        .flex_none()
                        .h(px(48.))
                        .px_5()
                        .gap_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(Icon::new(IconName::MessageSquareText).small())
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child("Threads"),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
