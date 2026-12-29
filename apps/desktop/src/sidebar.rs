//! Channels and direct messages of one account.

use std::ops::Range;

use async_channel::Receiver;
use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        v_flex,
    },
    prelude::*,
    *,
};
use zoolip_core::vm::TimelineTarget;
use zoolip_core::vm::{
    self, Availability, ChannelRow, DmRow, ListDiff, PersonRow, Section, SidebarKey, SidebarRow,
};

use crate::{
    core,
    dialog::follow,
    icons::IconName,
    image_loader::Picture,
    key,
    keymap::OpenSettings,
    list_page::{Page, request},
    people::{describe, person_label, presence_dot, status_image},
    rail::badge,
};

actions!(sidebar, [Previous, Next, Open, Collapse, Expand]);

const CONTEXT: &str = "Sidebar";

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
    OpenThreads,
    OpenPage(Page),
    Browse,
    NewMessage,
    SetStatus,
    ShowMe,
    Collapse(Section, bool),
}

pub struct Sidebar {
    account: i64,
    rows: Vec<SidebarRow>,
    /// What the window shows.
    open: Option<SidebarKey>,
    /// Where the arrow keys are.
    cursor: Option<SidebarKey>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    me: Option<PersonRow>,
    _updates: Task<()>,
    _changes: Task<()>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(
        account: i64,
        updates: Receiver<Vec<ListDiff<SidebarRow>>>,
        cx: &mut Context<Self>,
    ) -> Self {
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
            open: None,
            cursor: None,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            me: None,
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
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                let item = |label: &'static str, event: fn() -> SidebarEvent| {
                    let this = this.clone();
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let _ = this.update(cx, |_, cx| cx.emit(event()));
                    })
                };
                let menu = menu
                    .item(item("Set a status…", || SidebarEvent::SetStatus))
                    .item(item("Profile", || SidebarEvent::ShowMe))
                    .item(PopupMenuItem::new("Settings…").on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(OpenSettings), cx);
                    }));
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

    /// With `collapse`, only for sections; `None` turns it over.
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
            _ if collapse.is_some() => return,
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
        let draw = |index: usize| {
            let row = &self.rows[index];
            let key = row.key();
            let is_open = self.open.as_ref() == Some(&key);
            let has_cursor = has_focus && self.cursor.as_ref() == Some(&key);
            let (id, label, content, is_unread, is_muted) = match row {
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
                        Section::Channels => Some(add_button(
                            "browse",
                            "Browse channels",
                            || SidebarEvent::Browse,
                            cx,
                        )),
                        Section::Dms => Some(add_button(
                            "new-message",
                            "New message",
                            || SidebarEvent::NewMessage,
                            cx,
                        )),
                        _ => None,
                    }),
                    false,
                    false,
                ),
                SidebarRow::Channel(row) => (
                    ("channel", row.id).into(),
                    label(&row.name, row.unread, row.mentions, row.is_muted),
                    channel_content(row),
                    row.unread > 0,
                    row.is_muted,
                ),
                SidebarRow::Dm(row) => (
                    ElementId::Name(format!("dm-{:?}", row.user_ids).into()),
                    dm_label(row),
                    dm_content(self.account, row, theme.sidebar_accent, theme.sidebar, cx),
                    row.unread > 0,
                    false,
                ),
            };
            let bright = theme.sidebar_accent_foreground;
            // the frame of a list row has to be as wide as the list, so the gaps are inside
            div()
                .w_full()
                .px_2()
                .child(
                    h_flex()
                        .id(id)
                        .test_support()
                        .role(Role::TreeItem)
                        .aria_label(label)
                        .aria_selected(is_open)
                        .h(px(28.))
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
                        })),
                )
                .into_any_element()
        };
        range.map(draw).collect()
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
        .text_size(px(14.))
        .child(Icon::new(icon).small())
        .child(name(section_name(section)))
}

/// Adds to the list.
fn add_button(
    id: &'static str,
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
        .icon(IconName::Plus)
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

pub(crate) fn channel_content(row: &ChannelRow) -> Div {
    let icon = match row.is_private {
        true => IconName::Lock,
        false => IconName::Hash,
    };
    h_flex()
        .size_full()
        .gap_2()
        .child(Icon::new(icon).small())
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
        let list = uniform_list(
            "rows",
            self.rows.len(),
            cx.processor(move |this, range, _, cx| this.rows(range, has_focus, cx)),
        );
        v_flex()
            .id("sidebar")
            .test_support()
            .key_context(CONTEXT)
            .role(Role::Tree)
            .aria_label("Channels and direct messages")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.move_cursor(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.move_cursor(true, cx)))
            .on_action(cx.listener(|this, _: &Open, _, cx| this.activate_cursor(None, cx)))
            .on_action(
                cx.listener(|this, _: &Collapse, _, cx| this.activate_cursor(Some(true), cx)),
            )
            .on_action(cx.listener(|this, _: &Expand, _, cx| this.activate_cursor(Some(false), cx)))
            .size_full()
            .py_2()
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .child(list.track_scroll(&self.scroll).flex_1())
            .children(self.me(cx))
    }
}
