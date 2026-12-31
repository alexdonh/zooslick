use std::collections::HashMap;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    Client, Result,
    client::{Params, TIMEOUT, decode},
    model::*,
    route::server::check_feature_level,
};

/// Everything the server knows that matters to us, and the event queue that keeps it current.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Snapshot {
    pub queue_id: String,
    /// -1 for a new queue.
    pub last_event_id: i64,
    pub zulip_feature_level: u32,
    pub zulip_version: String,
    pub user_id: u64,
    pub max_message_id: i64,
    /// In code points.
    pub max_topic_length: usize,
    pub max_message_length: usize,
    pub max_stream_name_length: usize,
    pub max_stream_description_length: usize,
    pub max_file_upload_size_mib: u64,
    pub event_queue_longpoll_timeout_seconds: u64,
    pub server_emoji_data_url: String,
    pub server_thumbnail_formats: Vec<ThumbnailFormat>,
    pub server_presence_ping_interval_seconds: u64,
    pub server_presence_offline_threshold_seconds: u64,
    pub server_typing_started_expiry_period_milliseconds: u64,
    pub server_typing_started_wait_period_milliseconds: u64,
    pub server_typing_stopped_wait_period_milliseconds: u64,

    #[serde(flatten)]
    pub realm: Realm,
    /// Keyed by id.
    pub realm_emoji: HashMap<String, RealmEmoji>,
    pub realm_default_external_accounts: HashMap<String, ExternalAccount>,
    pub custom_profile_fields: Vec<ProfileField>,
    pub server_report_message_types: Vec<ReportReason>,
    pub realm_user_groups: Vec<UserGroup>,
    pub realm_users: Vec<User>,
    #[serde(deserialize_with = "inactive_users")]
    pub realm_non_active_users: Vec<User>,
    pub cross_realm_bots: Vec<User>,

    /// Every channel we can see, including the subscribed ones.
    pub streams: Vec<Channel>,
    pub subscriptions: Vec<Subscription>,
    pub channel_folders: Vec<ChannelFolder>,

    pub user_settings: UserSettings,
    pub user_topics: Vec<UserTopic>,
    pub muted_users: Vec<MutedUser>,
    pub alert_words: Vec<String>,
    pub user_status: HashMap<u64, UserStatus>,
    pub presences: HashMap<u64, Presence>,
    /// Send this with the next presence ping. -1 when there is no data.
    pub presence_last_update_id: i64,
    /// Seconds since 1970.
    pub server_timestamp: f64,

    pub unread_msgs: Unreads,
    pub starred_messages: Vec<u64>,
    pub recent_private_conversations: Vec<RecentDm>,
    pub drafts: Vec<Draft>,
    pub scheduled_messages: Vec<ScheduledMessage>,
    pub reminders: Vec<Reminder>,
    pub saved_snippets: Vec<SavedSnippet>,
    pub devices: HashMap<u64, Device>,
    /// Public client keys configured on the server; empty when the provider is not set up.
    #[serde(default)]
    pub giphy_api_key: String,
    #[serde(default)]
    pub tenor_api_key: String,
    #[serde(default)]
    pub klipy_api_key: String,
    /// Server-wide default Jitsi URL when the organization leaves `realm_jitsi_server_url` unset.
    #[serde(default)]
    pub server_jitsi_server_url: Option<String>,
    #[serde(default)]
    pub server_name_changes_disabled: bool,
    #[serde(default)]
    pub server_avatar_changes_disabled: bool,
    #[serde(default)]
    pub max_avatar_file_size_mib: u64,
    #[serde(default)]
    pub password_min_length: usize,
    #[serde(default)]
    pub realm_playgrounds: Vec<RealmPlayground>,
    #[serde(default)]
    pub server_can_summarize_topics: bool,
}

impl Client {
    /// The parameters decide the shape of [`Snapshot`] and [`crate::Event`], so they are fixed.
    pub async fn register(&self) -> Result<Snapshot> {
        let params = Params::new()
            .json("apply_markdown", &true)
            .json("client_gravatar", &false)
            .json("slim_presence", &true)
            .raw("include_subscribers", "partial")
            .json("idle_queue_timeout", "mobile")
            .json(
                "client_capabilities",
                &json!({
                    "notification_settings_null": true,
                    "bulk_message_deletion": true,
                    "user_avatar_url_field_optional": true,
                    "stream_typing_notifications": true,
                    "user_settings_object": true,
                    "linkifier_url_template": true,
                    "user_list_incomplete": true,
                    "include_deactivated_groups": true,
                    "empty_topic_name": true,
                    "simplified_presence_events": true,
                    "individual_emoji_changes": true,
                }),
            );
        let body = self
            .call_raw(Method::POST, "register", params, TIMEOUT)
            .await?;
        snapshot(&body)
    }
}

fn snapshot(body: &[u8]) -> Result<Snapshot> {
    #[derive(Deserialize)]
    struct Level {
        zulip_feature_level: u32,
    }
    // Checked first, because an old server's snapshot may not parse at all.
    let Level {
        zulip_feature_level: feature_level,
    } = decode(body)?;
    check_feature_level(feature_level)?;
    decode(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Error, live};

    const V12: &[u8] = include_bytes!("../../tests/fixtures/register_12.1.json");
    const V13: &[u8] = include_bytes!("../../tests/fixtures/register_13.5.json");
    const V13_GUEST: &[u8] = include_bytes!("../../tests/fixtures/register_13.5_guest.json");

    #[test]
    fn parses_captured_snapshots() {
        for (body, version) in [(V12, "12.1"), (V13, "13.5"), (V13_GUEST, "13.5")] {
            let s = snapshot(body).unwrap();
            assert_eq!(s.zulip_version, version);
            assert_eq!(s.max_topic_length, 60);
            assert_eq!(s.realm.realm_empty_topic_display_name, "general chat");
            assert_eq!(s.user_settings.emojiset, "google");
            let general = s.subscriptions.iter().find(|s| s.channel.name == "general");
            let general = general.unwrap();
            assert_eq!(general.channel.topics_policy, TopicsPolicy::AllowEmptyTopic);
            assert!(general.subscribers.is_some() || general.partial_subscribers.is_some());
            assert!(s.unread_msgs.streams.iter().any(|u| u.topic.is_empty()));
        }
    }

    #[test]
    fn roles_differ() {
        let me = |body| {
            let s = snapshot(body).unwrap();
            let me = s.realm_users.iter().find(|u| u.user_id == s.user_id);
            me.unwrap().role
        };
        assert_eq!(me(V13), Role::Owner);
        assert_eq!(me(V13_GUEST), Role::Guest);
    }

    #[test]
    fn tolerates_values_from_the_future() {
        let mut body: serde_json::Value = serde_json::from_slice(V13).unwrap();
        body["realm_topics_policy"] = "sometimes".into();
        body["user_topics"][0]["visibility_policy"] = 9.into();
        body["realm_users"][0]["role"] = 450.into();
        body["realm_can_resolve_topics_group"] =
            json!({"direct_members": [8], "direct_subgroups": [9]});
        body["realm_non_active_users"] = json!([body["realm_users"][1]]);
        let s = snapshot(body.to_string().as_bytes()).unwrap();
        assert_eq!(s.realm.realm_topics_policy, TopicsPolicy::Unknown);
        assert_eq!(
            s.user_topics[0].visibility_policy,
            VisibilityPolicy::Unknown
        );
        assert_eq!(s.realm_users[0].role, Role::Unknown);
        assert_eq!(
            s.realm.realm_can_resolve_topics_group,
            GroupSetting::Anonymous {
                direct_members: vec![8],
                direct_subgroups: vec![9]
            }
        );
        assert!(!s.realm_non_active_users[0].is_active);
    }

    #[test]
    fn refuses_old_servers() {
        let e = snapshot(br#"{"zulip_feature_level": 497}"#).unwrap_err();
        assert!(matches!(e, Error::UnsupportedServer { feature_level: 497 }));
    }

    #[tokio::test]
    async fn live_register() {
        let Some(client) = live::user("alice").await else {
            return;
        };
        let s = live::snapshot(&client).await;
        assert_eq!(s.last_event_id, -1);
        assert!(s.realm_users.len() >= 4);
    }
}
