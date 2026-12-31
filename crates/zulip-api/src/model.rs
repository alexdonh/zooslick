//! Types shared by the `/register` snapshot, events and message routes.
//!
//! Only fields that Zooslick uses are listed. Types that change through `property`/`value`
//! events implement `Serialize`, so an update can be applied by field name. The others do so for
//! the copy on the device.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};

/// An enum sent as a number. Numbers we do not know become `Unknown`.
macro_rules! int_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
        #[serde(from = "i64", into = "i64")]
        pub enum $name { $($variant,)+ Unknown }

        impl From<i64> for $name {
            fn from(value: i64) -> Self {
                match value { $($value => Self::$variant,)+ _ => Self::Unknown }
            }
        }

        impl From<$name> for i64 {
            fn from(value: $name) -> Self {
                match value { $($name::$variant => $value,)+ $name::Unknown => -1 }
            }
        }
    };
}

int_enum!(Role { Owner = 100, Administrator = 200, Moderator = 300, Member = 400, Guest = 600 });
int_enum!(VisibilityPolicy { None = 0, Muted = 1, Unmuted = 2, Followed = 3 });
int_enum!(
    /// When Zulip follows a topic by itself.
    AutoFollowPolicy { Participate = 1, Send = 2, Start = 3, Never = 4 }
);
int_enum!(ProfileFieldType {
    ShortText = 1,
    LongText = 2,
    Choice = 3,
    Date = 4,
    Link = 5,
    User = 6,
    ExternalAccount = 7,
    Pronouns = 8,
});
int_enum!(
    /// Whether channels with no recent messages are hidden in the sidebar.
    DemoteInactiveStreams { Automatic = 1, Always = 2, Never = 3 }
);
int_enum!(
    /// Maximum rating of GIFs retrieved from GIPHY, Tenor and KLIPY.
    GifRatingPolicy {
        Disabled = 0,
        G = 1,
        Pg = 2,
        Pg13 = 3,
        R = 4,
    }
);
int_enum!(
    /// Video call provider configured for the organization.
    VideoChatProvider {
        Disabled = 0,
        JitsiMeet = 1,
        Zoom = 3,
        BigBlueButton = 4,
        ZoomServerToServer = 5,
        ConstructorGroups = 6,
        NextcloudTalk = 7,
        Webex = 8,
        GoogleMeet = 9,
    }
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TopicsPolicy {
    /// Channels only: use the organization's policy.
    Inherit,
    AllowEmptyTopic,
    DisableEmptyTopic,
    /// Channels only.
    EmptyTopicOnly,
    #[serde(other)]
    Unknown,
}

/// The namespace of an `emoji_code`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactionType {
    UnicodeEmoji,
    RealmEmoji,
    ZulipExtraEmoji,
    #[serde(other)]
    Unknown,
}

impl ReactionType {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::UnicodeEmoji => "unicode_emoji",
            Self::RealmEmoji => "realm_emoji",
            Self::ZulipExtraEmoji => "zulip_extra_emoji",
            Self::Unknown => "unknown",
        }
    }
}

/// Who has a permission: a named group, or an unnamed set of users and groups.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum GroupSetting {
    Group(u64),
    Anonymous {
        #[serde(deserialize_with = "sorted")]
        direct_members: Vec<u64>,
        #[serde(deserialize_with = "sorted")]
        direct_subgroups: Vec<u64>,
    },
}

/// Events list them in any order, which must not look like a difference.
fn sorted<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<u64>, D::Error> {
    let mut ids = Vec::deserialize(json)?;
    ids.sort_unstable();
    Ok(ids)
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct User {
    pub user_id: u64,
    pub full_name: String,
    /// Made up by the server when the real address, `delivery_email`, is hidden from us.
    pub email: String,
    pub delivery_email: Option<String>,
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub avatar_version: u32,
    pub role: Role,
    pub is_bot: bool,
    pub bot_owner_id: Option<u64>,
    #[serde(default)]
    pub is_system_bot: bool,
    /// `/register` leaves this out and uses separate lists instead; see [`crate::Snapshot`].
    #[serde(default = "yes")]
    pub is_active: bool,
    #[serde(default)]
    pub timezone: String,
    pub date_joined: String,
    /// Missing for bots.
    #[serde(default)]
    pub profile_data: HashMap<u64, ProfileValue>,
}

fn yes() -> bool {
    true
}

pub(crate) fn inactive_users<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<User>, D::Error> {
    let mut users = Vec::<User>::deserialize(d)?;
    for user in &mut users {
        user.is_active = false;
    }
    Ok(users)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileValue {
    pub value: String,
    pub rendered_value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Channel {
    pub stream_id: u64,
    pub name: String,
    pub description: String,
    pub rendered_description: String,
    pub creator_id: Option<u64>,
    pub date_created: i64,
    pub first_message_id: Option<u64>,
    pub folder_id: Option<u64>,
    pub invite_only: bool,
    pub is_web_public: bool,
    pub is_archived: bool,
    pub is_recently_active: bool,
    pub history_public_to_subscribers: bool,
    /// `None` means as in the organization, -1 for ever.
    pub message_retention_days: Option<i64>,
    pub stream_weekly_traffic: Option<u64>,
    pub subscriber_count: u32,
    pub topics_policy: TopicsPolicy,
    pub can_add_subscribers_group: GroupSetting,
    pub can_remove_subscribers_group: GroupSetting,
    pub can_administer_channel_group: GroupSetting,
    pub can_create_topic_group: GroupSetting,
    pub can_delete_any_message_group: GroupSetting,
    pub can_delete_own_message_group: GroupSetting,
    pub can_move_messages_out_of_channel_group: GroupSetting,
    pub can_move_messages_within_channel_group: GroupSetting,
    pub can_resolve_topics_group: GroupSetting,
    pub can_send_message_group: GroupSetting,
    pub can_subscribe_group: GroupSetting,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Subscription {
    #[serde(flatten)]
    pub channel: Channel,
    #[serde(flatten)]
    pub settings: SubscriptionSettings,
    /// The full list, or else `partial_subscribers`: large channels only list some people.
    pub subscribers: Option<Vec<u64>>,
    pub partial_subscribers: Option<Vec<u64>>,
}

/// Our own choices for a channel.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SubscriptionSettings {
    pub color: String,
    pub is_muted: bool,
    pub pin_to_top: bool,
    /// `None` means the user's general setting applies.
    pub desktop_notifications: Option<bool>,
    pub audible_notifications: Option<bool>,
    pub push_notifications: Option<bool>,
    pub email_notifications: Option<bool>,
    pub wildcard_mentions_notify: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChannelFolder {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub rendered_description: String,
    pub order: i64,
    pub is_archived: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct UserGroup {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub members: Vec<u64>,
    pub direct_subgroup_ids: Vec<u64>,
    pub is_system_group: bool,
    #[serde(default)]
    pub deactivated: bool,
    pub can_add_members_group: GroupSetting,
    pub can_join_group: GroupSetting,
    pub can_leave_group: GroupSetting,
    pub can_manage_group: GroupSetting,
    pub can_mention_group: GroupSetting,
    pub can_remove_members_group: GroupSetting,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ProfileField {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: ProfileFieldType,
    pub name: String,
    pub hint: String,
    /// JSON whose shape depends on `kind`.
    pub field_data: String,
    pub order: i64,
    #[serde(default)]
    pub display_in_profile_summary: bool,
    #[serde(default)]
    pub required: bool,
    #[serde(default = "yes")]
    pub editable_by_user: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MutedUser {
    pub id: u64,
    pub timestamp: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RealmEmoji {
    /// The `emoji_code` used in reactions.
    pub id: String,
    pub name: String,
    pub source_url: String,
    /// Set for animated emoji.
    pub still_url: Option<String>,
    pub deactivated: bool,
    /// Who added it.
    pub author_id: Option<u64>,
}

/// A missing field did not change; an empty one was cleared.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct UserStatus {
    pub status_text: Option<String>,
    pub emoji_name: Option<String>,
    pub emoji_code: Option<String>,
    pub reaction_type: Option<ReactionType>,
}

/// Seconds since 1970, or 0 when never seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Presence {
    pub active_timestamp: i64,
    pub idle_timestamp: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct UserTopic {
    pub stream_id: u64,
    pub topic_name: String,
    pub visibility_policy: VisibilityPolicy,
    pub last_updated: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RecentDm {
    /// Everyone except us; empty for messages to self.
    pub user_ids: Vec<u64>,
    pub max_message_id: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Unreads {
    pub pms: Vec<UnreadDm>,
    pub streams: Vec<UnreadTopic>,
    pub huddles: Vec<UnreadGroupDm>,
    pub mentions: Vec<u64>,
    pub count: u64,
    /// There were more unreads than the server lists.
    pub old_unreads_missing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct UnreadDm {
    pub other_user_id: u64,
    pub unread_message_ids: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct UnreadTopic {
    pub stream_id: u64,
    pub topic: String,
    pub unread_message_ids: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct UnreadGroupDm {
    /// All members including us, sorted and comma-separated.
    pub user_ids_string: String,
    pub unread_message_ids: Vec<u64>,
}

/// A device registered for push notifications.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Device {
    pub push_key_id: Option<u64>,
    pub push_token_id: Option<String>,
    pub pending_push_token_id: Option<String>,
    pub push_token_last_updated_timestamp: Option<i64>,
    pub push_registration_error_code: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct SavedSnippet {
    pub id: u64,
    pub title: String,
    pub content: String,
    pub date_created: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum DraftType {
    /// No recipient chosen yet.
    #[serde(rename = "")]
    None,
    #[serde(rename = "stream")]
    Channel,
    #[serde(rename = "private")]
    Direct,
    #[serde(other, rename = "unknown")]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Draft {
    /// Chosen by the server, which refuses drafts that are sent with one.
    #[serde(skip_serializing)]
    pub id: Option<u64>,
    #[serde(rename = "type")]
    pub kind: DraftType,
    /// One channel id, or user ids.
    pub to: Vec<u64>,
    pub topic: String,
    pub content: String,
    /// The server fills this in when it is left out. Older drafts can have fractions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ScheduledTo {
    Channel(u64),
    Direct(Vec<u64>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScheduledMessage {
    pub scheduled_message_id: u64,
    pub to: ScheduledTo,
    /// Only for channel messages.
    pub topic: Option<String>,
    pub content: String,
    pub rendered_content: String,
    pub scheduled_delivery_timestamp: i64,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Reminder {
    pub reminder_id: u64,
    pub reminder_target_message_id: u64,
    pub content: String,
    pub rendered_content: String,
    pub scheduled_delivery_timestamp: i64,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct UserSettings {
    /// `None` means whatever is usual in the user's language.
    pub twenty_four_hour_time: Option<bool>,
    #[serde(default)]
    pub timezone: String,
    pub automatically_follow_topics_policy: AutoFollowPolicy,
    pub display_emoji_reaction_users: bool,
    pub emojiset: String,
    pub enable_drafts_synchronization: bool,
    pub enable_desktop_notifications: bool,
    pub enable_sounds: bool,
    pub enable_stream_audible_notifications: bool,
    pub enable_stream_desktop_notifications: bool,
    #[serde(default)]
    pub enable_stream_push_notifications: bool,
    #[serde(default)]
    pub enable_stream_email_notifications: bool,
    pub enable_followed_topic_audible_notifications: bool,
    pub enable_followed_topic_desktop_notifications: bool,
    #[serde(default)]
    pub enable_followed_topic_push_notifications: bool,
    #[serde(default)]
    pub enable_followed_topic_email_notifications: bool,
    pub enable_followed_topic_wildcard_mentions_notify: bool,
    #[serde(default)]
    pub enable_offline_push_notifications: bool,
    #[serde(default)]
    pub enable_online_push_notifications: bool,
    #[serde(default)]
    pub enable_offline_email_notifications: bool,
    #[serde(default)]
    pub enable_digest_emails: bool,
    #[serde(default)]
    pub message_content_in_email_notifications: bool,
    pub enter_sends: bool,
    pub pm_content_in_desktop_notifications: bool,
    pub presence_enabled: bool,
    #[serde(default = "yes")]
    pub receives_typing_notifications: bool,
    pub send_private_typing_notifications: bool,
    pub send_stream_typing_notifications: bool,
    pub send_read_receipts: bool,
    pub starred_message_counts: bool,
    pub translate_emoticons: bool,
    pub wildcard_mentions_notify: bool,
    #[serde(default = "default_demote")]
    pub demote_inactive_streams: DemoteInactiveStreams,
}

fn default_demote() -> DemoteInactiveStreams {
    DemoteInactiveStreams::Automatic
}

/// Organization settings. A `realm` event names the property without the `realm_` prefix.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Realm {
    pub realm_name: String,
    pub realm_icon_url: String,
    pub realm_description: String,
    pub realm_topics_policy: TopicsPolicy,
    /// What to call the empty topic, for example "general chat".
    pub realm_empty_topic_display_name: String,
    pub realm_default_code_block_language: String,
    pub realm_gif_rating_policy: GifRatingPolicy,
    pub realm_video_chat_provider: VideoChatProvider,
    pub realm_jitsi_server_url: Option<String>,
    pub realm_allow_message_editing: bool,
    pub realm_message_edit_history_visibility_policy: String,
    pub realm_enable_read_receipts: bool,
    /// Days; `None` and -1 mean for ever. Channels can differ.
    #[serde(default)]
    pub realm_message_retention_days: Option<i64>,
    pub realm_presence_disabled: bool,
    #[serde(default)]
    pub realm_name_changes_disabled: bool,
    #[serde(default)]
    pub realm_avatar_changes_disabled: bool,
    #[serde(default)]
    pub realm_email_auth_enabled: bool,
    #[serde(default)]
    pub realm_password_auth_enabled: bool,
    /// Where reports about messages go; -1 if nobody takes them.
    pub realm_moderation_request_channel_id: i64,
    /// Days until a new member counts as a full member.
    pub realm_waiting_period_threshold: u32,
    /// These limits are in seconds; `None` means no limit.
    pub realm_message_content_edit_limit_seconds: Option<u64>,
    pub realm_message_content_delete_limit_seconds: Option<u64>,
    pub realm_move_messages_within_stream_limit_seconds: Option<u64>,
    pub realm_move_messages_between_streams_limit_seconds: Option<u64>,
    pub realm_can_add_custom_emoji_group: GroupSetting,
    pub realm_can_add_subscribers_group: GroupSetting,
    pub realm_can_create_groups: GroupSetting,
    pub realm_can_create_private_channel_group: GroupSetting,
    pub realm_can_create_public_channel_group: GroupSetting,
    pub realm_can_delete_any_message_group: GroupSetting,
    pub realm_can_delete_own_message_group: GroupSetting,
    pub realm_can_invite_users_group: GroupSetting,
    pub realm_can_manage_all_groups: GroupSetting,
    pub realm_can_mention_many_users_group: GroupSetting,
    pub realm_can_move_messages_between_channels_group: GroupSetting,
    pub realm_can_move_messages_between_topics_group: GroupSetting,
    pub realm_can_resolve_topics_group: GroupSetting,
    pub realm_can_summarize_topics_group: GroupSetting,
    pub realm_create_multiuse_invite_group: GroupSetting,
    pub realm_direct_message_initiator_group: GroupSetting,
    pub realm_direct_message_permission_group: GroupSetting,
}

/// Why someone reports a message.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReportReason {
    /// `other` needs an explanation.
    pub key: String,
    /// In the language of the person.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RealmPlayground {
    pub id: u64,
    pub name: String,
    pub pygments_language: String,
    pub url_template: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ExternalAccount {
    pub name: String,
    pub text: String,
    pub hint: String,
    pub url_pattern: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ThumbnailFormat {
    pub name: String,
    pub max_width: u32,
    pub max_height: u32,
    pub format: String,
    pub animated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub enum MessageType {
    #[serde(rename = "stream", alias = "channel")]
    Channel,
    #[serde(rename = "private", alias = "direct")]
    Direct,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Message {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: MessageType,
    pub sender_id: u64,
    pub sender_full_name: String,
    pub avatar_url: Option<String>,
    /// HTML.
    pub content: String,
    pub timestamp: i64,
    /// Only for channel messages.
    pub stream_id: Option<u64>,
    /// The topic; empty for a channel's main messages and for direct messages.
    pub subject: String,
    pub display_recipient: Recipient,
    #[serde(default)]
    pub is_me_message: bool,
    pub reactions: Vec<Reaction>,
    pub submessages: Vec<Submessage>,
    pub last_edit_timestamp: Option<i64>,
    pub last_moved_timestamp: Option<i64>,
    /// Missing in events, which carry the flags next to the message.
    #[serde(default)]
    pub flags: Vec<String>,
    /// Content and topic with search hits highlighted, only when searching.
    pub match_content: Option<String>,
    pub match_subject: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Recipient {
    /// The channel's name when the message was sent to us; look up the id instead.
    Channel(String),
    /// Everyone in the conversation, including us.
    Users(Vec<RecipientUser>),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RecipientUser {
    pub id: u64,
    pub full_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Reaction {
    pub user_id: u64,
    pub emoji_name: String,
    pub emoji_code: String,
    pub reaction_type: ReactionType,
}

/// One step of a poll or to-do list.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Submessage {
    pub id: u64,
    pub message_id: u64,
    pub sender_id: u64,
    pub msg_type: String,
    /// JSON.
    pub content: String,
}
