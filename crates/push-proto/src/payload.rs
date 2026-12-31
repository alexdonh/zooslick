use serde::Deserialize;
use url::Url;

/// What a notification says once it is decrypted.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Payload {
    Message(MessagePayload),
    /// Messages that were read, deleted or lost: take their notifications away.
    Remove(RemovePayload),
    Test(TestPayload),
    /// From a newer server.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct MessagePayload {
    pub realm_url: Url,
    pub realm_name: String,
    /// The account that gets the notification.
    pub user_id: u64,
    pub sender_id: u64,
    pub sender_full_name: String,
    pub sender_avatar_url: String,
    #[serde(flatten)]
    pub recipient: Recipient,
    /// Set when only a mention of this group caused the notification.
    pub mentioned_user_group_name: Option<String>,
    pub message_id: u64,
    /// Plain text.
    pub content: String,
    /// Unix seconds.
    pub time: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum Recipient {
    Channel {
        channel_id: u64,
        channel_name: Option<String>,
        topic: String,
    },
    Direct {
        /// Everyone in the conversation, with oneself.
        recipient_user_ids: Vec<u64>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct RemovePayload {
    pub realm_url: Url,
    pub realm_name: String,
    pub user_id: u64,
    pub message_ids: Vec<u64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct TestPayload {
    pub realm_url: Url,
    pub realm_name: String,
    pub user_id: u64,
    pub time: u64,
}
