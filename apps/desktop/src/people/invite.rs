//! Invite people to the organization by email or reusable link.

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    content::local_day,
    vm::{InviteCapabilities, InviteRole, InviteRow},
};

use crate::{
    accounts::Accounts,
    channel_tabs::{tab, tab_bar},
    core,
    dialog::{DialogEvent, Open, allowed, follow, show},
    list_page::nothing,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum InviteTab {
    Link,
    Email,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Expiry {
    TenDays,
    OneDay,
    Never,
}

impl Expiry {
    fn label(self) -> &'static str {
        match self {
            Self::TenDays => "10 days",
            Self::OneDay => "24 hours",
            Self::Never => "Never",
        }
    }

    fn minutes(self) -> Option<Option<u64>> {
        match self {
            Self::TenDays => Some(Some(10 * 24 * 60)),
            Self::OneDay => Some(Some(24 * 60)),
            Self::Never => Some(None),
        }
    }
}

fn role_label(role: InviteRole) -> &'static str {
    match role {
        InviteRole::Owner => "Owner",
        InviteRole::Administrator => "Admin",
        InviteRole::Moderator => "Moderator",
        InviteRole::Guest => "Guest",
        InviteRole::Member | InviteRole::Unknown => "Member",
    }
}

pub(crate) struct InviteDialog {
    account: i64,
    capabilities: InviteCapabilities,
    tab: InviteTab,
    role: InviteRole,
    expiry: Expiry,
    emails: Entity<InputState>,
    generated_link: Option<String>,
    copied: bool,
    invites: Vec<InviteRow>,
    loading_invites: bool,
    is_busy: bool,
    focus: FocusHandle,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for InviteDialog {}

impl InviteDialog {
    pub fn show(account: i64, open: Open, window: &mut Window, cx: &mut App) {
        let capabilities = match core(cx).invite_capabilities(account) {
            Ok(cap) => cap,
            Err(e) => return Accounts::notify(&e, cx),
        };
        let view = cx.new(|cx| Self::new(account, capabilities, window, cx));
        show(view, |_| "Invite people".into(), open, window, cx);
    }

    fn new(
        account: i64,
        capabilities: InviteCapabilities,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tab = if capabilities.can_create_invite_link {
            InviteTab::Link
        } else {
            InviteTab::Email
        };
        let role = capabilities
            .roles
            .first()
            .copied()
            .unwrap_or(InviteRole::Member);
        let emails = cx.new(|cx| {
            InputState::new(window, cx).placeholder("alice@example.com, bob@example.com")
        });
        let input = cx.subscribe_in(&emails, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.send_emails(window, cx);
            }
        });
        let this = Self {
            account,
            capabilities,
            tab,
            role,
            expiry: Expiry::TenDays,
            emails,
            generated_link: None,
            copied: false,
            invites: vec![],
            loading_invites: true,
            is_busy: false,
            focus: cx.focus_handle(),
            _input: input,
            _changes: follow(account, Self::refresh_capabilities, cx),
        };
        this.load_invites(cx);
        this
    }

    fn refresh_capabilities(&mut self, cx: &mut Context<Self>) {
        if let Ok(cap) = core(cx).invite_capabilities(self.account) {
            self.capabilities = cap;
            if !self.capabilities.roles.contains(&self.role) {
                self.role = self
                    .capabilities
                    .roles
                    .first()
                    .copied()
                    .unwrap_or(InviteRole::Member);
            }
            cx.notify();
        }
    }

    fn load_invites(&self, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |this, cx| {
            let result = core.invites(account).await;
            let _ = this.update(cx, |this, cx| {
                this.loading_invites = false;
                match result {
                    Ok(rows) => this.invites = rows,
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn create_link(&mut self, cx: &mut Context<Self>) {
        if self.is_busy || !self.capabilities.can_create_invite_link {
            return;
        }
        self.is_busy = true;
        self.copied = false;
        cx.notify();
        let (core, account, role, expiry) = (core(cx), self.account, self.role, self.expiry);
        cx.spawn(async move |this, cx| {
            let result = core
                .create_invite_link(account, role, expiry.minutes())
                .await;
            let _ = this.update(cx, |this, cx| {
                this.is_busy = false;
                match result {
                    Ok(url) => {
                        this.generated_link = Some(url);
                        this.load_invites(cx);
                    }
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send_emails(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy || !self.capabilities.can_invite_by_email {
            return;
        }
        let emails = self.emails.read(cx).value().to_string();
        if emails.trim().is_empty() {
            return;
        }
        self.is_busy = true;
        cx.notify();
        let (core, account, role, expiry) = (core(cx), self.account, self.role, self.expiry);
        cx.spawn_in(window, async move |this, cx| {
            let result = core
                .invite_by_email(account, &emails, role, expiry.minutes())
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_busy = false;
                match result {
                    Ok(()) => {
                        this.emails
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        this.load_invites(cx);
                    }
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn revoke(&mut self, id: u64, is_multiuse: bool, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |this, cx| {
            let result = core.revoke_invite(account, id, is_multiuse).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.invites
                            .retain(|inv| !(inv.id == id && inv.is_multiuse == is_multiuse));
                    }
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn options(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let label = |text: &'static str| {
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let roles =
            h_flex()
                .gap_1()
                .flex_wrap()
                .children(self.capabilities.roles.iter().copied().map(|role| {
                    let is_selected = self.role == role;
                    let btn = Button::new(("invite-role", role as i64 as u64))
                        .small()
                        .label(role_label(role))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.role = role;
                            cx.notify();
                        }));
                    if is_selected { btn.primary() } else { btn }
                }));
        let expiries = h_flex().gap_1().flex_wrap().children(
            [Expiry::TenDays, Expiry::OneDay, Expiry::Never]
                .into_iter()
                .enumerate()
                .map(|(idx, exp)| {
                    let is_selected = self.expiry == exp;
                    let btn = Button::new(("invite-expiry", idx))
                        .small()
                        .label(exp.label())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.expiry = exp;
                            cx.notify();
                        }));
                    if is_selected { btn.primary() } else { btn }
                }),
        );
        v_flex()
            .gap_2()
            .child(v_flex().gap_1().child(label("Join as")).child(roles))
            .child(v_flex().gap_1().child(label("Expires in")).child(expiries))
    }

    fn link_panel(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let refusal = (!self.capabilities.can_create_invite_link)
            .then(|| "Your organization does not let you create invitation links.".to_owned());
        let create = allowed(
            Button::new("create-invite-link")
                .primary()
                .label("Create invite link")
                .disabled(self.is_busy)
                .on_click(cx.listener(|this, _, _, cx| this.create_link(cx))),
            &refusal,
        );
        let generated = self.generated_link.as_ref().map(|url| {
            let copy_url = url.clone();
            h_flex()
                .gap_2()
                .p_2()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.muted)
                .child(
                    div()
                        .id("generated-invite-link")
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .child(url.clone()),
                )
                .child(
                    Button::new("copy-invite-link")
                        .small()
                        .label(if self.copied { "Copied" } else { "Copy" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_url.clone()));
                            this.copied = true;
                            cx.notify();
                        })),
                )
        });
        v_flex()
            .gap_2()
            .child(h_flex().child(create))
            .children(generated)
    }

    fn email_panel(&self, cx: &Context<Self>) -> Div {
        let refusal = (!self.capabilities.can_invite_by_email)
            .then(|| "Your organization does not let you invite people by email.".to_owned());
        let send = allowed(
            Button::new("send-email-invites")
                .primary()
                .label("Send invitations")
                .disabled(self.is_busy || self.emails.read(cx).value().trim().is_empty())
                .on_click(cx.listener(|this, _, window, cx| this.send_emails(window, cx))),
            &refusal,
        );
        v_flex()
            .gap_2()
            .child(
                Input::new(&self.emails)
                    .id("invite-emails")
                    .aria_label("Email addresses"),
            )
            .child(h_flex().child(send))
    }

    fn pending(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let header = div()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.muted_foreground)
            .child("Pending invitations");
        let list = if self.loading_invites {
            nothing("Loading…", cx).into_any_element()
        } else if self.invites.is_empty() {
            nothing("No pending invitations.", cx).into_any_element()
        } else {
            v_flex()
                .gap_1()
                .children(self.invites.iter().map(|inv| {
                    let (id, is_multiuse) = (inv.id, inv.is_multiuse);
                    let title = if inv.is_multiuse {
                        inv.link_url
                            .clone()
                            .unwrap_or_else(|| "Reusable invite link".into())
                    } else {
                        inv.email
                            .clone()
                            .unwrap_or_else(|| "Email invitation".into())
                    };
                    let mut meta = inv.role.clone();
                    if let Some(exp) = inv.expires_at {
                        meta += &format!(" · Expires {}", local_day(exp));
                    } else {
                        meta += " · Never expires";
                    }
                    let copy = inv.link_url.clone().map(|url| {
                        Button::new(("copy-pending-invite", id))
                            .ghost()
                            .xsmall()
                            .label("Copy")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                            })
                    });
                    h_flex()
                        .id(("pending-invite", id * 2 + u64::from(is_multiuse)))
                        .test_support()
                        .gap_2()
                        .p_2()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().text_size(px(13.)).child(title))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.muted_foreground)
                                        .child(meta),
                                ),
                        )
                        .children(copy)
                        .child(
                            Button::new(("revoke-invite", id * 2 + u64::from(is_multiuse)))
                                .ghost()
                                .xsmall()
                                .label("Revoke")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.revoke(id, is_multiuse, cx);
                                })),
                        )
                }))
                .into_any_element()
        };
        v_flex().flex_1().min_h_0().gap_1().child(header).child(
            div()
                .id("pending-invites-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(list),
        )
    }
}

impl Focusable for InviteDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.tab {
            InviteTab::Email => self.emails.focus_handle(cx),
            InviteTab::Link => self.focus.clone(),
        }
    }
}

impl Render for InviteDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show_tab = |id, label, target: InviteTab| {
            tab(id, label, self.tab == target, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.tab = target;
                    if target == InviteTab::Email {
                        this.emails.focus_handle(cx).focus(window, cx);
                    }
                    cx.notify();
                },
            ))
        };
        let tabs = tab_bar(cx)
            .px_0()
            .child(show_tab("invite-tab-link", "Invite link", InviteTab::Link))
            .child(show_tab("invite-tab-email", "By email", InviteTab::Email));
        let panel = match self.tab {
            InviteTab::Link => self.link_panel(cx),
            InviteTab::Email => self.email_panel(cx),
        };
        v_flex()
            .id("invite-dialog")
            .test_support()
            .track_focus(&self.focus)
            .h(px(460.))
            .gap_3()
            .child(tabs)
            .child(self.options(cx))
            .child(panel)
            .child(self.pending(cx))
    }
}
