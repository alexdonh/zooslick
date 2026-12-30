//! Messages that repeat another one: quotes and forwarded messages.

use url::Url;
use zooslack_api::Message;

use super::{TimelineTarget, name_of};
use crate::{
    Core, Error, Result,
    content::address,
    store::{Conversation, Store},
    thread::reply::quoted,
};

impl Core {
    /// For the composer. `selection` is what the person selected of the message, if not all.
    pub async fn quote(
        &self,
        account_id: i64,
        message_id: u64,
        selection: Option<String>,
    ) -> Result<String> {
        self.quoted(account_id, message_id, selection, None).await
    }

    /// Sends a message on, with a comment that can be empty.
    pub async fn forward(
        &self,
        account_id: i64,
        message_id: u64,
        selection: Option<String>,
        comment: &str,
        to: TimelineTarget,
    ) -> Result<()> {
        let comment = comment.trim();
        let quote = self
            .quoted(account_id, message_id, selection, Some(comment))
            .await?;
        let text = match comment {
            "" => quote,
            _ => format!("{comment}\n\n{quote}"),
        };
        self.send_message(account_id, to, text)?;
        Ok(())
    }

    /// With a `comment` it also says where the message was.
    async fn quoted(
        &self,
        account_id: i64,
        message_id: u64,
        selection: Option<String>,
        comment: Option<&str>,
    ) -> Result<String> {
        let client = self.client(account_id)?;
        let (message, source) = self
            .run(async move {
                let source = async {
                    match selection {
                        Some(selection) => Ok(selection),
                        None => client.message_source(message_id).await,
                    }
                };
                Ok(tokio::try_join!(client.message(message_id), source)?)
            })
            .await?;
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let head = head(store, live.realm(), &message, comment.is_some());
            let used = comment.map_or(0, |comment| comment.chars().count() + 2);
            let max_length = store.realm.limits.max_message_length;
            Ok(quoted(&head, &source, max_length, used))
        })?
    }
}

/// "Alice said:" with a link, and if wanted where.
fn head(store: &Store, realm: &Url, message: &Message, with_place: bool) -> String {
    let mention = |id| format!("@_**{}|{id}**", name_of(store, id));
    let sender = match store.users.by_id.get(&message.sender_id) {
        Some(_) => mention(message.sender_id),
        None => format!("@_**{}|{}**", message.sender_full_name, message.sender_id),
    };
    let place = Conversation::of(message, store.user_id).ok();
    let link = place.as_ref().map(|place| {
        let id = message.id;
        address(realm, &store.channels, store.user_id, place, id)
    });
    let link = link.unwrap_or_default();
    let place = match place.filter(|_| with_place) {
        Some(Conversation::Topic(channel, topic)) => {
            let name = store.channels.by_id.get(&channel).map(|c| &*c.name);
            let name = name.unwrap_or("unknown channel");
            format!(" in {}", channel_link(name, &topic.name, &link))
        }
        Some(Conversation::Dm(mut people)) => {
            people.push(store.user_id);
            people.retain(|id| *id != message.sender_id);
            let people: Vec<_> = people.into_iter().map(mention).collect();
            match &people[..] {
                [] => String::new(),
                people => format!(" to {}", people.join(", ")),
            }
        }
        _ => String::new(),
    };
    format!("{sender} [said]({link}){place}:\n")
}

/// `#**channel>topic**`, or a usual link if a name has characters that end or change that.
fn channel_link(channel: &str, topic: &str, url: &str) -> String {
    let text = match topic {
        "" => channel.to_owned(),
        _ => format!("{channel}>{topic}"),
    };
    let special = ['`', '*', '&', '[', ']'];
    let is_plain = !channel.contains('>')
        && ![channel, topic]
            .iter()
            .any(|name| name.contains(special) || name.contains("$$") || name.contains('>'));
    if is_plain {
        return format!("#**{text}**");
    }
    let mut safe = String::from("#");
    for c in text.chars() {
        match c {
            '`' | '*' | '&' | '[' | ']' | '$' | '>' => safe += &format!("&#{};", u32::from(c)),
            _ => safe.push(c),
        }
    }
    format!("[{safe}]({url})")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::store::tests::snapshot;

    #[test]
    fn says_who_and_where() {
        let store = Store::new(snapshot());
        let realm = "https://a.example".parse().unwrap();
        let message = |place: serde_json::Value| -> Message {
            let mut message = json!({
                "id": 5, "sender_id": 9, "sender_full_name": "Old name", "avatar_url": null,
                "content": "", "timestamp": 1, "subject": "", "reactions": [], "submessages": [],
                "last_edit_timestamp": null, "last_moved_timestamp": null,
                "match_content": null, "match_subject": null,
            });
            let place = place.as_object().unwrap().clone();
            message.as_object_mut().unwrap().extend(place);
            serde_json::from_value(message).unwrap()
        };
        let in_topic = message(json!({
            "type": "stream", "stream_id": 3, "subject": "lunch", "display_recipient": "general",
        }));
        let link = "https://a.example/#narrow/channel/3-general/topic/lunch/near/5";
        assert_eq!(
            head(&store, &realm, &in_topic, false),
            format!("@_**Bob|9** [said]({link}):\n")
        );
        assert_eq!(
            head(&store, &realm, &in_topic, true),
            format!("@_**Bob|9** [said]({link}) in #**general>lunch**:\n")
        );
        let dm = message(json!({
            "type": "private", "stream_id": null, "display_recipient":
                [{"id": 8, "full_name": "Alice"}, {"id": 9, "full_name": "Bob"}],
        }));
        assert_eq!(
            head(&store, &realm, &dm, true),
            "@_**Bob|9** [said](https://a.example/#narrow/dm/8,9/near/5) to @_**Alice|8**:\n"
        );
    }

    #[test]
    fn special_names_need_a_usual_link() {
        assert_eq!(channel_link("a", "", "u"), "#**a**");
        assert_eq!(channel_link("a", "b c", "u"), "#**a>b c**");
        assert_eq!(channel_link("a", "x*y", "u"), "[#a&#62;x&#42;y](u)");
        assert_eq!(channel_link("a", "$5", "u"), "#**a>$5**");
    }
}
