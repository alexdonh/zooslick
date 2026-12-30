//! Privacy settings (read receipts, typing notifications, presence) and muted people.

use gpui_kit::{
    component::{ActiveTheme, Sizable, button::Button, h_flex, switch::Switch, v_flex},
    prelude::*,
    *,
};
use zooslack_core::vm::{AccountSettings, ServerBoolSetting};

use crate::{core, dialog::follow, image_loader::Picture, list_page::request};

pub(super) struct PrivacySettingsTab {
    account: i64,
    data: AccountSettings,
    _changes: Task<()>,
}

impl PrivacySettingsTab {
    pub fn new(account: i64, data: AccountSettings, cx: &mut Context<Self>) -> Self {
        Self {
            account,
            data,
            _changes: follow(account, Self::refresh, cx),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Ok(fresh) = core(cx).account_settings(self.account)
            && fresh != self.data
        {
            self.data = fresh;
            cx.notify();
        }
    }

    fn toggle(&self, setting: ServerBoolSetting, enabled: bool, cx: &mut App) {
        let (core, account) = (core(cx), self.account);
        request(
            async move {
                core.set_server_bool_setting(account, setting, enabled)
                    .await
            },
            cx,
        );
    }

    fn unmute(&self, user_id: u64, cx: &mut App) {
        let (core, account) = (core(cx), self.account);
        request(
            async move { core.mute_person(account, user_id, false).await },
            cx,
        );
    }

    fn switch(
        &self,
        id: &'static str,
        label: &'static str,
        checked: bool,
        setting: ServerBoolSetting,
        cx: &Context<Self>,
    ) -> Switch {
        Switch::new(id)
            .label(label)
            .checked(checked)
            .on_click(cx.listener(move |this, is_on, _, cx| {
                this.toggle(setting, *is_on, cx);
            }))
    }
}

impl Render for PrivacySettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let p = &self.data.privacy;
        let part = |title: &'static str| {
            v_flex()
                .gap_2()
                .child(div().font_weight(FontWeight::BOLD).child(title))
        };

        let receipts = part("Read receipts")
            .child(self.switch(
                "srv-read-receipts",
                "Let others see when I've read messages",
                p.send_read_receipts,
                ServerBoolSetting::SendReadReceipts,
                cx,
            ))
            .when(!p.realm_read_receipts_enabled, |col| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child("Read receipts are disabled by your organization."),
                )
            });

        let typing = part("Typing notifications")
            .child(self.switch(
                "srv-typing-dm",
                "Let others see when I'm typing in direct messages",
                p.send_private_typing,
                ServerBoolSetting::SendPrivateTyping,
                cx,
            ))
            .child(self.switch(
                "srv-typing-channel",
                "Let others see when I'm typing in channels",
                p.send_stream_typing,
                ServerBoolSetting::SendStreamTyping,
                cx,
            ))
            .child(self.switch(
                "srv-receive-typing",
                "See when others are typing",
                p.receive_typing,
                ServerBoolSetting::ReceiveTyping,
                cx,
            ));

        let presence = part("Presence")
            .child(self.switch(
                "srv-presence",
                "Share my availability with others",
                p.presence_enabled,
                ServerBoolSetting::PresenceEnabled,
                cx,
            ))
            .when(p.realm_presence_disabled, |col| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child("Availability indicators are disabled by your organization."),
                )
            });

        let mut muted_section = part("Muted people");
        if self.data.muted_people.is_empty() {
            muted_section = muted_section.child(
                div()
                    .text_size(px(13.))
                    .text_color(muted)
                    .child("You haven't muted anyone."),
            );
        } else {
            for person in &self.data.muted_people {
                let user_id = person.user_id;
                muted_section = muted_section.child(
                    h_flex()
                        .id(("muted-person", user_id))
                        .test_support()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .child(
                            div()
                                .size(px(24.))
                                .flex_none()
                                .rounded(px(4.))
                                .overflow_hidden()
                                .child(
                                    Picture::new(self.account, person.avatar_url.clone())
                                        .round(px(4.)),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(person.name.clone()),
                        )
                        .child(
                            Button::new(("unmute-person", user_id))
                                .outline()
                                .xsmall()
                                .label("Unmute")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.unmute(user_id, cx);
                                })),
                        ),
                );
            }
        }

        v_flex()
            .id("settings-privacy")
            .test_support()
            .gap_5()
            .child(receipts)
            .child(typing)
            .child(presence)
            .child(muted_section)
    }
}
