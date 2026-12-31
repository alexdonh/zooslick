//! Channels and direct messages of one account.

use std::{ops::Range, rc::Rc};

use async_channel::Receiver;
use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable, VirtualListScrollHandle,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
        v_flex, v_virtual_list,
    },
    prelude::*,
    *,
};
use zooslick_core::vm::{
    self, Availability, CHANNEL_COLORS, ChannelRow, DmRow, ListDiff, PersonRow, Section,
    SidebarFilter, SidebarKey, SidebarRow, TimelineTarget,
};

use crate::{
    accounts::Accounts,
    core,
    dialog::{confirm, follow},
    icons::IconName,
    image_loader::Picture,
    key,
    keymap::OpenSettings,
    list_page::{Page, request},
    people::{bot_badge, describe, person_label, presence_dot, status_image},
    rail::badge,
    theme,
};

actions!(sidebar, [Previous, Next, Open, Collapse, Expand]);

const CONTEXT: &str = "Sidebar";
const ROW_HEIGHT: Pixels = px(28.);

pub(crate) fn init(cx: &mut App) {
    let keys = [
        key("up", Previous, Some(CONTEXT), cx),
        key("down", Next, Some(CONTEXT), cx),
        key("enter", Open, Some(CONTEXT), cx),
        key("space", Open, Some(CONTEXT), cx),
        key("left", Collapse, Some(CONTEXT), cx),
        key("right", Expand, Some(CONTEXT), cx),
    ];
    cx.bind_keys(keys);
}

pub enum SidebarEvent {
    Open(TimelineTarget),
    OpenUnreads,
    OpenFeed,
    OpenDms,
    OpenThreads,
    OpenPage(Page),
    OpenMyFiles,
    Browse,
    NewMessage,
    Invite,
    SetStatus,
    ShowMe,
    Collapse(Section, bool),
    Filter(SidebarFilter),
}

pub struct Sidebar {
    account: i64,
    rows: Vec<SidebarRow>,
    filter: SidebarFilter,
    filter_input: Entity<InputState>,
    /// What the window shows.
    open: Option<SidebarKey>,
    /// Where the arrow keys are.
    cursor: Option<SidebarKey>,
    focus: FocusHandle,
    scroll: VirtualListScrollHandle,
    me: Option<PersonRow>,
    _filter: Subscription,
    _updates: Task<()>,
    _changes: Task<()>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(
        account: i64,
        updates: Receiver<Vec<ListDiff<SidebarRow>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Filter…")
                .clean_on_escape()
        });
        let filter_sub = cx.subscribe_in(
            &filter_input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Change => {
                    let query = input.read(cx).value().to_string();
                    if this.filter.query != query {
                        this.filter.query = query;
                        cx.emit(SidebarEvent::Filter(this.filter.clone()));
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(index) = this.rows.iter().position(|row| row.target().is_some()) {
                        window.focus(&this.focus, cx);
                        this.activate(index, None, cx);
                    }
                }
                _ => {}
            },
        );
        let updates = cx.spawn(async move |this, cx| {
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
        let mut this = Self {
            account,
            rows: vec![],
            filter: SidebarFilter::default(),
            filter_input,
            open: None,
            cursor: None,
            focus: cx.focus_handle(),
            scroll: VirtualListScrollHandle::new(),
            me: None,
            _filter: filter_sub,
            _updates: updates,
            _changes: follow(account, Self::refresh_me, cx),
        };
        this.refresh_me(cx);
        this
    }

    fn refresh_me(&mut self, cx: &mut Context<Self>) {
        let me = core(cx).me(self.account).ok();
        if me != self.me {
            self.me = me;
            cx.notify();
        }
    }

    fn toggle_unread_only(&mut self, cx: &mut Context<Self>) {
        self.filter.unread_only = !self.filter.unread_only;
        cx.emit(SidebarEvent::Filter(self.filter.clone()));
        cx.notify();
    }

    fn set_show_inactive(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.filter.show_inactive != show {
            self.filter.show_inactive = show;
            cx.emit(SidebarEvent::Filter(self.filter.clone()));
            cx.notify();
        }
    }

    /// Filter box and "unread only" toggle at the top of the sidebar.
    fn filter_bar(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let unread_only = self.filter.unread_only;
        let look = if unread_only {
            ButtonCustomVariant::new(cx)
                .color(theme.sidebar_primary)
                .foreground(theme.sidebar_primary_foreground)
                .hover(theme.sidebar_primary)
                .active(theme.sidebar_primary)
        } else {
            ButtonCustomVariant::new(cx)
                .foreground(theme.sidebar_foreground)
                .hover(theme.sidebar_accent)
                .active(theme.sidebar_accent)
        };
        let label = if unread_only {
            "Showing unread only"
        } else {
            "Show unread only"
        };
        h_flex()
            .flex_none()
            .px_2()
            .pb_2()
            .gap_1()
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.filter_input)
                        .id("sidebar-filter")
                        .small()
                        .cleanable(true)
                        .aria_label("Filter channels and direct messages"),
                ),
            )
            .child(
                Button::new("sidebar-unread-only")
                    .custom(look)
                    .small()
                    .icon(IconName::ListFilter)
                    .accessibility_label(label)
                    .tooltip(label)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_unread_only(cx))),
            )
    }

    /// Our own picture, with what others see of us.
    fn me(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let me = self.me.as_ref()?;
        let theme = cx.theme();
        let look = ButtonCustomVariant::new(cx)
            .foreground(theme.sidebar_foreground)
            .hover(theme.sidebar_accent)
            .active(theme.sidebar_accent);
        let dot = me.availability;
        let dot = dot.map(|availability| presence_dot(availability, theme.sidebar, cx));
        let content = h_flex()
            .w_full()
            .gap_2()
            .child(
                div()
                    .relative()
                    .size(px(24.))
                    .flex_none()
                    .child(Picture::new(self.account, me.avatar_url.clone()).round(px(4.)))
                    .children(dot),
            )
            .child(div().min_w_0().truncate().child(me.name.clone()))
            .children(
                me.status_emoji
                    .as_ref()
                    .map(|status| status_image(self.account, status, px(16.))),
            )
            .child(div().flex_1());
        let (account, this) = (self.account, cx.weak_entity());
        // `None` where the organization has no presence at all
        let is_invisible = me.availability.map(|now| now == Availability::Offline);
        let button = Button::new("me")
            .custom(look)
            .w_full()
            .accessibility_label(format!("You: {}", person_label(me)))
            .child(content)
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, cx| {
                let item = |label: &'static str, event: fn() -> SidebarEvent| {
                    let this = this.clone();
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let _ = this.update(cx, |_, cx| cx.emit(event()));
                    })
                };
                let can_invite = core(cx)
                    .invite_capabilities(account)
                    .is_ok_and(|c| c.can_invite_by_email || c.can_create_invite_link);
                let menu = menu
                    .item(item("Set a status…", || SidebarEvent::SetStatus))
                    .item(item("Profile", || SidebarEvent::ShowMe))
                    .item(item("My files", || SidebarEvent::OpenMyFiles))
                    .item(PopupMenuItem::new("Settings…").on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(OpenSettings), cx);
                    }))
                    .separator();
                let menu = if can_invite {
                    menu.item(item("Invite people…", || SidebarEvent::Invite))
                } else {
                    menu
                };
                let menu = menu.item(PopupMenuItem::new("Organization settings").on_click(
                    move |_, _, cx| match core(cx).organization_settings_url(account) {
                        Ok(url) => cx.open_url(&url),
                        Err(e) => Accounts::notify(&e, cx),
                    },
                ));
                let Some(is_invisible) = is_invisible else {
                    return menu;
                };
                let label = match is_invisible {
                    true => "Show when I am active",
                    false => "Go invisible",
                };
                menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    let core = core(cx);
                    let set = async move { core.set_invisible(account, !is_invisible).await };
                    request(set, cx);
                }))
            });
        Some(div().flex_none().px_2().pt_2().child(button))
    }

    /// Marks what is open now.
    pub fn show_open(&mut self, target: &TimelineTarget, cx: &mut Context<Self>) {
        let key = match target {
            TimelineTarget::Topic { channel_id, .. }
            | TimelineTarget::NewThread { channel_id, .. } => SidebarKey::Channel(*channel_id),
            TimelineTarget::Dm { user_ids } => SidebarKey::Dm(user_ids.clone()),
        };
        self.cursor = Some(key.clone());
        self.open = Some(key);
        cx.notify();
    }

    /// What is open has no row.
    pub fn show_none(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    /// Marks a row that is no conversation.
    pub fn show_list(&mut self, key: SidebarKey, cx: &mut Context<Self>) {
        self.cursor = Some(key.clone());
        self.open = Some(key);
        cx.notify();
    }

    /// The conversation next to the open one.
    pub fn next(&self, down: bool, only_unread: bool) -> Option<TimelineTarget> {
        vm::next_place(&self.rows, self.open.as_ref(), down, only_unread)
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

    /// With `collapse`, only for sections and inactive channels; `None` turns it over.
    fn activate(&mut self, index: usize, collapse: Option<bool>, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        self.cursor = Some(row.key());
        let event = match row {
            SidebarRow::Section {
                section,
                is_collapsed,
            } => SidebarEvent::Collapse(section.clone(), collapse.unwrap_or(!is_collapsed)),
            SidebarRow::Inactive { is_expanded, .. } => {
                let show = match collapse {
                    Some(c) => !c,
                    None => !*is_expanded,
                };
                self.set_show_inactive(show, cx);
                return;
            }
            _ if collapse.is_some() => return,
            SidebarRow::Unreads { .. } => SidebarEvent::OpenUnreads,
            SidebarRow::Feed => SidebarEvent::OpenFeed,
            SidebarRow::Threads { .. } => SidebarEvent::OpenThreads,
            SidebarRow::Activity { .. } => SidebarEvent::OpenPage(Page::Activity),
            SidebarRow::Later => SidebarEvent::OpenPage(Page::Later),
            SidebarRow::Outgoing { .. } => SidebarEvent::OpenPage(Page::Outgoing),
            row => match row.target() {
                Some(target) => SidebarEvent::Open(target),
                None => return,
            },
        };
        cx.emit(event);
        cx.notify();
    }

    fn activate_cursor(&mut self, collapse: Option<bool>, cx: &mut Context<Self>) {
        if let Some(index) = self.cursor_index() {
            self.activate(index, collapse, cx);
        }
    }

    fn rows(&self, range: Range<usize>, has_focus: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let account = self.account;
        let draw = |index: usize| {
            let row = &self.rows[index];
            let key = row.key();
            let is_open = self.open.as_ref() == Some(&key);
            let has_cursor = has_focus && self.cursor.as_ref() == Some(&key);
            let (id, label, content, is_unread, is_muted) = match row {
                SidebarRow::Unreads { unread } => (
                    "unreads".into(),
                    label("Unreads", *unread, 0, false),
                    list_content(IconName::Inbox, "Unreads", *unread),
                    *unread > 0,
                    false,
                ),
                SidebarRow::Feed => (
                    "feed".into(),
                    "All messages".into(),
                    list_content(IconName::MessagesSquare, "All messages", 0),
                    false,
                    false,
                ),
                SidebarRow::Threads { unread } => (
                    "threads".into(),
                    label("Threads", *unread, 0, false),
                    list_content(IconName::MessageSquareText, "Threads", *unread),
                    *unread > 0,
                    false,
                ),
                SidebarRow::Activity { unread } => (
                    "activity".into(),
                    label("Activity", *unread, 0, false),
                    list_content(IconName::AtSign, "Activity", *unread),
                    *unread > 0,
                    false,
                ),
                SidebarRow::Later => (
                    "later".into(),
                    "Later".into(),
                    list_content(IconName::Bookmark, "Later", 0),
                    false,
                    false,
                ),
                SidebarRow::Outgoing { drafts, has_failed } => (
                    "outgoing".into(),
                    outgoing_label(*drafts, *has_failed),
                    outgoing_content(*drafts, has_failed.then_some(theme.danger)),
                    false,
                    false,
                ),
                SidebarRow::Section {
                    section,
                    is_collapsed,
                } => (
                    ElementId::Name(format!("section-{}", section_name(section)).into()),
                    section_name(section),
                    section_content(section, *is_collapsed).children(match section {
                        Section::Channels => vec![section_button(
                            "browse",
                            IconName::Plus,
                            "Browse channels",
                            || SidebarEvent::Browse,
                            cx,
                        )],
                        Section::Dms => vec![
                            section_button(
                                "all-dms",
                                IconName::List,
                                "All direct messages",
                                || SidebarEvent::OpenDms,
                                cx,
                            ),
                            section_button(
                                "new-message",
                                IconName::Plus,
                                "New message",
                                || SidebarEvent::NewMessage,
                                cx,
                            ),
                        ],
                        _ => vec![],
                    }),
                    false,
                    false,
                ),
                SidebarRow::Inactive { count, is_expanded } => {
                    let title = match *count {
                        1 => "1 inactive channel".to_owned(),
                        n => format!("{n} inactive channels"),
                    };
                    (
                        "section-inactive".into(),
                        title.clone().into(),
                        inactive_content(title, *is_expanded),
                        false,
                        true,
                    )
                }
                SidebarRow::Channel(row) => (
                    ("channel", row.id).into(),
                    label(&row.name, row.unread, row.mentions, row.is_muted),
                    channel_content_styled(row, (!is_open).then_some(theme.sidebar)),
                    row.unread > 0,
                    row.is_muted,
                ),
                SidebarRow::Dm(row) => (
                    ElementId::Name(format!("dm-{:?}", row.user_ids).into()),
                    dm_label(row),
                    dm_content(account, row, theme.sidebar_accent, theme.sidebar, cx),
                    row.unread > 0,
                    false,
                ),
            };
            let bright = theme.sidebar_accent_foreground;
            let item = h_flex()
                .id(id)
                .test_support()
                .role(Role::TreeItem)
                .aria_label(label)
                .aria_selected(is_open)
                .h(ROW_HEIGHT)
                .px_2()
                .gap_2()
                .rounded(px(6.))
                .border_1()
                .border_color(transparent_black())
                .cursor_pointer()
                .when(is_muted && !is_open, |row| row.opacity(0.6))
                .when(is_unread, |row| {
                    row.text_color(bright).font_weight(FontWeight::BOLD)
                })
                .when(is_open, |row| {
                    row.bg(theme.sidebar_primary)
                        .text_color(theme.sidebar_primary_foreground)
                })
                .when(!is_open, |row| {
                    row.hover(|style| style.bg(theme.sidebar_accent))
                })
                .when(has_cursor, |row| row.border_color(theme.ring))
                .child(content)
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.activate(index, None, cx);
                }));
            let wrapped = match row {
                SidebarRow::Channel(channel) => {
                    let channel = channel.clone();
                    item.context_menu(move |menu, window, cx| {
                        channel_menu(account, &channel, menu, window, cx)
                    })
                    .into_any_element()
                }
                SidebarRow::Dm(dm) => {
                    let dm = dm.clone();
                    item.context_menu(move |menu, _, _| dm_menu(account, &dm, menu))
                        .into_any_element()
                }
                _ => item.into_any_element(),
            };
            // the frame of a list row has to be as wide as the list, so the gaps are inside
            div()
                .w_full()
                .px_2()
                .pt(gap_above(row))
                .child(wrapped)
                .into_any_element()
        };
        range.map(draw).collect()
    }
}

fn channel_menu(
    account: i64,
    row: &ChannelRow,
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let channel_id = row.id;
    let channel_name = row.name.clone();
    let current_color = row.color.clone();
    let is_muted = row.is_muted;
    let is_pinned = row.is_pinned;
    let leaves_for_good = row.leaves_for_good;
    let target = TimelineTarget::Topic {
        channel_id,
        topic: String::new(),
    };

    let mark_target = target.clone();
    let copy_target = target;
    let mute_label = if is_muted {
        "Unmute channel"
    } else {
        "Mute channel"
    };
    let pin_label = if is_pinned {
        "Unpin from top"
    } else {
        "Pin to top"
    };

    menu.item(
        PopupMenuItem::new("Mark as read").on_click(move |_, _, cx| {
            let core = core(cx);
            let target = mark_target.clone();
            request(
                async move { core.mark_read(account, Some(target)).await },
                cx,
            );
        }),
    )
    .item(PopupMenuItem::new(mute_label).on_click(move |_, _, cx| {
        let core = core(cx);
        request(
            async move { core.set_channel_muted(account, channel_id, !is_muted).await },
            cx,
        );
    }))
    .item(PopupMenuItem::new(pin_label).on_click(move |_, _, cx| {
        let core = core(cx);
        request(
            async move { core.star_channel(account, channel_id, !is_pinned).await },
            cx,
        );
    }))
    .submenu("Color", window, cx, move |sub, _, _| {
        let mut sub = sub.scrollable(true).max_h(px(300.));
        for &(hex, name) in CHANNEL_COLORS {
            let is_current = current_color.eq_ignore_ascii_case(hex);
            let swatch = theme::hex_color(hex);
            let item = PopupMenuItem::element(move |_, cx| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .size(px(12.))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_color(cx.theme().border)
                            .when_some(swatch, |el, color| el.bg(color)),
                    )
                    .child(name)
            })
            .accessibility_label(name)
            .checked(is_current)
            .on_click(move |_, _, cx| {
                let core = core(cx);
                let color = hex.to_owned();
                request(
                    async move { core.set_channel_color(account, channel_id, color).await },
                    cx,
                );
            });
            sub = sub.item(item);
        }
        sub
    })
    .item(PopupMenuItem::new("Copy link").on_click(move |_, _, cx| {
        match core(cx).conversation_link(account, &copy_target) {
            Ok(link) => cx.write_to_clipboard(ClipboardItem::new_string(link)),
            Err(e) => Accounts::notify(&e, cx),
        }
    }))
    .separator()
    .item(
        PopupMenuItem::new("Leave channel")
            .danger()
            .on_click(move |_, window, cx| {
                let leave = move |cx: &mut App| {
                    let core = core(cx);
                    request(
                        async move { core.leave_channel(account, channel_id).await },
                        cx,
                    );
                };
                if leaves_for_good {
                    confirm(
                        format!("Leave {channel_name}?"),
                        "It is private: only someone in it can bring you back.",
                        "Leave",
                        true,
                        leave,
                        window,
                        cx,
                    );
                } else {
                    leave(cx);
                }
            }),
    )
}

fn dm_menu(account: i64, row: &DmRow, menu: PopupMenu) -> PopupMenu {
    let target = TimelineTarget::Dm {
        user_ids: row.user_ids.clone(),
    };
    let mark_target = target.clone();
    let copy_target = target;
    let menu = menu
        .item(
            PopupMenuItem::new("Mark as read").on_click(move |_, _, cx| {
                let core = core(cx);
                let target = mark_target.clone();
                request(
                    async move { core.mark_read(account, Some(target)).await },
                    cx,
                );
            }),
        )
        .item(PopupMenuItem::new("Copy link").on_click(move |_, _, cx| {
            match core(cx).conversation_link(account, &copy_target) {
                Ok(link) => cx.write_to_clipboard(ClipboardItem::new_string(link)),
                Err(e) => Accounts::notify(&e, cx),
            }
        }));
    if let [other_id] = row.user_ids.as_slice() {
        let user_id = *other_id;
        menu.separator()
            .item(PopupMenuItem::new("Mute person").on_click(move |_, _, cx| {
                let core = core(cx);
                request(
                    async move { core.mute_person(account, user_id, true).await },
                    cx,
                );
            }))
    } else {
        menu
    }
}

fn section_name(section: &Section) -> SharedString {
    match section {
        Section::Starred => "Starred".into(),
        Section::Channels => "Channels".into(),
        Section::Dms => "Direct messages".into(),
        Section::Folder { name, .. } => name.clone().into(),
    }
}

/// Sets a group apart from the rows of the one before.
fn gap_above(row: &SidebarRow) -> Pixels {
    match row {
        SidebarRow::Section { .. } => px(14.),
        _ => px(0.),
    }
}

/// What a screen reader says.
fn label(name: &str, unread: u32, mentions: u32, is_muted: bool) -> SharedString {
    let mut label = name.to_owned();
    if unread > 0 {
        label += &format!(", {unread} unread");
    }
    if mentions > 0 {
        label += &format!(", {mentions} for you");
    }
    if is_muted {
        label += ", muted";
    }
    label.into()
}

fn section_content(section: &Section, is_collapsed: bool) -> Div {
    let icon = match is_collapsed {
        true => IconName::ChevronRight,
        false => IconName::ChevronDown,
    };
    h_flex()
        .size_full()
        .gap_2()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .child(Icon::new(icon).small())
        .child(name(section_name(section).to_uppercase()))
}

fn inactive_content(title: String, is_expanded: bool) -> Div {
    let icon = match is_expanded {
        true => IconName::ChevronDown,
        false => IconName::ChevronRight,
    };
    h_flex()
        .size_full()
        .gap_2()
        .text_size(px(13.))
        .child(Icon::new(icon).small())
        .child(name(title))
}

/// Does something with the list below.
fn section_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    event: fn() -> SidebarEvent,
    cx: &Context<Sidebar>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let look = ButtonCustomVariant::new(cx)
        .foreground(theme.sidebar_foreground)
        .hover(theme.sidebar_border)
        .active(theme.sidebar_border);
    Button::new(id)
        .custom(look)
        .xsmall()
        .icon(icon)
        .accessibility_label(label)
        .tooltip(label)
        .on_click(cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            cx.emit(event());
        }))
}

fn list_content(icon: IconName, title: &'static str, unread: u32) -> Div {
    h_flex()
        .size_full()
        .gap_2()
        .child(Icon::new(icon).small())
        .child(name(title))
        .when(unread > 0, |div| div.child(badge(unread)))
}

fn outgoing_label(drafts: u32, has_failed: bool) -> SharedString {
    let mut label = match drafts {
        0 => "Drafts & sent".to_owned(),
        1 => "Drafts & sent, 1 draft".to_owned(),
        _ => format!("Drafts & sent, {drafts} drafts"),
    };
    if has_failed {
        label += ", a scheduled message could not be sent";
    }
    label.into()
}

/// Drafts are not news, so their number has no badge. `failed` is the color of the mark.
fn outgoing_content(drafts: u32, failed: Option<Hsla>) -> Div {
    list_content(IconName::FilePen, "Drafts & sent", 0)
        .when(drafts > 0, |div| {
            div.child(gpui_kit::div().text_size(px(12.)).child(drafts.to_string()))
        })
        .children(failed.map(|color| Icon::new(IconName::TriangleAlert).small().text_color(color)))
}

pub(crate) fn channel_content(row: &ChannelRow, behind: Hsla) -> Div {
    channel_content_styled(row, Some(behind))
}

/// `behind` is the color behind the row; without it the icon looks like the text.
fn channel_content_styled(row: &ChannelRow, behind: Option<Hsla>) -> Div {
    let icon = match row.is_private {
        true => IconName::Lock,
        false => IconName::Hash,
    };
    let tint = behind.and_then(|behind| theme::channel_color(&row.color, behind));
    h_flex()
        .size_full()
        .gap_2()
        .child(
            Icon::new(icon)
                .small()
                .when_some(tint, |el, color| el.text_color(color)),
        )
        .child(name(row.name.clone()))
        .when(row.mentions > 0, |div| div.child(badge(row.mentions)))
}

fn dm_label(row: &DmRow) -> SharedString {
    let name = match row.availability {
        Some(availability) => format!("{}, {}", row.name, describe(availability)),
        None => row.name.clone(),
    };
    label(&name, row.unread, row.unread, false)
}

/// `around` is the color behind the row.
pub(crate) fn dm_content(
    account: i64,
    row: &DmRow,
    background: Hsla,
    around: Hsla,
    cx: &App,
) -> Div {
    let initial = match row.user_ids.len() {
        0 | 1 => row.name.chars().take(1).collect::<String>().to_uppercase(),
        n => n.to_string(),
    };
    let initial = div().child(initial);
    let picture = match row.avatar_url.clone() {
        Some(url) => Picture::new(account, url)
            .round(px(4.))
            .fallback(initial)
            .into_any_element(),
        None => initial.into_any_element(),
    };
    h_flex()
        .size_full()
        .gap_2()
        .child(
            div()
                .relative()
                .size(px(20.))
                .flex_none()
                .rounded(px(4.))
                .bg(background)
                .text_size(px(12.))
                .line_height(px(20.))
                .text_center()
                .child(picture)
                .children(
                    row.availability
                        .map(|availability| presence_dot(availability, around, cx)),
                ),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().min_w_0().truncate().child(row.name.clone()))
                .when(row.is_bot, |line| line.child(bot_badge(cx)))
                .children(
                    row.status_emoji
                        .as_ref()
                        .map(|status| status_image(account, status, px(16.))),
                ),
        )
        .when(row.unread > 0, |div| div.child(badge(row.unread)))
}

fn name(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}

impl Focusable for Sidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_focus = self.focus.is_focused(window);
        let theme = cx.theme();
        let heights = self.rows.iter().map(gap_above);
        let sizes = heights.map(|gap| size(px(0.), ROW_HEIGHT + gap)).collect();
        let list = v_virtual_list(
            cx.entity(),
            "rows",
            Rc::new(sizes),
            move |this, range, _, cx| this.rows(range, has_focus, cx),
        );
        let empty =
            self.rows.is_empty() && (!self.filter.query.is_empty() || self.filter.unread_only);
        let body = if empty {
            let text = match (!self.filter.query.is_empty(), self.filter.unread_only) {
                (true, _) => "No matching channels or direct messages.",
                (false, true) => "No unread conversations.",
                _ => "",
            };
            div()
                .size_full()
                .px_3()
                .py_4()
                .text_size(px(13.))
                .opacity(0.75)
                .child(text)
                .into_any_element()
        } else {
            list.track_scroll(&self.scroll)
                .size_full()
                .into_any_element()
        };
        v_flex()
            .id("sidebar")
            .test_support()
            .size_full()
            .py_2()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(self.filter_bar(cx))
            .child(
                div()
                    .id("sidebar-tree")
                    .key_context(CONTEXT)
                    .role(Role::Tree)
                    .aria_label("Channels and direct messages")
                    .track_focus(&self.focus)
                    .tab_index(0)
                    .on_action(cx.listener(|this, _: &Previous, _, cx| this.move_cursor(false, cx)))
                    .on_action(cx.listener(|this, _: &Next, _, cx| this.move_cursor(true, cx)))
                    .on_action(cx.listener(|this, _: &Open, _, cx| this.activate_cursor(None, cx)))
                    .on_action(
                        cx.listener(|this, _: &Collapse, _, cx| {
                            this.activate_cursor(Some(true), cx)
                        }),
                    )
                    .on_action(
                        cx.listener(|this, _: &Expand, _, cx| {
                            this.activate_cursor(Some(false), cx)
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .child(body),
            )
            .children(self.me(cx))
    }
}
