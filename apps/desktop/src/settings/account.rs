//! Account profile, picture, custom profile fields, password, time format, and time zone.

use std::collections::HashMap;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Selectable, Sizable,
        button::{Button, ButtonGroup, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    api::ProfileFieldType,
    vm::{AccountSettings, EditableProfileField, ServerBoolSetting, timezones},
};

use crate::{accounts::Accounts, core, dialog::follow, image_loader::Picture, list_page::request};

pub(super) struct AccountSettingsTab {
    account: i64,
    data: AccountSettings,
    name_input: Entity<InputState>,
    field_inputs: HashMap<u64, Entity<InputState>>,
    old_password: Entity<InputState>,
    new_password: Entity<InputState>,
    password_notice: Option<(String, bool)>,
    tz_query: Entity<InputState>,
    tz_matches: Vec<String>,
    tz_picker_open: bool,
    busy: bool,
    _subs: Vec<Subscription>,
    _changes: Task<()>,
}

impl AccountSettingsTab {
    pub fn new(
        account: i64,
        data: AccountSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input =
            cx.new(|cx| InputState::new(window, cx).default_value(data.full_name.clone()));
        let old_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Current password")
                .masked(true)
        });
        let new_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New password")
                .masked(true)
        });
        let tz_query = cx.new(|cx| InputState::new(window, cx).placeholder("Search time zones…"));
        let mut field_inputs = HashMap::new();
        for field in &data.custom_fields {
            if field.kind != ProfileFieldType::Choice {
                let value = field.value.clone();
                let hint = field.hint.clone();
                let input = cx.new(|cx| {
                    let s = InputState::new(window, cx).default_value(value);
                    if hint.is_empty() {
                        s
                    } else {
                        s.placeholder(hint)
                    }
                });
                field_inputs.insert(field.id, input);
            }
        }
        let subs = vec![
            cx.subscribe_in(&name_input, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save_name(cx);
                }
            }),
            cx.subscribe_in(&tz_query, window, |this, input, event, _, cx| {
                if let InputEvent::Change = event {
                    let q = input.read(cx).value().to_string();
                    this.tz_matches = timezones(&q);
                    cx.notify();
                }
            }),
            cx.subscribe_in(&new_password, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save_password(window, cx);
                }
            }),
        ];
        Self {
            account,
            data,
            name_input,
            field_inputs,
            old_password,
            new_password,
            password_notice: None,
            tz_query,
            tz_matches: timezones(""),
            tz_picker_open: false,
            busy: false,
            _subs: subs,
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

    fn save_name(&mut self, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_owned();
        if name.is_empty() || name == self.data.full_name {
            return;
        }
        let (core, account) = (core(cx), self.account);
        request(async move { core.set_full_name(account, name).await }, cx);
    }

    fn upload_avatar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose picture".into()),
        });
        let (core, account) = (core(cx), self.account);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.first().cloned() else {
                return;
            };
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "avatar.png".into());
            let Ok(bytes) = std::fs::read(&path) else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.busy = true;
                cx.notify();
            });
            let result = core.upload_avatar(account, name, bytes).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if let Err(e) = result {
                    Accounts::notify(&e, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn delete_avatar(&mut self, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        request(async move { core.delete_avatar(account).await }, cx);
    }

    fn save_field(&mut self, field_id: u64, value: String, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        request(
            async move { core.set_profile_field(account, field_id, value).await },
            cx,
        );
    }

    fn save_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.old_password.read(cx).value().to_string();
        let new = self.new_password.read(cx).value().to_string();
        if old.is_empty() || new.is_empty() {
            self.password_notice = Some(("Enter both your current and new password.".into(), true));
            cx.notify();
            return;
        }
        let min = self.data.password_min_length;
        if new.chars().count() < min {
            self.password_notice = Some((format!("Use at least {min} characters."), true));
            cx.notify();
            return;
        }
        let (core, account) = (core(cx), self.account);
        self.busy = true;
        self.password_notice = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = core.change_password(account, old, new).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        this.old_password
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        this.new_password
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        this.password_notice = Some(("Password updated.".into(), false));
                    }
                    Err(e) => {
                        this.password_notice = Some((e.message(), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set_24h(&self, enabled: bool, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        request(
            async move {
                core.set_server_bool_setting(
                    account,
                    ServerBoolSetting::TwentyFourHourTime,
                    enabled,
                )
                .await
            },
            cx,
        );
    }

    fn set_timezone(&mut self, zone: String, cx: &mut Context<Self>) {
        self.tz_picker_open = false;
        cx.notify();
        let (core, account) = (core(cx), self.account);
        request(async move { core.set_timezone(account, zone).await }, cx);
    }

    fn render_custom_field(
        &self,
        field: &EditableProfileField,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let field_id = field.id;
        let editable = field.editable;
        let control = if field.kind == ProfileFieldType::Choice {
            let mut choices = h_flex().flex_wrap().gap_1();
            for (key, label) in &field.choices {
                let selected = field.value == *key;
                let key_val = key.clone();
                choices = choices.child(
                    Button::new(ElementId::Name(format!("pf-{field_id}-{key}").into()))
                        .xsmall()
                        .selected(selected)
                        .disabled(!editable)
                        .label(label.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let next = if selected {
                                String::new()
                            } else {
                                key_val.clone()
                            };
                            this.save_field(field_id, next, cx);
                        })),
                );
            }
            choices.into_any_element()
        } else if let Some(input) = self.field_inputs.get(&field_id) {
            let input_ref = input.clone();
            h_flex()
                .gap_2()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(input)
                            .id(("pf-input", field_id))
                            .small()
                            .disabled(!editable)
                            .aria_label(field.name.clone()),
                    ),
                )
                .when(editable, |row| {
                    row.child(
                        Button::new(("pf-save", field_id))
                            .outline()
                            .small()
                            .label("Save")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let val = input_ref.read(cx).value().to_string();
                                this.save_field(field_id, val, cx);
                            })),
                    )
                })
                .into_any_element()
        } else {
            div().into_any_element()
        };

        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(field.name.clone()),
                    )
                    .when(!editable, |row| {
                        row.child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_foreground)
                                .child("(managed by administrator)"),
                        )
                    }),
            )
            .child(control)
    }
}

impl Render for AccountSettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let data = &self.data;
        let part = |title: &'static str| {
            v_flex()
                .gap_2()
                .child(div().font_weight(FontWeight::BOLD).child(title))
        };

        let avatar_section = part("Profile picture").child(
            h_flex()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .size(px(56.))
                        .flex_none()
                        .rounded(px(8.))
                        .overflow_hidden()
                        .bg(theme.muted)
                        .child(Picture::new(self.account, data.avatar_url.clone()).round(px(8.))),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("upload-avatar")
                                        .outline()
                                        .small()
                                        .disabled(!data.can_change_avatar || self.busy)
                                        .label("Upload picture…")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.upload_avatar(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("delete-avatar")
                                        .ghost()
                                        .small()
                                        .disabled(!data.can_change_avatar || self.busy)
                                        .label("Remove")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.delete_avatar(cx);
                                        })),
                                ),
                        )
                        .when(!data.can_change_avatar, |col| {
                            col.child(div().text_size(px(12.)).text_color(muted).child(
                                "Your organization does not allow changing profile pictures.",
                            ))
                        }),
                ),
        );

        let name_section = part("Display name")
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.name_input)
                                .id("account-full-name")
                                .small()
                                .disabled(!data.can_change_name)
                                .aria_label("Display name"),
                        ),
                    )
                    .child(
                        Button::new("save-full-name")
                            .outline()
                            .small()
                            .disabled(!data.can_change_name)
                            .label("Save")
                            .on_click(cx.listener(|this, _, _, cx| this.save_name(cx))),
                    ),
            )
            .when(!data.can_change_name, |col| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child("Your organization does not allow changing display names."),
                )
            });

        let time_section = part("Time format & time zone")
            .child(
                ButtonGroup::new("time-format")
                    .small()
                    .child(
                        Button::new("time-12h")
                            .label("12-hour (5:30 PM)")
                            .selected(!data.twenty_four_hour_time)
                            .on_click(cx.listener(|this, _, _, cx| this.set_24h(false, cx))),
                    )
                    .child(
                        Button::new("time-24h")
                            .label("24-hour (17:30)")
                            .selected(data.twenty_four_hour_time)
                            .on_click(cx.listener(|this, _, _, cx| this.set_24h(true, cx))),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("account-timezone")
                            .test_support()
                            .aria_label(data.timezone.clone())
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .child(if data.timezone.is_empty() {
                                "Time zone: Not set".to_owned()
                            } else {
                                format!("Time zone: {}", data.timezone)
                            }),
                    )
                    .child(
                        Button::new("toggle-tz-picker")
                            .outline()
                            .small()
                            .label(if self.tz_picker_open {
                                "Close"
                            } else {
                                "Change…"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tz_picker_open = !this.tz_picker_open;
                                cx.notify();
                            })),
                    ),
            )
            .when(self.tz_picker_open, |col| {
                let mut list = v_flex()
                    .id("tz-list")
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(6.))
                    .p_1();
                for zone in self.tz_matches.iter().take(60) {
                    let selected = *zone == data.timezone;
                    let z = zone.clone();
                    list = list.child(
                        div()
                            .id(ElementId::Name(format!("tz-{zone}").into()))
                            .test_support()
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .when(selected, |el| {
                                el.bg(theme.muted).font_weight(FontWeight::BOLD)
                            })
                            .hover(|style| style.bg(theme.muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_timezone(z.clone(), cx);
                            }))
                            .child(zone.clone()),
                    );
                }
                col.child(
                    v_flex()
                        .gap_1()
                        .child(
                            Input::new(&self.tz_query)
                                .id("tz-search")
                                .small()
                                .aria_label("Search time zones"),
                        )
                        .child(list),
                )
            });

        let mut container = v_flex()
            .id("settings-profile")
            .test_support()
            .gap_5()
            .child(avatar_section)
            .child(name_section)
            .child(time_section);

        if !data.custom_fields.is_empty() {
            let mut section = part("Profile fields");
            for field in &data.custom_fields {
                section = section.child(self.render_custom_field(field, cx));
            }
            container = container.child(section);
        }

        if data.can_change_password {
            let pw = part("Password")
                .child(
                    Input::new(&self.old_password)
                        .id("old-password")
                        .small()
                        .aria_label("Current password"),
                )
                .child(
                    Input::new(&self.new_password)
                        .id("new-password")
                        .small()
                        .aria_label("New password"),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Button::new("save-password")
                                .outline()
                                .small()
                                .disabled(self.busy)
                                .label("Change password")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_password(window, cx);
                                })),
                        )
                        .children(self.password_notice.as_ref().map(|(msg, is_err)| {
                            div()
                                .text_size(px(12.))
                                .text_color(if *is_err { theme.danger } else { muted })
                                .child(msg.clone())
                        })),
                );
            container = container.child(pw);
        }

        container
    }
}
