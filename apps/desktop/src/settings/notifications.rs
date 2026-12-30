//! Server notification settings (desktop, phone push, email) and alert words.

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        switch::Switch,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::vm::{AccountSettings, ServerBoolSetting};

use crate::{core, dialog::follow, icons::IconName, list_page::request};

pub(super) struct NotificationsSettingsTab {
    account: i64,
    data: AccountSettings,
    alert_input: Entity<InputState>,
    _sub: Subscription,
    _changes: Task<()>,
}

impl NotificationsSettingsTab {
    pub fn new(
        account: i64,
        data: AccountSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let alert_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Add alert word or phrase…"));
        let sub = cx.subscribe_in(&alert_input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add_alert_word(window, cx);
            }
        });
        Self {
            account,
            data,
            alert_input,
            _sub: sub,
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

    fn add_alert_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let word = self.alert_input.read(cx).value().trim().to_owned();
        if word.is_empty() {
            return;
        }
        self.alert_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let (core, account) = (core(cx), self.account);
        request(async move { core.add_alert_word(account, word).await }, cx);
    }

    fn remove_alert_word(&self, word: String, cx: &mut App) {
        let (core, account) = (core(cx), self.account);
        request(
            async move { core.remove_alert_word(account, word).await },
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

impl Render for NotificationsSettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let n = &self.data.notifications;
        let part = |title: &'static str| {
            v_flex()
                .gap_2()
                .child(div().font_weight(FontWeight::BOLD).child(title))
        };

        let desktop = part("Desktop notifications")
            .child(self.switch(
                "srv-desktop-dm",
                "Direct messages, mentions, and alert words",
                n.desktop_dm_mentions,
                ServerBoolSetting::DesktopDmMentions,
                cx,
            ))
            .child(self.switch(
                "srv-desktop-sounds",
                "Play notification sounds",
                n.desktop_sounds,
                ServerBoolSetting::DesktopSounds,
                cx,
            ))
            .child(self.switch(
                "srv-desktop-pm-content",
                "Include message text in DM notifications",
                n.desktop_pm_content,
                ServerBoolSetting::DesktopPmContent,
                cx,
            ))
            .child(self.switch(
                "srv-desktop-channels",
                "All channel messages",
                n.desktop_channels,
                ServerBoolSetting::DesktopChannels,
                cx,
            ))
            .child(self.switch(
                "srv-desktop-channels-sound",
                "Sound for all channel messages",
                n.desktop_channels_sound,
                ServerBoolSetting::DesktopChannelsSound,
                cx,
            ))
            .child(self.switch(
                "srv-desktop-followed",
                "Followed threads",
                n.desktop_followed,
                ServerBoolSetting::DesktopFollowed,
                cx,
            ))
            .child(self.switch(
                "srv-desktop-followed-sound",
                "Sound for followed threads",
                n.desktop_followed_sound,
                ServerBoolSetting::DesktopFollowedSound,
                cx,
            ))
            .child(self.switch(
                "srv-wildcard-mentions",
                "Wildcard mentions (@all, @everyone)",
                n.wildcard_mentions,
                ServerBoolSetting::WildcardMentions,
                cx,
            ))
            .child(self.switch(
                "srv-followed-wildcard",
                "Wildcard mentions in followed threads",
                n.followed_wildcard_mentions,
                ServerBoolSetting::FollowedWildcardMentions,
                cx,
            ));

        let phone = part("Phone notifications")
            .child(self.switch(
                "srv-push-offline",
                "Send mobile notifications when offline",
                n.push_offline,
                ServerBoolSetting::PushOffline,
                cx,
            ))
            .child(self.switch(
                "srv-push-online",
                "Send mobile notifications even when active on desktop",
                n.push_online,
                ServerBoolSetting::PushOnline,
                cx,
            ))
            .child(self.switch(
                "srv-push-channels",
                "All channel messages",
                n.push_channels,
                ServerBoolSetting::PushChannels,
                cx,
            ))
            .child(self.switch(
                "srv-push-followed",
                "Followed threads",
                n.push_followed,
                ServerBoolSetting::PushFollowed,
                cx,
            ));

        let email = part("Email notifications")
            .child(self.switch(
                "srv-email-offline",
                "Email when offline",
                n.email_offline,
                ServerBoolSetting::EmailOffline,
                cx,
            ))
            .child(self.switch(
                "srv-email-channels",
                "All channel messages",
                n.email_channels,
                ServerBoolSetting::EmailChannels,
                cx,
            ))
            .child(self.switch(
                "srv-email-followed",
                "Followed threads",
                n.email_followed,
                ServerBoolSetting::EmailFollowed,
                cx,
            ))
            .child(self.switch(
                "srv-email-digest",
                "Weekly digest emails",
                n.email_digest,
                ServerBoolSetting::EmailDigest,
                cx,
            ))
            .child(self.switch(
                "srv-email-content",
                "Include message content in emails",
                n.email_message_content,
                ServerBoolSetting::EmailMessageContent,
                cx,
            ));

        let mut chips = h_flex().flex_wrap().gap_1();
        for word in &self.data.alert_words {
            let w = word.clone();
            chips = chips.child(
                h_flex()
                    .id(ElementId::Name(format!("alert-word-{word}").into()))
                    .test_support()
                    .items_center()
                    .gap_1()
                    .pl_2()
                    .pr_1()
                    .py_0p5()
                    .rounded(px(6.))
                    .bg(theme.muted)
                    .text_size(px(13.))
                    .child(word.clone())
                    .child(
                        Button::new(ElementId::Name(format!("remove-alert-{word}").into()))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .accessibility_label(format!("Remove alert word {word}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_alert_word(w.clone(), cx);
                            })),
                    ),
            );
        }

        let alerts = part("Alert words")
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child("Messages containing these words are highlighted and notify you."),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.alert_input)
                                .id("alert-word-input")
                                .small()
                                .aria_label("New alert word"),
                        ),
                    )
                    .child(
                        Button::new("add-alert-word")
                            .outline()
                            .small()
                            .label("Add")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_alert_word(window, cx);
                            })),
                    ),
            )
            .when(!self.data.alert_words.is_empty(), |col| col.child(chips));

        v_flex()
            .id("settings-notifications")
            .test_support()
            .gap_5()
            .child(alerts)
            .child(desktop)
            .child(phone)
            .child(email)
    }
}
