//! Server-backed account settings: profile, password, time format/zone, alert words, muted people,
//! desktop/phone/email notification settings, and read-receipt/typing/presence privacy.

use serde_json::Value;
use zooslack_api::{ProfileDataUpdate, ProfileField, ProfileFieldType, Role};

use super::person;
use crate::{Core, Error, Result, store::Store};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSettings {
    pub full_name: String,
    pub email: String,
    pub avatar_url: String,
    pub can_change_name: bool,
    pub can_change_avatar: bool,
    pub can_change_password: bool,
    pub password_min_length: usize,
    pub max_avatar_mib: u64,
    /// `true` = 24-hour clock, `false` = 12-hour clock.
    pub twenty_four_hour_time: bool,
    pub timezone: String,
    pub custom_fields: Vec<EditableProfileField>,
    pub alert_words: Vec<String>,
    pub muted_people: Vec<MutedPerson>,
    pub notifications: NotificationSettings,
    pub privacy: PrivacySettings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditableProfileField {
    pub id: u64,
    pub name: String,
    pub hint: String,
    pub kind: ProfileFieldType,
    pub required: bool,
    pub editable: bool,
    /// Raw field value (`""` when unset; for `Choice` the option key; for `User` comma-separated IDs).
    pub value: String,
    /// For `ProfileFieldType::Choice`: `(key, display_text)` ordered by option order.
    pub choices: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MutedPerson {
    pub user_id: u64,
    pub name: String,
    pub avatar_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NotificationSettings {
    // Desktop
    pub desktop_dm_mentions: bool,
    pub desktop_sounds: bool,
    pub desktop_pm_content: bool,
    pub desktop_channels: bool,
    pub desktop_channels_sound: bool,
    pub desktop_followed: bool,
    pub desktop_followed_sound: bool,
    pub wildcard_mentions: bool,
    pub followed_wildcard_mentions: bool,
    // Phone (mobile push)
    pub push_offline: bool,
    pub push_online: bool,
    pub push_channels: bool,
    pub push_followed: bool,
    // Email
    pub email_offline: bool,
    pub email_channels: bool,
    pub email_followed: bool,
    pub email_digest: bool,
    pub email_message_content: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PrivacySettings {
    pub send_read_receipts: bool,
    pub realm_read_receipts_enabled: bool,
    pub send_private_typing: bool,
    pub send_stream_typing: bool,
    pub receive_typing: bool,
    pub presence_enabled: bool,
    pub realm_presence_disabled: bool,
}

/// Every boolean preference toggled via `PATCH /settings`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ServerBoolSetting {
    TwentyFourHourTime,
    DesktopDmMentions,
    DesktopSounds,
    DesktopPmContent,
    DesktopChannels,
    DesktopChannelsSound,
    DesktopFollowed,
    DesktopFollowedSound,
    WildcardMentions,
    FollowedWildcardMentions,
    PushOffline,
    PushOnline,
    PushChannels,
    PushFollowed,
    EmailOffline,
    EmailChannels,
    EmailFollowed,
    EmailDigest,
    EmailMessageContent,
    SendReadReceipts,
    SendPrivateTyping,
    SendStreamTyping,
    ReceiveTyping,
    PresenceEnabled,
}

impl ServerBoolSetting {
    fn api_name(self) -> &'static str {
        match self {
            Self::TwentyFourHourTime => "twenty_four_hour_time",
            Self::DesktopDmMentions => "enable_desktop_notifications",
            Self::DesktopSounds => "enable_sounds",
            Self::DesktopPmContent => "pm_content_in_desktop_notifications",
            Self::DesktopChannels => "enable_stream_desktop_notifications",
            Self::DesktopChannelsSound => "enable_stream_audible_notifications",
            Self::DesktopFollowed => "enable_followed_topic_desktop_notifications",
            Self::DesktopFollowedSound => "enable_followed_topic_audible_notifications",
            Self::WildcardMentions => "wildcard_mentions_notify",
            Self::FollowedWildcardMentions => "enable_followed_topic_wildcard_mentions_notify",
            Self::PushOffline => "enable_offline_push_notifications",
            Self::PushOnline => "enable_online_push_notifications",
            Self::PushChannels => "enable_stream_push_notifications",
            Self::PushFollowed => "enable_followed_topic_push_notifications",
            Self::EmailOffline => "enable_offline_email_notifications",
            Self::EmailChannels => "enable_stream_email_notifications",
            Self::EmailFollowed => "enable_followed_topic_email_notifications",
            Self::EmailDigest => "enable_digest_emails",
            Self::EmailMessageContent => "message_content_in_email_notifications",
            Self::SendReadReceipts => "send_read_receipts",
            Self::SendPrivateTyping => "send_private_typing_notifications",
            Self::SendStreamTyping => "send_stream_typing_notifications",
            Self::ReceiveTyping => "receives_typing_notifications",
            Self::PresenceEnabled => "presence_enabled",
        }
    }
}

/// Standard IANA time zones available from `jiff`, filtered by case-insensitive substring.
pub fn timezones(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let mut zones: Vec<String> = jiff::tz::db()
        .available()
        .map(|name| name.as_str().to_owned())
        .filter(|name| q.is_empty() || name.to_lowercase().contains(&q))
        .collect();
    zones.sort_unstable();
    zones
}

fn parse_choices(field: &ProfileField) -> Vec<(String, String)> {
    if field.kind != ProfileFieldType::Choice {
        return vec![];
    }
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&field.field_data) else {
        return vec![];
    };
    let mut items: Vec<(i64, String, String)> = map
        .into_iter()
        .filter_map(|(key, obj)| {
            let text = obj.get("text")?.as_str()?.to_owned();
            let order = obj
                .get("order")
                .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
                .unwrap_or(0);
            Some((order, key, text))
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    items.into_iter().map(|(_, k, t)| (k, t)).collect()
}

fn editable_value(field: &ProfileField, raw: &str) -> String {
    if field.kind == ProfileFieldType::User
        && let Ok(ids) = serde_json::from_str::<Vec<u64>>(raw)
    {
        return ids
            .into_iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(", ");
    }
    raw.to_owned()
}

fn profile_update_value(kind: ProfileFieldType, input: &str) -> Value {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Value::Null;
    }
    if kind == ProfileFieldType::User {
        let ids: Vec<u64> = trimmed
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.parse::<u64>().ok())
            .collect();
        return Value::from(ids);
    }
    Value::String(trimmed.to_owned())
}

fn build_settings(store: &Store, realm: &url::Url) -> Result<AccountSettings> {
    let me = store
        .users
        .by_id
        .get(&store.user_id)
        .ok_or(Error::NoSuchPerson)?;
    let is_admin = matches!(me.role, Role::Owner | Role::Administrator);
    let r = &store.realm.settings;
    let s = &store.settings;

    let mut fields: Vec<_> = store.realm.profile_fields.iter().collect();
    fields.sort_by_key(|f| (f.order, f.id));
    let custom_fields = fields
        .into_iter()
        .map(|field| {
            let raw = me
                .profile_data
                .get(&field.id)
                .map(|v| v.value.as_str())
                .unwrap_or("");
            EditableProfileField {
                id: field.id,
                name: field.name.clone(),
                hint: field.hint.clone(),
                kind: field.kind,
                required: field.required,
                editable: is_admin || field.editable_by_user,
                value: editable_value(field, raw),
                choices: parse_choices(field),
            }
        })
        .collect();

    let mut muted_people: Vec<_> = store
        .users
        .muted
        .iter()
        .copied()
        .map(|user_id| {
            let (name, avatar_url) = person(store, realm, user_id, "Unknown user", None);
            MutedPerson {
                user_id,
                name,
                avatar_url,
            }
        })
        .collect();
    muted_people.sort_by_cached_key(|p| (p.name.to_lowercase(), p.user_id));

    let timezone = if !s.timezone.is_empty() {
        s.timezone.clone()
    } else {
        me.timezone.clone()
    };
    let (_, avatar_url) = person(
        store,
        realm,
        me.user_id,
        &me.full_name,
        me.avatar_url.as_deref(),
    );

    Ok(AccountSettings {
        full_name: me.full_name.clone(),
        email: me
            .delivery_email
            .clone()
            .unwrap_or_else(|| me.email.clone()),
        avatar_url,
        can_change_name: is_admin
            || (!r.realm_name_changes_disabled && !store.realm.server_name_changes_disabled),
        can_change_avatar: is_admin
            || (!r.realm_avatar_changes_disabled && !store.realm.server_avatar_changes_disabled),
        can_change_password: r.realm_email_auth_enabled && r.realm_password_auth_enabled,
        password_min_length: store.realm.password_min_length.max(1),
        max_avatar_mib: store.realm.max_avatar_file_size_mib,
        twenty_four_hour_time: s.twenty_four_hour_time.unwrap_or(false),
        timezone,
        custom_fields,
        alert_words: store.alert_words.clone(),
        muted_people,
        notifications: NotificationSettings {
            desktop_dm_mentions: s.enable_desktop_notifications,
            desktop_sounds: s.enable_sounds,
            desktop_pm_content: s.pm_content_in_desktop_notifications,
            desktop_channels: s.enable_stream_desktop_notifications,
            desktop_channels_sound: s.enable_stream_audible_notifications,
            desktop_followed: s.enable_followed_topic_desktop_notifications,
            desktop_followed_sound: s.enable_followed_topic_audible_notifications,
            wildcard_mentions: s.wildcard_mentions_notify,
            followed_wildcard_mentions: s.enable_followed_topic_wildcard_mentions_notify,
            push_offline: s.enable_offline_push_notifications,
            push_online: s.enable_online_push_notifications,
            push_channels: s.enable_stream_push_notifications,
            push_followed: s.enable_followed_topic_push_notifications,
            email_offline: s.enable_offline_email_notifications,
            email_channels: s.enable_stream_email_notifications,
            email_followed: s.enable_followed_topic_email_notifications,
            email_digest: s.enable_digest_emails,
            email_message_content: s.message_content_in_email_notifications,
        },
        privacy: PrivacySettings {
            send_read_receipts: s.send_read_receipts,
            realm_read_receipts_enabled: r.realm_enable_read_receipts,
            send_private_typing: s.send_private_typing_notifications,
            send_stream_typing: s.send_stream_typing_notifications,
            receive_typing: s.receives_typing_notifications,
            presence_enabled: s.presence_enabled,
            realm_presence_disabled: r.realm_presence_disabled,
        },
    })
}

impl Core {
    /// Current server-side settings, profile fields, alert words, and muted users for an account.
    pub fn account_settings(&self, account_id: i64) -> Result<AccountSettings> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            build_settings(store, live.realm())
        })?
    }

    pub async fn set_full_name(&self, account_id: i64, full_name: String) -> Result<()> {
        let full_name = full_name.trim().to_owned();
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.change_full_name(&full_name).await?) })
            .await
    }

    pub async fn upload_avatar(
        &self,
        account_id: i64,
        filename: String,
        data: Vec<u8>,
    ) -> Result<String> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.upload_avatar(&filename, data).await?) })
            .await
    }

    pub async fn delete_avatar(&self, account_id: i64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.delete_avatar().await?) })
            .await
    }

    pub async fn change_password(
        &self,
        account_id: i64,
        old_password: String,
        new_password: String,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.change_password(&old_password, &new_password).await?) })
            .await
    }

    pub async fn set_timezone(&self, account_id: i64, timezone: String) -> Result<()> {
        let timezone = timezone.trim().to_owned();
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.change_timezone(&timezone).await?) })
            .await
    }

    pub async fn set_profile_field(
        &self,
        account_id: i64,
        field_id: u64,
        value: String,
    ) -> Result<()> {
        let kind = self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let field = store
                .realm
                .profile_fields
                .iter()
                .find(|f| f.id == field_id)
                .ok_or(Error::NoSuchPerson)?;
            Ok::<_, Error>(field.kind)
        })??;
        let update = ProfileDataUpdate {
            id: field_id,
            value: profile_update_value(kind, &value),
        };
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.update_profile_data(&[update]).await?) })
            .await
    }

    pub async fn add_alert_word(&self, account_id: i64, word: String) -> Result<()> {
        let word = word.trim().to_owned();
        if word.is_empty() {
            return Ok(());
        }
        let client = self.client(account_id)?;
        self.run(async move {
            client.add_alert_words(&[&word]).await?;
            Ok(())
        })
        .await
    }

    pub async fn remove_alert_word(&self, account_id: i64, word: String) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            client.remove_alert_words(&[&word]).await?;
            Ok(())
        })
        .await
    }

    pub async fn set_server_bool_setting(
        &self,
        account_id: i64,
        setting: ServerBoolSetting,
        enabled: bool,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.change_setting(setting.api_name(), enabled).await?) })
            .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zooslack_api::Event;

    use super::*;
    use crate::store::tests::snapshot;

    fn realm() -> url::Url {
        "https://zulip.example/".parse().unwrap()
    }

    #[test]
    fn builds_settings_and_parses_choice_and_user_profile_fields() {
        let mut s = snapshot();
        s.custom_profile_fields = serde_json::from_value(json!([
            {
                "id": 1,
                "type": 3,
                "name": "Team",
                "hint": "Pick one",
                "field_data": "{\"b\":{\"text\":\"Backend\",\"order\":\"2\"},\"a\":{\"text\":\"Frontend\",\"order\":\"1\"}}",
                "order": 1,
                "editable_by_user": true
            },
            {
                "id": 2,
                "type": 6,
                "name": "Manager",
                "hint": "",
                "field_data": "",
                "order": 2,
                "editable_by_user": false
            }
        ]))
        .unwrap();
        s.alert_words = vec!["deploy".into(), "outage".into()];
        let mut store = Store::new(s);
        let ev = Event::from_json(json!({
            "id": 1,
            "type": "realm_user",
            "op": "update",
            "person": {
                "user_id": 8,
                "custom_profile_field": {"id": 2, "value": "[9, 10]"}
            }
        }))
        .unwrap()
        .data;
        store.apply(ev).unwrap();

        let got = build_settings(&store, &realm()).unwrap();
        assert_eq!(got.full_name, "Alice");
        assert_eq!(got.alert_words, ["deploy", "outage"]);
        assert_eq!(got.custom_fields.len(), 2);
        assert_eq!(
            got.custom_fields[0].choices,
            [
                ("a".into(), "Frontend".into()),
                ("b".into(), "Backend".into()),
            ]
        );
        // Owner can still edit fields with editable_by_user=false.
        assert!(got.custom_fields[1].editable);
        assert_eq!(got.custom_fields[1].value, "9, 10");

        assert_eq!(
            profile_update_value(ProfileFieldType::User, "9, 10"),
            json!([9, 10])
        );
        assert_eq!(
            profile_update_value(ProfileFieldType::ShortText, "   "),
            Value::Null
        );
        assert!(!timezones("tokyo").is_empty());
        assert!(timezones("tokyo").iter().any(|z| z == "Asia/Tokyo"));
    }

    #[test]
    fn live_settings_sync_between_two_clients() {
        use std::time::{Duration, Instant};

        use futures_executor::block_on;

        use crate::tests::{core_with, live_account};

        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core_a = core_with(Default::default());
        let core_b = core_with(Default::default());
        let dave_a = live_account(&core_a, "dave");
        let dave_b = live_account(&core_b, "dave");
        core_a.connect(dave_a).unwrap();
        core_b.connect(dave_b).unwrap();

        let wait_settings = |core: &Core, id: i64, pred: &dyn Fn(&AccountSettings) -> bool| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                if let Ok(s) = core.account_settings(id)
                    && pred(&s)
                {
                    return s;
                }
                assert!(Instant::now() < end, "settings did not sync");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let initial = wait_settings(&core_a, dave_a, &|_| true);
        wait_settings(&core_b, dave_b, &|_| true);

        // Toggle 24-hour clock, read receipts, push & email notifications, and alert word from A -> B sees live!
        let next_24h = !initial.twenty_four_hour_time;
        let next_rr = !initial.privacy.send_read_receipts;
        let next_push = !initial.notifications.push_offline;
        let next_email = !initial.notifications.email_offline;
        block_on(core_a.set_server_bool_setting(
            dave_a,
            ServerBoolSetting::TwentyFourHourTime,
            next_24h,
        ))
        .unwrap();
        block_on(core_a.set_server_bool_setting(
            dave_a,
            ServerBoolSetting::SendReadReceipts,
            next_rr,
        ))
        .unwrap();
        block_on(core_a.set_server_bool_setting(dave_a, ServerBoolSetting::PushOffline, next_push))
            .unwrap();
        block_on(core_a.set_server_bool_setting(
            dave_a,
            ServerBoolSetting::EmailOffline,
            next_email,
        ))
        .unwrap();
        block_on(core_a.add_alert_word(dave_a, "p619sync".into())).unwrap();

        wait_settings(&core_b, dave_b, &|s| {
            s.twenty_four_hour_time == next_24h
                && s.privacy.send_read_receipts == next_rr
                && s.notifications.push_offline == next_push
                && s.notifications.email_offline == next_email
                && s.alert_words.iter().any(|w| w == "p619sync")
        });

        // Reverse direction: B restores everything -> A sees live!
        block_on(core_b.set_server_bool_setting(
            dave_b,
            ServerBoolSetting::TwentyFourHourTime,
            initial.twenty_four_hour_time,
        ))
        .unwrap();
        block_on(core_b.set_server_bool_setting(
            dave_b,
            ServerBoolSetting::SendReadReceipts,
            initial.privacy.send_read_receipts,
        ))
        .unwrap();
        block_on(core_b.set_server_bool_setting(
            dave_b,
            ServerBoolSetting::PushOffline,
            initial.notifications.push_offline,
        ))
        .unwrap();
        block_on(core_b.set_server_bool_setting(
            dave_b,
            ServerBoolSetting::EmailOffline,
            initial.notifications.email_offline,
        ))
        .unwrap();
        block_on(core_b.remove_alert_word(dave_b, "p619sync".into())).unwrap();

        wait_settings(&core_a, dave_a, &|s| {
            s.twenty_four_hour_time == initial.twenty_four_hour_time
                && s.privacy.send_read_receipts == initial.privacy.send_read_receipts
                && s.notifications.push_offline == initial.notifications.push_offline
                && s.notifications.email_offline == initial.notifications.email_offline
                && !s.alert_words.iter().any(|w| w == "p619sync")
        });
    }
}
