use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::model::*;

/// Fields to overwrite, by name. A `null` clears a field, a missing one did not change.
pub type Changes = Map<String, Value>;

#[derive(Clone, Debug)]
pub struct Event {
    pub id: i64,
    pub data: EventData,
}

/// Builds `EventData` and its parser from one list. Each event is keyed by its `type`, plus
/// its `op` if it has one. Serde's own tagged enums cannot read maps with number keys.
macro_rules! events {
    ($($(#[$doc:meta])* $key:literal => $name:ident {
        $($(#[$attr:meta])* $field:ident: $ty:ty),* $(,)?
    })+) => {
        #[derive(Clone, Debug)]
        #[allow(clippy::large_enum_variant)] // events are handled one at a time
        pub enum EventData {
            $($(#[$doc])* $name { $($field: $ty),* },)+
            /// A type or `op` we do not know. Safe to ignore.
            Unknown { key: String },
        }

        #[cfg(test)]
        const KEYS: &[&str] = &[$($key),+];

        fn parse(key: String, fields: Value) -> serde_json::Result<EventData> {
            Ok(match key.as_str() {
                $($key => {
                    #[derive(Deserialize)]
                    struct Fields { $($(#[$attr])* $field: $ty),* }
                    let Fields { $($field),* } = serde_json::from_value(fields)?;
                    EventData::$name { $($field),* }
                })+
                _ => EventData::Unknown { key },
            })
        }
    };
}

events! {
    "heartbeat" => Heartbeat {}
    /// The server was restarted, maybe with a newer version.
    "restart" => Restart { zulip_version: String, zulip_feature_level: u32 }

    "message" => Message {
        message: Message,
        flags: Vec<String>,
        /// The `local_id` we sent, only for messages sent with this queue's id.
        local_message_id: Option<String>,
    }
    /// An edit, a move or both. The `Option`s are missing when that part did not change.
    "update_message" => UpdateMessage {
        /// Missing when the server changed it, for example to add a link preview.
        user_id: Option<u64>,
        rendering_only: bool,
        /// The edited message; `message_ids` are all the moved ones.
        message_id: u64,
        message_ids: Vec<u64>,
        /// Of the edited message.
        flags: Vec<String>,
        edit_timestamp: i64,
        content: Option<String>,
        rendered_content: Option<String>,
        is_me_message: Option<bool>,
        /// The channel before the change.
        stream_id: Option<u64>,
        new_stream_id: Option<u64>,
        orig_subject: Option<String>,
        subject: Option<String>,
        propagate_mode: Option<String>,
    }
    "delete_message" => DeleteMessage {
        message_ids: Vec<u64>,
        stream_id: Option<u64>,
        topic: Option<String>,
    }
    "update_message_flags/add" => FlagsAdded {
        flag: String,
        messages: Vec<u64>,
        /// Every message has the flag now, and `messages` is empty.
        all: bool,
    }
    "update_message_flags/remove" => FlagsRemoved {
        flag: String,
        messages: Vec<u64>,
        /// Where the messages are, only for `read`.
        #[serde(default)]
        message_details: HashMap<u64, UnreadDetails>,
    }
    "reaction/add" => ReactionAdded {
        message_id: u64,
        #[serde(flatten)]
        reaction: Reaction,
    }
    "reaction/remove" => ReactionRemoved {
        message_id: u64,
        #[serde(flatten)]
        reaction: Reaction,
    }
    "submessage" => Submessage {
        message_id: u64,
        submessage_id: u64,
        sender_id: u64,
        msg_type: String,
        content: String,
    }

    /// `recipients` is set for direct messages and includes the sender, else `stream_id` and `topic`.
    "typing/start" => TypingStarted {
        sender: UserId,
        recipients: Option<Vec<UserId>>,
        stream_id: Option<u64>,
        topic: Option<String>,
    }
    "typing/stop" => TypingStopped {
        sender: UserId,
        recipients: Option<Vec<UserId>>,
        stream_id: Option<u64>,
        topic: Option<String>,
    }
    "presence" => Presence { presences: HashMap<u64, Presence> }
    "user_status" => UserStatus {
        user_id: u64,
        #[serde(flatten)]
        status: UserStatus,
    }

    "user_topic" => UserTopic {
        #[serde(flatten)]
        user_topic: UserTopic,
    }
    "muted_users" => MutedUsers { muted_users: Vec<MutedUser> }
    "alert_words" => AlertWords { alert_words: Vec<String> }
    "user_settings/update" => UserSettingChanged { property: String, value: Value }

    "subscription/add" => SubscriptionsAdded { subscriptions: Vec<Subscription> }
    "subscription/remove" => SubscriptionsRemoved { subscriptions: Vec<ChannelId> }
    "subscription/update" => SubscriptionChanged { stream_id: u64, property: String, value: Value }
    "subscription/peer_add" => PeersAdded { stream_ids: Vec<u64>, user_ids: Vec<u64> }
    "subscription/peer_remove" => PeersRemoved { stream_ids: Vec<u64>, user_ids: Vec<u64> }

    "stream/create" => ChannelsAdded { streams: Vec<Channel> }
    /// Deleted, or we lost access.
    "stream/delete" => ChannelsRemoved { stream_ids: Vec<u64> }
    /// The `Option`s come along with a changed description or privacy.
    "stream/update" => ChannelChanged {
        stream_id: u64,
        property: String,
        value: Value,
        rendered_description: Option<String>,
        history_public_to_subscribers: Option<bool>,
        is_web_public: Option<bool>,
    }
    "channel_folder/add" => FolderAdded { channel_folder: ChannelFolder }
    "channel_folder/update" => FolderChanged { channel_folder_id: u64, data: Changes }
    /// All folder ids in their new order.
    "channel_folder/reorder" => FoldersReordered { order: Vec<u64> }

    /// `property` lacks the `realm_` prefix that [`Realm`] has.
    "realm/update" => RealmChanged { property: String, value: Value }
    "realm/update_dict" => RealmChangedMany { data: Changes }
    "realm/deactivated" => RealmDeactivated {}
    "realm_user/add" => UserAdded { person: User }
    /// We lost access to this user.
    "realm_user/remove" => UserRemoved { person: UserId }
    "realm_user/update" => UserChanged { person: UserChanges }
    "realm_emoji/add" => EmojiAdded { emoji: RealmEmoji }
    "realm_emoji/update_one" => EmojiChanged { emoji_id: String, data: Changes }
    "realm_playgrounds" => RealmPlaygrounds { realm_playgrounds: Vec<RealmPlayground> }
    "custom_profile_fields" => ProfileFields { fields: Vec<ProfileField> }

    "user_group/add" => GroupAdded { group: UserGroup }
    "user_group/update" => GroupChanged { group_id: u64, data: Changes }
    "user_group/remove" => GroupRemoved { group_id: u64 }
    "user_group/add_members" => GroupMembersAdded { group_id: u64, user_ids: Vec<u64> }
    "user_group/remove_members" => GroupMembersRemoved { group_id: u64, user_ids: Vec<u64> }
    "user_group/add_subgroups" => SubgroupsAdded { group_id: u64, direct_subgroup_ids: Vec<u64> }
    "user_group/remove_subgroups" => SubgroupsRemoved { group_id: u64, direct_subgroup_ids: Vec<u64> }

    "drafts/add" => DraftsAdded { drafts: Vec<Draft> }
    "drafts/update" => DraftChanged { draft: Draft }
    "drafts/remove" => DraftRemoved { draft_id: u64 }
    "scheduled_messages/add" => ScheduledAdded { scheduled_messages: Vec<ScheduledMessage> }
    "scheduled_messages/update" => ScheduledChanged { scheduled_message: ScheduledMessage }
    "scheduled_messages/remove" => ScheduledRemoved { scheduled_message_id: u64 }
    "saved_snippets/add" => SnippetAdded { saved_snippet: SavedSnippet }
    "saved_snippets/update" => SnippetChanged { saved_snippet: SavedSnippet }
    "saved_snippets/remove" => SnippetRemoved { saved_snippet_id: u64 }
    "reminders/add" => RemindersAdded { reminders: Vec<Reminder> }
    "reminders/remove" => ReminderRemoved { reminder_id: u64 }

    "device/add" => DeviceAdded { device_id: u64 }
    "device/remove" => DeviceRemoved { device_id: u64 }
    "device/update" => DeviceChanged {
        device_id: u64,
        #[serde(flatten)]
        changes: Changes,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct UserId {
    pub user_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ChannelId {
    pub stream_id: u64,
}

/// `changes` uses the names in [`User`], except `new_email` and `custom_profile_field`.
#[derive(Clone, Debug, Deserialize)]
pub struct UserChanges {
    pub user_id: u64,
    #[serde(flatten)]
    pub changes: Changes,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UnreadDetails {
    #[serde(default)]
    pub mentioned: bool,
    /// Everyone except us, for direct messages; else `stream_id` and `topic`.
    pub user_ids: Option<Vec<u64>>,
    pub stream_id: Option<u64>,
    pub topic: Option<String>,
}

impl Event {
    /// Fails when a known event does not look as expected. State built from events can then
    /// no longer be trusted and needs a new snapshot.
    pub fn from_json(mut json: Value) -> serde_json::Result<Self> {
        #[derive(Deserialize)]
        struct Header {
            id: i64,
            #[serde(rename = "type")]
            kind: String,
            op: Option<String>,
        }
        let Header { id, kind, op } = Header::deserialize(&json)?;
        if let Value::Object(fields) = &mut json {
            fields.retain(|name, _| !matches!(name.as_str(), "id" | "type" | "op"));
        }
        let key = op.map_or(kind.clone(), |op| format!("{kind}/{op}"));
        let data = parse(key, json)?;
        Ok(Self { id, data })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;

    use super::*;

    /// Captured from Zulip 12.1 with our own capabilities, except the last seven, which are
    /// written after `zerver/lib/event_types.py`.
    fn fixtures() -> Vec<Value> {
        serde_json::from_str(include_str!("../tests/fixtures/events.json")).unwrap()
    }

    #[test]
    fn parses_every_known_event() {
        let mut keys = HashSet::new();
        for (i, json) in fixtures().into_iter().enumerate() {
            let kind = json["type"].as_str().unwrap().to_owned();
            let event = Event::from_json(json.clone()).unwrap_or_else(|e| panic!("{e}: {json}"));
            assert_eq!(event.id, i as i64);
            // A legacy event the server still sends; `user_topic` replaced it.
            let unknown = matches!(event.data, EventData::Unknown { .. });
            assert_eq!(unknown, kind == "muted_topics", "{json}");
            keys.insert(match json["op"].as_str() {
                Some(op) => format!("{kind}/{op}"),
                None => kind,
            });
        }
        let missing: Vec<_> = KEYS.iter().filter(|k| !keys.contains(**k)).collect();
        assert!(missing.is_empty(), "no fixture for {missing:?}");
    }

    fn event(json: Value) -> EventData {
        Event::from_json(json).unwrap().data
    }

    #[test]
    fn unknown_events_keep_their_id() {
        for (json, key) in [
            (json!({"id": 7, "type": "hologram", "x": 1}), "hologram"),
            (
                json!({"id": 7, "type": "message", "op": "sing"}),
                "message/sing",
            ),
        ] {
            let event = Event::from_json(json).unwrap();
            assert_eq!(event.id, 7);
            assert!(matches!(event.data, EventData::Unknown { key: k } if k == key));
        }
    }

    #[test]
    fn unknown_enum_value_is_not_an_error() {
        let reaction = json!({"id": 1, "type": "reaction", "op": "add", "message_id": 5, "user_id": 8,
            "emoji_name": "x", "emoji_code": "y", "reaction_type": "hologram_emoji"});
        let EventData::ReactionAdded { reaction, .. } = event(reaction) else {
            panic!()
        };
        assert_eq!(reaction.reaction_type, ReactionType::Unknown);
    }

    #[test]
    fn broken_known_event_is_an_error() {
        assert!(Event::from_json(json!({"id": 1, "type": "message", "message": {}})).is_err());
    }

    #[test]
    fn null_differs_from_missing() {
        let device = json!({"id": 1, "type": "device", "op": "update", "device_id": 1,
            "pending_push_token_id": null});
        let EventData::DeviceChanged { changes, .. } = event(device) else {
            panic!()
        };
        assert_eq!(
            Value::Object(changes),
            json!({"pending_push_token_id": null})
        );
    }

    #[test]
    fn reads_number_keys() {
        let presence =
            json!({"id": 1, "type": "presence", "presences": {"9": {"active_timestamp": 5}}});
        let EventData::Presence { presences } = event(presence) else {
            panic!()
        };
        assert_eq!(presences[&9].active_timestamp, 5);
    }
}
