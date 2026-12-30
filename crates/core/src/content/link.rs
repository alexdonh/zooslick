// Follows zulip-flutter, `lib/model/internal_link.dart`. Copyright Kandra Labs, Inc., and
// contributors. Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust; also accepts links to the followed topics and to main messages.

use url::Url;

use crate::store::{Channels, Conversation};

/// A place inside the app. `near` is the message to scroll to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Channel {
        channel_id: u64,
        near: Option<u64>,
    },
    Topic {
        channel_id: u64,
        topic: String,
        near: Option<u64>,
        /// A message that was in the topic when the link was made. If it has moved, the link
        /// means the topic where it is now.
        with: Option<u64>,
    },
    Dm {
        /// Can include us.
        user_ids: Vec<u64>,
        near: Option<u64>,
    },
    Mentions,
    Starred,
    /// The followed topics.
    Threads,
    /// Needs a temporary URL from the server to open.
    Upload {
        /// What follows `/user_uploads/`.
        path: String,
    },
}

/// Where in the app a link leads. `None` means it is for the browser.
pub(crate) fn destination(url: &str, realm: &Url, channels: &Channels) -> Option<Destination> {
    let url = Url::parse(url).ok()?;
    if url.origin() != realm.origin() {
        return None;
    }
    if let Some(path) = url.path().strip_prefix("/user_uploads/") {
        let (realm_id, file) = path.split_once('/')?;
        let valid = realm_id.parse::<u64>().is_ok() && !file.is_empty();
        return valid.then(|| Destination::Upload { path: path.into() });
    }
    if url.path() != "/" || url.query().is_some() {
        return None;
    }
    let mut parts: Vec<_> = url
        .fragment()?
        .strip_prefix("narrow/")?
        .split('/')
        .collect();
    // an even number of parts can end with the empty topic
    if parts.len() % 2 == 1 && parts.last() == Some(&"") {
        parts.pop();
    }
    let (pairs, []) = parts.as_chunks::<2>() else {
        return None;
    };

    let (mut channel, mut topic, mut dm, mut is) = (None, None, None, None);
    let (mut near, mut with) = (None, None);
    for [operator, operand] in pairs {
        let id = || operand.parse::<u64>().ok();
        let repeated = match *operator {
            "channel" | "stream" => channel.replace(channel_id(operand, channels)?).is_some(),
            "topic" | "subject" => topic.replace(decode(operand)?).is_some(),
            "dm" | "pm-with" => {
                let ids = operand.split('-').next()?.split(',');
                let ids = ids.map(|id| id.parse().ok()).collect::<Option<Vec<_>>>()?;
                dm.replace(ids).is_some()
            }
            "is" => is.replace(*operand).is_some(),
            "near" => near.replace(id()?).is_some(),
            "with" => with.replace(id()?).is_some(),
            _ => return None,
        };
        if repeated {
            return None;
        }
    }
    Some(match (channel, topic, dm, is, with) {
        (Some(channel_id), Some(topic), None, None, with) => Destination::Topic {
            channel_id,
            topic,
            near,
            with,
        },
        (Some(channel_id), None, None, None, None) => Destination::Channel { channel_id, near },
        (None, None, Some(user_ids), None, None) => Destination::Dm { user_ids, near },
        (None, None, None, Some("mentioned"), None) => Destination::Mentions,
        (None, None, None, Some("starred"), None) => Destination::Starred,
        (None, None, None, Some("followed"), None) => Destination::Threads,
        _ => return None,
    })
}

/// `42`, `42-name`, or just the name in links from before 2018.
fn channel_id(operand: &str, channels: &Channels) -> Option<u64> {
    let id = operand.split('-').next()?.parse::<u64>().ok();
    if let Some(id) = id.filter(|id| channels.by_id.contains_key(id)) {
        return Some(id);
    }
    let name = decode(operand)?;
    let by_name = channels.by_id.values().find(|c| c.name == name);
    // an unknown id can still be a channel that is hidden from us
    by_name.map(|c| c.stream_id).or(id)
}

/// Percent-encoding with `.` in place of `%`.
fn decode(operand: &str) -> Option<String> {
    let mut bytes = operand.bytes();
    let mut out = vec![];
    while let Some(byte) = bytes.next() {
        if byte == b'.' || byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            out.push((digit()? * 16 + digit()?) as u8);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

/// The address of a channel, topic or direct message conversation, as the web app writes it.
pub(crate) fn conversation_address(
    realm: &Url,
    channels: &Channels,
    self_id: u64,
    place: &Conversation,
) -> String {
    let part = match place {
        Conversation::Topic(id, topic) => {
            let channel = channels.by_id.get(id);
            let name = channel.map_or(String::new(), |c| format!("-{}", c.name.replace(' ', "-")));
            if topic.name.is_empty() {
                format!("channel/{id}{}", encode(&name))
            } else {
                format!(
                    "channel/{id}{}/topic/{}",
                    encode(&name),
                    encode(&topic.name)
                )
            }
        }
        Conversation::Dm(others) => {
            let mut ids = [&others[..], &[self_id]].concat();
            ids.sort_unstable();
            let ids: Vec<_> = ids.iter().map(u64::to_string).collect();
            format!("dm/{}", ids.join(","))
        }
        Conversation::NewThread(message_id) => return format!("{realm}#narrow/near/{message_id}"),
    };
    format!("{realm}#narrow/{part}")
}

/// The address of a message, as the web app writes it.
pub(crate) fn address(
    realm: &Url,
    channels: &Channels,
    self_id: u64,
    place: &Conversation,
    message_id: u64,
) -> String {
    let place = match place {
        Conversation::Topic(id, topic) => {
            let channel = channels.by_id.get(id);
            let name = channel.map_or(String::new(), |c| format!("-{}", c.name.replace(' ', "-")));
            format!(
                "channel/{id}{}/topic/{}",
                encode(&name),
                encode(&topic.name)
            )
        }
        Conversation::Dm(others) => {
            let mut ids = [&others[..], &[self_id]].concat();
            ids.sort_unstable();
            let ids: Vec<_> = ids.iter().map(u64::to_string).collect();
            format!("dm/{}", ids.join(","))
        }
        // finds it wherever it is
        Conversation::NewThread(_) => return format!("{realm}#narrow/near/{message_id}"),
    };
    format!("{realm}#narrow/{place}/near/{message_id}")
}

/// The opposite of [`decode`].
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' => out.push(byte.into()),
            _ => out.push_str(&format!(".{byte:02X}")),
        }
    }
    out
}
