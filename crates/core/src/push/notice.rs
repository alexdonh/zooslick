//! Notifications of phones in words, for apps that may not be running.

use zooslick_push_proto::{MessagePayload, Payload, Recipient};

use super::{PushNotification, open_push};
use crate::{Result, SecretStore, store::TopicKey};

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PushNotice {
    New {
        account_id: i64,
        message_id: u64,
        /// The same for all messages of one conversation, and for no others.
        conversation: String,
        organization: String,
        sender: String,
        /// `None` if the sender says it all: for a direct message to us alone.
        place: Option<String>,
        text: String,
        /// Seconds since 1970.
        time: i64,
    },
    /// These were read or deleted elsewhere.
    Gone {
        account_id: i64,
        message_ids: Vec<u64>,
    },
    Test {
        organization: String,
    },
    /// From a newer server. Nothing to show.
    Unknown,
}

/// Like [`open_push`], ready to show.
pub fn open_push_notice(
    secrets: &dyn SecretStore,
    push_key_id: u32,
    encrypted_data: &str,
) -> Result<PushNotice> {
    let PushNotification {
        account_id,
        payload,
    } = open_push(secrets, push_key_id, encrypted_data)?;
    Ok(match payload {
        Payload::Message(message) => new(account_id, message),
        Payload::Remove(removed) => PushNotice::Gone {
            account_id,
            message_ids: removed.message_ids,
        },
        Payload::Test(test) => PushNotice::Test {
            organization: test.realm_name,
        },
        Payload::Unknown => PushNotice::Unknown,
    })
}

fn new(account_id: i64, message: MessagePayload) -> PushNotice {
    let (conversation, place) = match message.recipient {
        Recipient::Channel {
            channel_id,
            channel_name,
            topic,
        } => {
            let channel = channel_name.as_deref().unwrap_or("Unknown channel");
            let place = match &*topic {
                "" => format!("#{channel}"),
                topic => format!("#{channel} › {topic}"),
            };
            let topic = TopicKey::new(topic);
            let key = format!("{account_id}/channel/{channel_id}/{}", topic.folded());
            (key, Some(place))
        }
        Recipient::Direct {
            mut recipient_user_ids,
        } => {
            recipient_user_ids.sort_unstable();
            let ids: Vec<_> = recipient_user_ids.iter().map(u64::to_string).collect();
            // the names of the others are not in there
            let place = match ids.len() {
                0..=2 => None,
                3 => Some("To you and 1 other".into()),
                all => Some(format!("To you and {} others", all - 2)),
            };
            (format!("{account_id}/dm/{}", ids.join(",")), place)
        }
    };
    PushNotice::New {
        account_id,
        message_id: message.message_id,
        conversation,
        organization: message.realm_name,
        sender: message.sender_full_name,
        place,
        text: match message.content.trim() {
            "" => "(attached file)".into(),
            text => text.into(),
        },
        time: i64::try_from(message.time).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(recipient: &str) -> (String, Option<String>) {
        let json = format!(
            r#"{{"realm_url": "https://a.example/", "realm_name": "A", "user_id": 8,
                "sender_id": 9, "sender_full_name": "Bob", "sender_avatar_url": "",
                "mentioned_user_group_name": null, "message_id": 45, "content": "hi",
                "time": 5, {recipient}}}"#
        );
        match new(3, serde_json::from_str(&json).unwrap()) {
            PushNotice::New {
                conversation,
                place,
                ..
            } => (conversation, place),
            _ => unreachable!(),
        }
    }

    #[test]
    fn groups_by_conversation() {
        let topic = |channel: &str, topic: &str| {
            notice(&format!(
                r#""recipient_type": "channel", "channel_id": 5, "channel_name": {channel}, "topic": "{topic}""#
            ))
        };
        let (key, place) = topic(r#""general""#, "Lunch");
        assert_eq!(place.as_deref(), Some("#general › Lunch"));
        assert_eq!(topic(r#""general""#, "lunch").0, key);
        assert_ne!(topic(r#""general""#, "dinner").0, key);
        let main = topic(r#""general""#, "");
        assert_eq!(main.1.as_deref(), Some("#general"));
        assert_eq!(topic("null", "").1.as_deref(), Some("#Unknown channel"));

        let direct = |ids: &str| {
            notice(&format!(
                r#""recipient_type": "direct", "recipient_user_ids": {ids}"#
            ))
        };
        assert_eq!(direct("[8, 9]"), ("3/dm/8,9".into(), None));
        assert_eq!(direct("[9, 8]").0, "3/dm/8,9");
        assert_eq!(direct("[8]").1, None);
        let others = |ids| direct(ids).1.unwrap();
        assert_eq!(others("[7, 8, 9]"), "To you and 1 other");
        assert_eq!(others("[6, 7, 8, 9]"), "To you and 2 others");
    }
}
