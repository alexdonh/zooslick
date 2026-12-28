use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{Client, Result, client::Params, model::VisibilityPolicy};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Topic {
    /// Empty for the channel's main messages.
    pub name: String,
    /// The newest message in it.
    pub max_id: u64,
}

impl Client {
    /// Newest first.
    pub async fn topics(&self, stream_id: u64) -> Result<Vec<Topic>> {
        #[derive(Deserialize)]
        struct Response {
            topics: Vec<Topic>,
        }
        let params = Params::new().raw("allow_empty_topic_name", true);
        let path = format!("users/me/{stream_id}/topics");
        let response: Response = self.get(&path, params).await?;
        Ok(response.topics)
    }

    pub async fn subscribers(&self, stream_id: u64) -> Result<Vec<u64>> {
        #[derive(Deserialize)]
        struct Response {
            subscribers: Vec<u64>,
        }
        let path = format!("streams/{stream_id}/members");
        let response: Response = self.get(&path, Params::new()).await?;
        Ok(response.subscribers)
    }

    /// Adds `user_ids` to a channel, or ourselves when empty. The server creates the channel
    /// if the name is not taken.
    pub async fn subscribe(&self, channel_name: &str, user_ids: &[u64]) -> Result<()> {
        let subscriptions = json!([{"name": channel_name}]);
        self.change_subscribers(Method::POST, &subscriptions, user_ids)
            .await
    }

    /// Removes `user_ids` from a channel, or ourselves when empty.
    pub async fn unsubscribe(&self, channel_name: &str, user_ids: &[u64]) -> Result<()> {
        self.change_subscribers(Method::DELETE, &json!([channel_name]), user_ids)
            .await
    }

    async fn change_subscribers(
        &self,
        method: Method,
        subscriptions: &serde_json::Value,
        user_ids: &[u64],
    ) -> Result<()> {
        let mut params = Params::new().json("subscriptions", subscriptions);
        if !user_ids.is_empty() {
            params = params.json("principals", user_ids);
        }
        self.run(method, "users/me/subscriptions", params).await
    }

    /// `property` is a field of [`crate::SubscriptionSettings`], such as `pin_to_top`.
    pub async fn set_subscription_property(
        &self,
        stream_id: u64,
        property: &str,
        value: impl Serialize,
    ) -> Result<()> {
        let data = json!([{"stream_id": stream_id, "property": property, "value": value}]);
        let params = Params::new().json("subscription_data", &data);
        self.run(Method::POST, "users/me/subscriptions/properties", params)
            .await
    }

    pub async fn set_topic_visibility(
        &self,
        stream_id: u64,
        topic: &str,
        policy: VisibilityPolicy,
    ) -> Result<()> {
        let params = Params::new()
            .json("stream_id", &stream_id)
            .raw("topic", topic)
            .json("visibility_policy", &policy);
        self.run(Method::POST, "user_topics", params).await
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Destination, NewMessage,
        live::{self, snapshot, unique},
        model::VisibilityPolicy,
    };

    #[tokio::test]
    async fn live_topics() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let general = live::channel(&alice, "general").await;
        let topic = unique("Topic");
        let message = NewMessage {
            to: Destination::Channel {
                stream_id: general,
                topic: &topic,
            },
            content: "x",
            queue_id: "",
            local_id: "",
            idempotency_key: "",
        };
        let id = alice.send_message(message).await.unwrap().id;
        let topics = alice.topics(general).await.unwrap();
        assert_eq!((&topics[0].name, topics[0].max_id), (&topic, id));
        assert!(topics.iter().any(|t| t.name.is_empty()));

        for policy in [
            VisibilityPolicy::Muted,
            VisibilityPolicy::Followed,
            VisibilityPolicy::None,
        ] {
            // the server compares topics ignoring case
            let other_case = topic.to_uppercase();
            alice
                .set_topic_visibility(general, &other_case, policy)
                .await
                .unwrap();
            let topics = snapshot(&alice).await.user_topics;
            let topic = topics
                .iter()
                .find(|t| t.topic_name.eq_ignore_ascii_case(&topic));
            let found = topic.map_or(VisibilityPolicy::None, |t| t.visibility_policy);
            assert_eq!(found, policy);
        }
        alice.delete_message(id).await.unwrap();
    }

    #[tokio::test]
    async fn live_subscriptions() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let name = "general";
        let find = async || {
            let subscriptions = snapshot(&alice).await.subscriptions;
            subscriptions.into_iter().find(|s| s.channel.name == name)
        };
        let id = find().await.unwrap().channel.stream_id;
        for pinned in [true, false] {
            alice
                .set_subscription_property(id, "pin_to_top", pinned)
                .await
                .unwrap();
            assert_eq!(find().await.unwrap().settings.pin_to_top, pinned);
        }

        let carol = live::user("carol").await.unwrap();
        let carol_id = snapshot(&carol).await.user_id;
        alice.unsubscribe(name, &[carol_id]).await.unwrap();
        let before = alice.subscribers(id).await;
        let own = snapshot(&carol).await.subscriptions;
        alice.subscribe(name, &[carol_id]).await.unwrap();
        assert!(!before.unwrap().contains(&carol_id));
        assert!(!own.iter().any(|s| s.channel.name == name));
        assert!(alice.subscribers(id).await.unwrap().contains(&carol_id));

        // without ids it means ourselves
        carol.unsubscribe(name, &[]).await.unwrap();
        carol.subscribe(name, &[]).await.unwrap();
        assert!(alice.subscribers(id).await.unwrap().contains(&carol_id));
    }
}
