//! "All messages" combined feed and recent conversations across channels and DMs.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        spinner::Spinner,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Result,
    content::{local_clock, local_day},
    vm::{
        self, MessageScope, RecentConversation, RecentKey, RecentList, RecentPlace, RecentRow,
        TimelineStart,
    },
};

use crate::{
    accounts::Accounts,
    channel_tabs::{tab, tab_bar},
    core,
    icons::IconName,
    image_loader::Picture,
    key,
    list_page::{PageEvent, nothing, request},
    messages_view::MessagesView,
    people::{bot_badge, presence_dot, status_image},
    rail::badge,
    theme,
};

actions!(recent, [Previous, Next, Open]);

const CONTEXT: &str = "Recent";

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        key("up", Previous, Some(CONTEXT), cx),
        key("down", Next, Some(CONTEXT), cx),
        key("enter", Open, Some(CONTEXT), cx),
        key("space", Open, Some(CONTEXT), cx),
    ]);
}

#[derive(Clone, Copy, PartialEq)]
enum FeedTab {
    All,
    Recent,
    Dms,
}

pub struct FeedView {
    account: i64,
    tab: FeedTab,
    content: Option<Content>,
}

struct Content {
    view: AnyView,
    focus: FocusHandle,
    _events: Subscription,
}

impl EventEmitter<PageEvent> for FeedView {}

impl FeedView {
    pub fn open(account: i64, cx: &mut App) -> Result<Entity<Self>> {
        let this = cx.new(|_| Self {
            account,
            tab: FeedTab::All,
            content: None,
        });
        this.update(cx, |this, cx| this.show(FeedTab::All, cx))?;
        Ok(this)
    }

    fn show(&mut self, which: FeedTab, cx: &mut Context<Self>) -> Result<()> {
        let content = match which {
            FeedTab::All => {
                let view = MessagesView::open(self.account, MessageScope::All, cx)?;
                Content::new(view, cx)
            }
            FeedTab::Recent => {
                let list = core(cx).recent_conversations(self.account)?;
                Content::new(RecentView::new(self.account, list, cx), cx)
            }
            FeedTab::Dms => {
                let list = core(cx).recent_dms(self.account)?;
                Content::new(RecentView::new(self.account, list, cx), cx)
            }
        };
        self.tab = which;
        self.content = Some(content);
        cx.notify();
        Ok(())
    }

    pub fn show_dms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(FeedTab::Dms, window, cx);
    }

    fn choose(&mut self, which: FeedTab, window: &mut Window, cx: &mut Context<Self>) {
        if which != self.tab {
            match self.show(which, cx) {
                Ok(()) => self.focus_handle(cx).focus(window, cx),
                Err(e) => Accounts::notify(&e, cx),
            }
        }
    }
}

impl Content {
    fn new<V: Render + Focusable + EventEmitter<PageEvent>>(
        view: Entity<V>,
        cx: &mut Context<FeedView>,
    ) -> Self {
        Self {
            focus: view.focus_handle(cx),
            _events: cx.subscribe(&view, |_, _, event: &PageEvent, cx| {
                cx.emit(event.clone());
            }),
            view: view.into(),
        }
    }
}

impl Focusable for FeedView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.content.as_ref().expect("open() sets it").focus.clone()
    }
}

impl Render for FeedView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = [
            (FeedTab::All, "tab-all-messages", "All messages"),
            (FeedTab::Recent, "tab-recent", "Recent conversations"),
            (FeedTab::Dms, "tab-dms", "Direct messages"),
        ]
        .into_iter()
        .map(|(which, id, label)| {
            tab(id, label, which == self.tab, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.choose(which, window, cx);
                },
            ))
        });
        v_flex()
            .id("feed-view")
            .test_support()
            .size_full()
            .child(tab_bar(cx).children(tabs))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .children(self.content.as_ref().map(|c| c.view.clone())),
            )
    }
}

struct RecentView {
    account: i64,
    list: RecentList,
    rows: Vec<RecentRow>,
    cursor: Option<RecentKey>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _updates: Task<()>,
}

impl EventEmitter<PageEvent> for RecentView {}

impl RecentView {
    fn new(account: i64, list: RecentList, cx: &mut App) -> Entity<Self> {
        let updates = list.updates();
        cx.new(|cx| {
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
                list,
                rows: vec![],
                cursor: None,
                focus: cx.focus_handle(),
                scroll: UniformListScrollHandle::new(),
                _updates: follow,
            }
        })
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
            RecentRow::Conversation(row) => {
                let start = if row.unread > 0 {
                    TimelineStart::FirstUnread
                } else {
                    TimelineStart::Newest
                };
                cx.emit(PageEvent::Open(row.target(), start));
            }
            RecentRow::LoadMore { .. } => self.list.load_more(),
            RecentRow::Loading => {}
        }
        cx.notify();
    }

    fn rows(&self, range: Range<usize>, has_focus: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let draw = |index: usize| {
            let row = &self.rows[index];
            let has_cursor = has_focus && self.cursor.as_ref() == Some(&row.key());
            let frame = div().h(px(68.)).w_full().px_3();
            let row = match row {
                RecentRow::Conversation(row) => row,
                RecentRow::Loading => {
                    return frame
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Spinner::new().small())
                        .into_any_element();
                }
                RecentRow::LoadMore { failed } => {
                    let (text, label) = match failed {
                        true => (Some("Cannot load conversations."), "Try again"),
                        false => (None, "Load more"),
                    };
                    let more = Button::new("more-recent")
                        .small()
                        .label(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.activate(index, cx)));
                    return frame
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .children(text)
                        .child(more)
                        .into_any_element();
                }
            };
            let id = match &row.place {
                RecentPlace::Topic {
                    channel_id, topic, ..
                } => ElementId::Name(format!("recent-topic-{channel_id}-{topic}").into()),
                RecentPlace::Dm { user_ids, .. } => {
                    ElementId::Name(format!("recent-dm-{user_ids:?}").into())
                }
            };
            frame
                .child(
                    h_flex()
                        .id(id)
                        .test_support()
                        .role(Role::ListItem)
                        .aria_label(label(row))
                        .size_full()
                        .px_2()
                        .gap_3()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(transparent_black())
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.muted))
                        .when(has_cursor, |div| div.border_color(theme.ring))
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

    fn content(&self, row: &RecentConversation, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let account = self.account;
        let when = match local_day(row.timestamp).as_str() {
            // its last message is not known yet
            _ if row.timestamp == 0 => String::new(),
            "Today" => local_clock(row.timestamp),
            day => day.to_owned(),
        };
        let quiet = || {
            div()
                .flex_none()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
        };
        let avatar = match &row.place {
            RecentPlace::Dm {
                avatar_url,
                availability,
                ..
            } => {
                let url = avatar_url.clone().unwrap_or_else(|| row.avatar_url.clone());
                div()
                    .relative()
                    .flex_none()
                    .size(px(36.))
                    .child(Picture::new(account, url).round(px(6.)))
                    .children(availability.map(|a| presence_dot(a, theme.background, cx)))
            }
            RecentPlace::Topic { .. } => div()
                .flex_none()
                .size(px(36.))
                .child(Picture::new(account, row.avatar_url.clone()).round(px(6.))),
        };
        let heading = match &row.place {
            RecentPlace::Topic {
                channel_name,
                channel_color,
                is_private,
                name,
                is_empty,
                is_resolved,
                ..
            } => {
                let icon = if *is_private {
                    IconName::Lock
                } else {
                    IconName::Hash
                };
                let tint = theme::channel_color(channel_color, theme.background);
                h_flex()
                    .gap_2()
                    .min_w_0()
                    .child(
                        Icon::new(icon)
                            .small()
                            .when_some(tint, |el, color| el.text_color(color)),
                    )
                    .child(quiet().child(channel_name.clone()))
                    .child(quiet().child("›"))
                    .when(*is_resolved, |line| {
                        line.child(Icon::new(IconName::Check).xsmall())
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(*is_empty, |el| {
                                el.italic().text_color(theme.muted_foreground)
                            })
                            .when(row.unread > 0 && !is_empty, |el| {
                                el.font_weight(FontWeight::BOLD)
                            })
                            .child(name.clone()),
                    )
            }
            RecentPlace::Dm {
                name,
                status_emoji,
                is_bot,
                ..
            } => h_flex()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(row.unread > 0, |el| el.font_weight(FontWeight::BOLD))
                        .child(name.clone()),
                )
                .when(*is_bot, |line| line.child(bot_badge(cx)))
                .children(
                    status_emoji
                        .as_ref()
                        .map(|s| status_image(account, s, px(16.))),
                ),
        };
        let first = h_flex()
            .gap_2()
            .child(div().flex_1().min_w_0().child(heading))
            .child(quiet().child(when));

        let mark_read = (row.unread > 0).then(|| {
            let place = row.place.clone();
            let id = ElementId::Name(format!("recent-mark-read-{}", row.last_message_id).into());
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(IconName::Check)
                .accessibility_label("Mark conversation as read")
                .tooltip("Mark as read")
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let core = core(cx);
                    match place.clone() {
                        RecentPlace::Topic {
                            channel_id, topic, ..
                        } => request(
                            async move { core.mark_topic_read(account, channel_id, topic).await },
                            cx,
                        ),
                        RecentPlace::Dm { user_ids, .. } => request(
                            async move {
                                core.mark_read(account, Some(vm::TimelineTarget::Dm { user_ids }))
                                    .await
                            },
                            cx,
                        ),
                    }
                })
        });
        let second = h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(last_message(row)),
            )
            .when(row.unread > 0, |line| line.child(badge(row.unread)))
            .children(mark_read);

        h_flex().size_full().gap_3().child(avatar).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(first)
                .child(second),
        )
    }
}

fn label(row: &RecentConversation) -> String {
    let mut text = match &row.place {
        RecentPlace::Topic {
            channel_name, name, ..
        } => format!("{name} in {channel_name}"),
        RecentPlace::Dm { name, .. } => name.clone(),
    };
    if row.unread > 0 {
        text += &format!(", {} unread", row.unread);
    }
    text + ", " + &last_message(row)
}

/// Without a sender where the name of the conversation says it.
fn last_message(row: &RecentConversation) -> String {
    match row.sender_name.as_str() {
        "" => row.text.clone(),
        sender => format!("{sender}: {}", row.text),
    }
}

impl Focusable for RecentView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RecentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_focus = self.focus.is_focused(window);
        let content = if self.rows.is_empty() {
            nothing("No recent conversations yet.", cx).into_any_element()
        } else {
            let rows = cx.processor(move |this, range, _, cx| this.rows(range, has_focus, cx));
            uniform_list("recent-conversations", self.rows.len(), rows)
                .track_scroll(&self.scroll)
                .size_full()
                .py_2()
                .into_any_element()
        };
        div()
            .id("recent-list")
            .test_support()
            .key_context(CONTEXT)
            .role(Role::List)
            .aria_label("Recent conversations")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.move_cursor(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.move_cursor(true, cx)))
            .on_action(cx.listener(|this, _: &Open, _, cx| {
                if let Some(index) = this.cursor_index() {
                    this.activate(index, cx);
                }
            }))
            .relative()
            .size_full()
            .child(content)
            .vertical_scrollbar(&self.scroll)
    }
}
