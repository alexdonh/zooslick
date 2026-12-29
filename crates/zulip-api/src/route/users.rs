use std::collections::HashMap;

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::{Client, Destination, Emoji, Result, client::Params, model::Presence};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PresenceUpdate {
    /// Send this with the next ping to get only what changed since.
    pub presence_last_update_id: i64,
    pub server_timestamp: f64,
    pub presences: HashMap<u64, Presence>,
}

impl Client {
    /// Tells others that we are typing, or stopped.
    pub async fn send_typing(&self, to: Destination<'_>, typing: bool) -> Result<()> {
        let params = match to {
            Destination::Channel { stream_id, topic } => Params::new()
                .raw("type", "channel")
                .json("stream_id", &stream_id)
                .raw("topic", topic),
            Destination::Direct(user_ids) => {
                Params::new().raw("type", "direct").json("to", user_ids)
            }
        };
        let params = params.raw("op", if typing { "start" } else { "stop" });
        self.run(Method::POST, "typing", params).await
    }

    /// Reports our own presence and returns that of others. `last_update_id` is -1 at first.
    pub async fn update_presence(
        &self,
        active: bool,
        new_user_input: bool,
        last_update_id: i64,
    ) -> Result<PresenceUpdate> {
        let params = Params::new()
            .raw("status", if active { "active" } else { "idle" })
            .raw("new_user_input", new_user_input)
            .raw("last_update_id", last_update_id);
        self.post("users/me/presence", params).await
    }

    /// An empty text and no emoji clear the status.
    pub async fn set_status(&self, text: &str, emoji: Option<Emoji<'_>>) -> Result<()> {
        let params = Params::new().raw("status_text", text);
        let params = match emoji {
            Some(emoji) => emoji.params(params),
            None => params.raw("emoji_name", ""),
        };
        self.run(Method::POST, "users/me/status", params).await
    }

    /// One of our own settings on the server, by its name in the API.
    pub async fn change_setting(&self, name: &'static str, value: impl Serialize) -> Result<()> {
        let params = Params::new().json(name, &value);
        self.run(Method::PATCH, "settings", params).await
    }

    pub async fn mute_user(&self, user_id: u64) -> Result<()> {
        let path = format!("users/me/muted_users/{user_id}");
        self.run(Method::POST, &path, Params::new()).await
    }

    pub async fn unmute_user(&self, user_id: u64) -> Result<()> {
        let path = format!("users/me/muted_users/{user_id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EventData, ReactionType, client::TIMEOUT, live};

    /// `/register` has nothing about typing, so another user's event queue has to show it.
    #[tokio::test]
    async fn live_typing() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let bob = live::user("bob").await.unwrap();
        let snapshot = bob.register().await.unwrap();
        let general = live::channel(&alice, "general").await;
        let channel = Destination::Channel {
            stream_id: general,
            topic: "",
        };
        let ids = [snapshot.user_id];
        for to in [channel, Destination::Direct(&ids)] {
            alice.send_typing(to, true).await.unwrap();
            alice.send_typing(to, false).await.unwrap();
        }
        let mut seen = vec![];
        let mut last = snapshot.last_event_id;
        while seen.len() < 4 {
            let events = bob
                .events(&snapshot.queue_id, last, true, TIMEOUT)
                .await
                .unwrap();
            for event in events {
                last = event.id;
                match event.data {
                    EventData::TypingStarted {
                        stream_id, topic, ..
                    } => seen.push((true, stream_id, topic)),
                    EventData::TypingStopped {
                        stream_id, topic, ..
                    } => seen.push((false, stream_id, topic)),
                    _ => {}
                }
            }
        }
        let main = Some(String::new());
        assert_eq!(seen[0], (true, Some(general), main.clone()));
        assert_eq!(seen[1], (false, Some(general), main));
        assert_eq!(seen[2..], [(true, None, None), (false, None, None)]);
        bob.delete_queue(&snapshot.queue_id).await.unwrap();
    }

    #[tokio::test]
    async fn live_presence_status_and_mutes() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let bob = live::user("bob").await.unwrap();
        let bob_id = live::snapshot(&bob).await.user_id;

        let update = bob.update_presence(true, true, -1).await.unwrap();
        let snapshot = live::snapshot(&alice).await;
        let age = update.server_timestamp - snapshot.presences[&bob_id].active_timestamp as f64;
        assert!(age < 120.0, "{age}");
        assert!(snapshot.presence_last_update_id > 0);

        let emoji = Emoji {
            name: "car",
            code: "1f697",
            reaction_type: ReactionType::UnicodeEmoji,
        };
        bob.set_status("Driving", Some(emoji)).await.unwrap();
        let status = live::snapshot(&alice).await.user_status[&bob_id].clone();
        assert_eq!(status.status_text.as_deref(), Some("Driving"));
        assert_eq!(status.emoji_code.as_deref(), Some("1f697"));
        bob.set_status("", None).await.unwrap();
        assert!(
            !live::snapshot(&alice)
                .await
                .user_status
                .contains_key(&bob_id)
        );

        alice.mute_user(bob_id).await.unwrap();
        let muted = live::snapshot(&alice).await.muted_users;
        alice.unmute_user(bob_id).await.unwrap();
        assert!(muted.iter().any(|m| m.id == bob_id));
        assert!(live::snapshot(&alice).await.muted_users.is_empty());
    }
}
