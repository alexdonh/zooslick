// Rules and test cases ported from Zulip, `web/src/message_notifications.ts`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust; the banner and the sound share one rule.

//! Which new messages a person hears about, by their settings in Zulip.

use chrono::Local;
use url::Url;
use zooslick_api::{EventData, Message, VisibilityPolicy};

use crate::{
    Core, Error, Result,
    content::{parse, plain_text},
    store::{Conversation, Store, TopicKey, has_mention},
    sync::LiveData,
    vm::{TimelineTarget, title},
};

const PAUSED_UNTIL: &str = "notifications_paused_until";
/// After a night with the lid closed, all its messages arrive at once. The numbers of unread
/// messages tell enough then. In seconds.
const TOO_OLD: i64 = 10 * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Notice {
    New {
        account_id: i64,
        message_id: u64,
        title: String,
        text: String,
        /// At least one of these two is true.
        shows: bool,
        sounds: bool,
    },
    /// These were read or deleted, here or elsewhere.
    Gone {
        account_id: i64,
        message_ids: Vec<u64>,
    },
}

impl Core {
    /// Of all accounts, also of later connections. A second call ends the first channel.
    pub fn notices(&self) -> async_channel::Receiver<Notice> {
        let (sender, notices) = async_channel::unbounded();
        self.accounts.set_notices(sender);
        notices
    }

    /// "Do not disturb" on this device, for all accounts. In seconds since 1970; `None` ends it.
    pub fn pause_notifications(&self, until: Option<i64>) -> Result<()> {
        self.set_setting(PAUSED_UNTIL, &until.unwrap_or(0).to_string())
    }

    /// Until when, if they are paused now.
    pub fn notifications_paused(&self) -> Result<Option<i64>> {
        let until = self.setting(PAUSED_UNTIL)?;
        let until = until.and_then(|until| until.parse().ok());
        Ok(until.filter(|until| *until > Local::now().timestamp()))
    }

    /// Where a message is now: people move messages and rename threads. Right after the start
    /// this waits for the server.
    pub async fn place_of(&self, account_id: i64, message_id: u64) -> Result<TimelineTarget> {
        self.wait_for_store(account_id).await?;
        let client = self.client(account_id)?;
        let self_id = self.session.user_id(account_id)?;
        self.run(async move {
            let message = client.message(message_id).await?;
            let place = Conversation::of(&message, self_id).ok();
            let target = place.and_then(TimelineTarget::of);
            target.ok_or(Error::NoSuchMessage)
        })
        .await
    }

    /// Answers a message from its notification, in a thread if it is a main message. Waits
    /// until the answer is sent, and says why it was not.
    pub async fn reply(
        &self,
        account_id: i64,
        message_id: u64,
        text: String,
    ) -> Result<Option<String>> {
        let target = answer_to(self.place_of(account_id, message_id).await?, message_id);
        self.send_message(account_id, target, text)?;
        self.finish_sending(account_id).await
    }

    /// Those of the messages that nobody needs to hear about any more. Fails until the server
    /// has told what is unread now.
    pub fn no_longer_unread(&self, account_id: i64, message_ids: Vec<u64>) -> Result<Vec<u64>> {
        self.read_live(account_id, |live| {
            let store = live.current_store().ok_or(Error::NotConnected)?;
            // after a while in the background, one may have come that we have not heard of
            let is_read =
                |id: &u64| *id <= live.newest && store.unreads.is_unread(*id) == Some(false);
            Ok(message_ids.into_iter().filter(is_read).collect())
        })?
    }
}

impl LiveData {
    pub(crate) fn notify(&mut self, event: &EventData) {
        let Some(store) = &self.store else {
            return;
        };
        let EventData::Message { message, flags, .. } = event else {
            return;
        };
        if message.timestamp < Local::now().timestamp() - TOO_OLD {
            return;
        }
        let (shows, sounds) = wanted(store, message, flags);
        if !shows && !sounds {
            return;
        }
        let Some((title, text)) = words(store, self.realm(), message) else {
            return;
        };
        self.noticed.push(message.id);
        self.accounts.notice(Notice::New {
            account_id: self.account_id(),
            message_id: message.id,
            title,
            text,
            shows,
            sounds,
        });
    }

    /// Takes back what is no longer news.
    pub(crate) fn withdraw_notices(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let is_gone = |id: &mut u64| store.unreads.is_unread(*id) != Some(true);
        let message_ids: Vec<_> = self.noticed.extract_if(.., is_gone).collect();
        if !message_ids.is_empty() {
            self.accounts.notice(Notice::Gone {
                account_id: self.account_id(),
                message_ids,
            });
        }
    }
}

fn answer_to(place: TimelineTarget, message_id: u64) -> TimelineTarget {
    match place {
        TimelineTarget::Topic { channel_id, topic } if topic.is_empty() => {
            TimelineTarget::NewThread {
                channel_id,
                message_id,
                name: String::new(),
            }
        }
        place => place,
    }
}

/// Whether to show a message, and whether to make a sound for it.
fn wanted(store: &Store, message: &Message, flags: &[String]) -> (bool, bool) {
    let has = |flag: &str| flags.iter().any(|f| f == flag);
    // the server marks what muted people write as read, but a little later
    let is_muted = store.users.muted.contains(&message.sender_id);
    if message.sender_id == store.user_id || is_muted || has("read") {
        return (false, false);
    }
    let settings = &store.settings;
    let is_personal = message.stream_id.is_none() || has("mentioned") || has("has_alert_word");
    let Some(channel) = message.stream_id else {
        return (
            settings.enable_desktop_notifications,
            settings.enable_sounds,
        );
    };

    let policy = store
        .channels
        .topic_policies
        .get(&(channel, TopicKey::new(&*message.subject)));
    let subscription = store.channels.subscribed.get(&channel).map(|s| &s.settings);
    let is_followed = policy == Some(&VisibilityPolicy::Followed);
    let has_any_mention = has_mention(flags);
    let is_quiet = match policy {
        Some(VisibilityPolicy::Muted) => true,
        Some(VisibilityPolicy::Unmuted | VisibilityPolicy::Followed) => false,
        // only the channel's own setting counts here, not the general one
        _ => subscription.is_some_and(|s| {
            s.is_muted && !(has_any_mention && s.wildcard_mentions_notify == Some(true))
        }),
    };
    if is_quiet && !has("mentioned") {
        return (false, false);
    }

    let in_channel =
        |own: Option<bool>, general: bool| subscription.is_some() && own.unwrap_or(general);
    let wildcards = subscription.and_then(|s| s.wildcard_mentions_notify);
    let for_all = in_channel(wildcards, settings.wildcard_mentions_notify)
        || is_followed && settings.enable_followed_topic_wildcard_mentions_notify;
    let is_personal = is_personal || has_any_mention && for_all;
    let desktop = subscription.and_then(|s| s.desktop_notifications);
    let audible = subscription.and_then(|s| s.audible_notifications);
    (
        in_channel(desktop, settings.enable_stream_desktop_notifications)
            || is_followed && settings.enable_followed_topic_desktop_notifications
            || is_personal && settings.enable_desktop_notifications,
        in_channel(audible, settings.enable_stream_audible_notifications)
            || is_followed && settings.enable_followed_topic_audible_notifications
            || is_personal && settings.enable_sounds,
    )
}

/// Title and text.
fn words(store: &Store, realm: &Url, message: &Message) -> Option<(String, String)> {
    let known = store.users.by_id.get(&message.sender_id);
    let sender = known.map_or(&message.sender_full_name, |person| &person.full_name);
    let place = Conversation::of(message, store.user_id).ok()?;
    let place = match place {
        Conversation::Dm(mut others) => {
            others.retain(|id| *id != message.sender_id);
            Conversation::Dm(others)
        }
        place => place,
    };
    let is_pair = matches!(&place, Conversation::Dm(others) if others.is_empty());
    let place = title(store, realm, &TimelineTarget::of(place)?);
    let title = match place.topic {
        _ if is_pair => sender.clone(),
        _ if place.is_direct => format!("{sender} ({})", place.name),
        Some(topic) => format!("{sender} in #{} › {topic}", place.name),
        None => format!("{sender} in #{}", place.name),
    };
    if place.is_direct && !store.settings.pm_content_in_desktop_notifications {
        return Some((title, "New direct message".into()));
    }
    let text = plain_text(&parse(&message.content, realm));
    let text = match text.strip_prefix("/me ") {
        Some(rest) if message.is_me_message => format!("{sender} {rest}"),
        _ if text.is_empty() => "(attached file)".into(),
        _ => text,
    };
    Some((title, text))
}

#[cfg(test)]
mod tests;
