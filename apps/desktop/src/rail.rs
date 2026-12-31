//! One icon for each organization.

use std::time::Duration;

use gpui_kit::{
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonCustomVariant, ButtonVariants},
        menu::{ContextMenuExt, DropdownMenu, PopupMenuItem},
        tooltip::Tooltip,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    content::{local_clock, local_day},
    vm::AccountRow,
};

use crate::{
    accounts::Accounts, core, icons::IconName, image_loader::Picture, theme, when::duration_menu,
};

pub struct Rail {
    accounts: Entity<Accounts>,
    _changes: Subscription,
    /// Draws again when the pause is over.
    _pause: Task<()>,
}

impl Rail {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let accounts = Accounts::global(cx);
        let changes = cx.observe(&accounts, |_, _, cx| cx.notify());
        let mut this = Self {
            accounts,
            _changes: changes,
            _pause: Task::ready(()),
        };
        this.await_pause(cx);
        this
    }

    fn pause(&mut self, until: Option<i64>, cx: &mut Context<Self>) {
        if let Err(e) = core(cx).pause_notifications(until) {
            Accounts::notify(&e, cx);
        }
        self.await_pause(cx);
        cx.notify();
    }

    fn await_pause(&mut self, cx: &mut Context<Self>) {
        let core = core(cx);
        self._pause = cx.spawn(async move |this, cx| {
            // each minute, as the clock of a timer can stand still while the computer sleeps
            while let Ok(Some(_)) = core.notifications_paused() {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
            }
            let _ = this.update(cx, |_, cx| cx.notify());
        });
    }

    fn notifications(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let until = core(cx).notifications_paused().ok().flatten();
        let (icon, label) = match until {
            Some(until) => {
                let until = format!("{} {}", local_day(until), local_clock(until));
                (
                    IconName::BellOff,
                    format!("Notifications paused until {until}"),
                )
            }
            None => (IconName::Bell, "Pause notifications".into()),
        };
        let this = cx.weak_entity();
        let theme = cx.theme();
        let look = ButtonCustomVariant::new(cx)
            .foreground(theme.sidebar_foreground)
            .hover(theme.sidebar_accent)
            .active(theme.sidebar_accent);
        Button::new("notifications")
            .custom(look)
            .icon(icon)
            .accessibility_label(label.clone())
            .tooltip(label)
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                let (set, end) = (this.clone(), this.clone());
                let menu = menu.when(until.is_some(), |menu| {
                    menu.item(PopupMenuItem::new("Resume notifications").on_click(
                        move |_, _, cx| {
                            let _ = end.update(cx, |this, cx| this.pause(None, cx));
                        },
                    ))
                });
                duration_menu(menu, "Pause notifications until", move |at, _, cx| {
                    let _ = set.update(cx, |this, cx| this.pause(Some(at), cx));
                })
            })
    }

    fn organization(&self, row: &AccountRow, active: bool, cx: &App) -> impl IntoElement {
        let id = row.id;
        let theme = cx.theme();
        let name = SharedString::from(row.name.clone());
        let label = match row.badge {
            0 => name.clone(),
            n => format!("{name}, {n} unread").into(),
        };
        let (show, menu) = (self.accounts.clone(), self.accounts.clone());
        let icon = button(("account", id as u64).into(), label, name, cx)
            .when(active, |b| b.border_color(theme.sidebar_accent_foreground))
            .bg(theme.sidebar_accent)
            .text_color(theme.sidebar_accent_foreground)
            .font_weight(FontWeight::BOLD)
            .child(
                Picture::new(id, row.icon_url.clone())
                    .round(px(6.))
                    .fallback(div().child(initial(&row.name))),
            )
            .on_click(move |_, _, cx| show.update(cx, |accounts, cx| accounts.activate(id, cx)))
            .context_menu(move |popup, _, _| {
                let accounts = menu.clone();
                popup.item(PopupMenuItem::new("Sign out").on_click(move |_, _, cx| {
                    accounts.update(cx, |accounts, cx| accounts.sign_out(id, cx));
                }))
            });
        // next to the icon, whose border would cover them
        div()
            .relative()
            .child(icon)
            .when(row.badge > 0, |b| {
                b.child(badge(row.badge).absolute().top(px(-6.)).right(px(-8.)))
            })
            .when(row.badge == 0 && row.has_unread, |b| {
                let dot = div().absolute().top(px(-3.)).right(px(-3.)).size(px(9.));
                b.child(dot.rounded_full().bg(theme.sidebar_accent_foreground))
            })
    }
}

fn initial(name: &str) -> String {
    let first = name.trim().chars().next();
    first.unwrap_or('?').to_uppercase().collect()
}

/// The number of messages that ask for attention.
pub fn badge(count: u32) -> Div {
    let text = if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    };
    div()
        .flex_none()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(5.))
        .rounded_full()
        .bg(theme::badge())
        .text_color(white())
        .text_size(px(12.))
        .line_height(px(18.))
        .text_center()
        .font_weight(FontWeight::BOLD)
        .child(text)
}

fn button(
    id: ElementId,
    label: SharedString,
    tooltip: SharedString,
    cx: &App,
) -> impl StatefulInteractiveElement + ParentElement + Styled + IntoElement + use<> {
    let theme = cx.theme();
    let ring = theme.ring;
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .relative()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_2()
        .border_color(transparent_black())
        .cursor_pointer()
        .focus_visible(|style| style.border_color(ring))
        .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
}

impl Render for Rail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accounts = self.accounts.read(cx);
        let active = accounts
            .active()
            .filter(|_| !accounts.adding)
            .map(|row| row.id);
        let rows: Vec<_> = accounts
            .rows
            .iter()
            .map(|row| self.organization(row, Some(row.id) == active, cx))
            .collect();
        let notifications = self.notifications(cx);
        let theme = cx.theme();
        v_flex()
            .id("rail")
            .w(px(64.))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .items_center()
            .gap_3()
            .py_3()
            .bg(theme.sidebar)
            .children(rows)
            .child(
                button(
                    "add-account".into(),
                    "Add organization".into(),
                    "Add organization".into(),
                    cx,
                )
                .text_color(theme.sidebar_foreground)
                .hover(|style| style.bg(theme.sidebar_accent))
                .child(Icon::new(IconName::Plus))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.accounts.update(cx, |accounts, cx| {
                        accounts.adding = true;
                        cx.notify();
                    });
                })),
            )
            .child(div().flex_1())
            .child(notifications)
    }
}
