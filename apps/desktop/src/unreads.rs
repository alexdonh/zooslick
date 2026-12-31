//! Unreads overview: all unmuted unread messages grouped by conversation, matching Zulip's inbox.

use std::collections::HashSet;

use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::vm::{
    TimelineStart, TimelineTarget, UnreadChannel, UnreadDm, UnreadOverview, UnreadTopic,
};

use crate::{
    accounts::Accounts,
    core,
    dialog::follow,
    icons::IconName,
    image_loader::Picture,
    list_page::{nothing, request},
    people::{describe, presence_dot, status_image},
    rail::badge,
    theme,
};

pub enum UnreadsEvent {
    Open(TimelineTarget, TimelineStart),
}

pub struct UnreadsView {
    account: i64,
    overview: Option<UnreadOverview>,
    /// Collapsed section keys (`"dms"` or `"ch-{id}"`).
    collapsed: HashSet<String>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _changes: Task<()>,
}

impl EventEmitter<UnreadsEvent> for UnreadsView {}

impl UnreadsView {
    pub fn open(account: i64, cx: &mut App) -> zooslack_core::Result<Entity<Self>> {
        let initial = core(cx).unreads(account)?;
        Ok(cx.new(|cx| Self {
            account,
            overview: Some(initial),
            collapsed: HashSet::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _changes: follow(account, Self::refresh, cx),
        }))
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        match core(cx).unreads(self.account) {
            Ok(overview) => {
                if self.overview.as_ref() != Some(&overview) {
                    self.overview = Some(overview);
                    cx.notify();
                }
            }
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    fn toggle(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    fn confirm_mark_all(&self, window: &mut Window, cx: &mut Context<Self>) {
        let account = self.account;
        window.open_alert_dialog(cx, move |dialog, _, _| {
            dialog
                .confirm()
                .title("Mark everything as read?")
                .description("All channels, threads and direct messages. This cannot be undone.")
                .ok_text("Mark as read")
                .on_ok(move |_, _, cx| {
                    let core = core(cx);
                    request(async move { core.mark_read(account, None).await }, cx);
                    true
                })
        });
    }

    fn render_dms(&self, dms: &[UnreadDm], cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let is_collapsed = self.collapsed.contains("dms");
        let total: u32 = dms.iter().map(|d| d.unread).sum();
        let account = self.account;
        let chevron = if is_collapsed {
            IconName::ChevronRight
        } else {
            IconName::ChevronDown
        };
        let header = h_flex()
            .id("unreads-dms-header")
            .test_support()
            .w_full()
            .h(px(36.))
            .px_3()
            .gap_2()
            .rounded(px(6.))
            .bg(theme.muted)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle("dms".into(), cx)))
            .child(Icon::new(chevron).small())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Direct messages"),
            )
            .child(badge(total))
            .child(
                Button::new("mark-dms-read")
                    .ghost()
                    .xsmall()
                    .icon(IconName::CheckCheck)
                    .accessibility_label("Mark all direct messages as read")
                    .tooltip("Mark all direct messages as read")
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let core = core(cx);
                        request(async move { core.mark_dms_read(account).await }, cx);
                    }),
            );
        let mut group = v_flex().gap_1().child(header);
        if !is_collapsed {
            for dm in dms {
                group = group.child(self.render_dm(dm, cx));
            }
        }
        group
    }

    fn render_dm(&self, dm: &UnreadDm, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let account = self.account;
        let target = dm.target();
        let mark_target = target.clone();
        let initial = match dm.user_ids.len() {
            0 | 1 => dm.name.chars().take(1).collect::<String>().to_uppercase(),
            n => n.to_string(),
        };
        let fallback = div().child(initial);
        let picture = match dm.avatar_url.clone() {
            Some(url) => Picture::new(account, url)
                .round(px(4.))
                .fallback(fallback)
                .into_any_element(),
            None => fallback.into_any_element(),
        };
        let mut label = dm.name.clone();
        if let Some(availability) = dm.availability {
            label += &format!(", {}", describe(availability));
        }
        label += &format!(", {} unread", dm.unread);
        h_flex()
            .id(ElementId::Name(
                format!("unread-dm-{:?}", dm.user_ids).into(),
            ))
            .test_support()
            .role(Role::ListItem)
            .aria_label(label)
            .w_full()
            .h(px(36.))
            .pl_6()
            .pr_3()
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.muted))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(UnreadsEvent::Open(
                    target.clone(),
                    TimelineStart::FirstUnread,
                ));
            }))
            .child(
                div()
                    .relative()
                    .size(px(20.))
                    .flex_none()
                    .rounded(px(4.))
                    .bg(theme.muted)
                    .text_size(px(11.))
                    .line_height(px(20.))
                    .text_center()
                    .child(picture)
                    .children(
                        dm.availability
                            .map(|a| presence_dot(a, theme.background, cx)),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(dm.name.clone()),
                    )
                    .children(
                        dm.status_emoji
                            .as_ref()
                            .map(|s| status_image(account, s, px(16.))),
                    ),
            )
            .child(unread_pill(dm.unread, dm.mentions > 0, cx))
            .child(
                Button::new(ElementId::Name(
                    format!("mark-dm-read-{:?}", dm.user_ids).into(),
                ))
                .ghost()
                .xsmall()
                .icon(IconName::Check)
                .accessibility_label(format!("Mark {} as read", dm.name))
                .tooltip("Mark as read")
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let core = core(cx);
                    let target = mark_target.clone();
                    request(
                        async move { core.mark_read(account, Some(target)).await },
                        cx,
                    );
                }),
            )
    }

    fn render_channel(&self, channel: &UnreadChannel, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let key = format!("ch-{}", channel.channel_id);
        let is_collapsed = self.collapsed.contains(&key);
        let account = self.account;
        let channel_id = channel.channel_id;
        let chevron = if is_collapsed {
            IconName::ChevronRight
        } else {
            IconName::ChevronDown
        };
        let icon = if channel.is_private {
            IconName::Lock
        } else {
            IconName::Hash
        };
        let tint = theme::channel_color(&channel.color, theme.muted);
        let toggle_key = key.clone();
        let header = h_flex()
            .id(("unreads-channel", channel_id))
            .test_support()
            .w_full()
            .h(px(36.))
            .px_3()
            .gap_2()
            .rounded(px(6.))
            .bg(theme.muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(toggle_key.clone(), cx)))
            .child(Icon::new(chevron).small())
            .child(
                Icon::new(icon)
                    .small()
                    .when_some(tint, |el, color| el.text_color(color)),
            )
            .child(
                div()
                    .id(("unreads-open-channel", channel_id))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|style| style.underline())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(UnreadsEvent::Open(
                            TimelineTarget::Topic {
                                channel_id,
                                topic: String::new(),
                            },
                            TimelineStart::FirstUnread,
                        ));
                    }))
                    .child(channel.name.clone()),
            )
            .child(unread_pill(channel.unread, channel.mentions > 0, cx))
            .child(
                Button::new(("mark-channel-read", channel_id))
                    .ghost()
                    .xsmall()
                    .icon(IconName::CheckCheck)
                    .accessibility_label(format!("Mark {} as read", channel.name))
                    .tooltip("Mark channel as read")
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let core = core(cx);
                        let target = TimelineTarget::Topic {
                            channel_id,
                            topic: String::new(),
                        };
                        request(
                            async move { core.mark_read(account, Some(target)).await },
                            cx,
                        );
                    }),
            );
        let mut group = v_flex().gap_1().child(header);
        if !is_collapsed {
            for topic in &channel.topics {
                group = group.child(self.render_topic(topic, cx));
            }
        }
        group
    }

    fn render_topic(&self, topic: &UnreadTopic, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let account = self.account;
        let channel_id = topic.channel_id;
        let raw_topic = topic.topic.clone();
        let target = topic.target();
        let mut aria = format!("{}, {} unread", topic.name, topic.unread);
        if topic.mentions > 0 {
            aria += &format!(", {} mentions", topic.mentions);
        }
        h_flex()
            .id(ElementId::Name(
                format!("unread-topic-{channel_id}-{}", topic.topic).into(),
            ))
            .test_support()
            .role(Role::ListItem)
            .aria_label(aria)
            .w_full()
            .h(px(34.))
            .pl_8()
            .pr_3()
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.muted))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(UnreadsEvent::Open(
                    target.clone(),
                    TimelineStart::FirstUnread,
                ));
            }))
            .when(topic.is_resolved, |row| {
                row.child(
                    Icon::new(IconName::Check)
                        .xsmall()
                        .text_color(theme.muted_foreground),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(topic.is_empty, |el| {
                        el.italic().text_color(theme.muted_foreground)
                    })
                    .when(!topic.is_empty, |el| el.font_weight(FontWeight::MEDIUM))
                    .child(topic.name.clone()),
            )
            .when(topic.mentions > 0, |row| {
                row.child(
                    Icon::new(IconName::AtSign)
                        .xsmall()
                        .text_color(theme::badge()),
                )
            })
            .child(unread_pill(topic.unread, topic.mentions > 0, cx))
            .child(
                Button::new(ElementId::Name(
                    format!("mark-topic-read-{channel_id}-{}", topic.topic).into(),
                ))
                .ghost()
                .xsmall()
                .icon(IconName::Check)
                .accessibility_label(format!("Mark {} as read", topic.name))
                .tooltip("Mark as read")
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let core = core(cx);
                    let topic = raw_topic.clone();
                    request(
                        async move { core.mark_topic_read(account, channel_id, topic).await },
                        cx,
                    );
                }),
            )
    }
}

fn unread_pill(count: u32, has_mention: bool, cx: &App) -> Div {
    if has_mention {
        return badge(count);
    }
    let theme = cx.theme();
    let text = if count > 999 {
        "999+".into()
    } else {
        count.to_string()
    };
    div()
        .flex_none()
        .min_w(px(22.))
        .h(px(18.))
        .px(px(6.))
        .rounded_full()
        .bg(theme.border)
        .text_color(theme.foreground)
        .text_size(px(12.))
        .line_height(px(18.))
        .text_center()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

impl Focusable for UnreadsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UnreadsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let total = self.overview.as_ref().map_or(0, |o| o.total);
        let subtitle = match total {
            0 => "All caught up".to_owned(),
            1 => "1 unread message".to_owned(),
            n => format!("{n} unread messages"),
        };
        let header = h_flex()
            .flex_none()
            .h(px(48.))
            .px_5()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(Icon::new(IconName::Inbox).small())
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child("Unreads"),
            )
            .child(
                div()
                    .id("unreads-total")
                    .test_support()
                    .aria_label(subtitle.clone())
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(subtitle),
            )
            .child(div().flex_1())
            .when(total > 0, |row| {
                row.child(
                    Button::new("unreads-mark-all")
                        .outline()
                        .small()
                        .icon(IconName::CheckCheck)
                        .label("Mark all read")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_mark_all(window, cx);
                        })),
                )
            });

        let body = match &self.overview {
            Some(overview) if overview.dms.is_empty() && overview.channels.is_empty() => {
                nothing("All caught up — no unread messages.", cx).into_any_element()
            }
            Some(overview) => {
                let mut list = v_flex()
                    .id("unreads-list")
                    .test_support()
                    .role(Role::List)
                    .aria_label("Unread conversations")
                    .track_scroll(&self.scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .px_5()
                    .py_3()
                    .gap_3();
                if overview.old_missing {
                    list = list.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted_foreground)
                            .child("Older unread messages are not listed."),
                    );
                }
                if !overview.dms.is_empty() {
                    list = list.child(self.render_dms(&overview.dms, cx));
                }
                for channel in &overview.channels {
                    list = list.child(self.render_channel(channel, cx));
                }
                list.into_any_element()
            }
            None => nothing("Loading…", cx).into_any_element(),
        };

        v_flex()
            .id("unreads-view")
            .test_support()
            .track_focus(&self.focus)
            .tab_index(0)
            .size_full()
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
