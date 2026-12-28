use reqwest::Method;
use serde::Deserialize;

use crate::{
    Client, Destination, Result,
    client::Params,
    model::{Reminder, ScheduledMessage},
};

impl Client {
    /// Without those already sent.
    pub async fn scheduled_messages(&self) -> Result<Vec<ScheduledMessage>> {
        #[derive(Deserialize)]
        struct Response {
            scheduled_messages: Vec<ScheduledMessage>,
        }
        let response: Response = self.get("scheduled_messages", Params::new()).await?;
        Ok(response.scheduled_messages)
    }

    /// `deliver_at` is in seconds since 1970. Returns the new id.
    pub async fn schedule_message(
        &self,
        to: Destination<'_>,
        content: &str,
        deliver_at: i64,
    ) -> Result<u64> {
        #[derive(Deserialize)]
        struct Response {
            scheduled_message_id: u64,
        }
        let params = to
            .params()
            .raw("content", content)
            .json("scheduled_delivery_timestamp", &deliver_at);
        let response: Response = self.post("scheduled_messages", params).await?;
        Ok(response.scheduled_message_id)
    }

    /// Changes only what is given. A message that failed to send needs a new `deliver_at`.
    pub async fn edit_scheduled_message(
        &self,
        id: u64,
        to: Option<Destination<'_>>,
        content: Option<&str>,
        deliver_at: Option<i64>,
    ) -> Result<()> {
        let params = to.map_or_else(Params::new, Destination::params);
        let params = params
            .raw_opt("content", content)
            .raw_opt("scheduled_delivery_timestamp", deliver_at);
        self.run(Method::PATCH, &format!("scheduled_messages/{id}"), params)
            .await
    }

    pub async fn delete_scheduled_message(&self, id: u64) -> Result<()> {
        let path = format!("scheduled_messages/{id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }

    pub async fn reminders(&self) -> Result<Vec<Reminder>> {
        #[derive(Deserialize)]
        struct Response {
            reminders: Vec<Reminder>,
        }
        let response: Response = self.get("reminders", Params::new()).await?;
        Ok(response.reminders)
    }

    /// Returns the new id. Zulip cannot edit reminders; delete and create again.
    pub async fn create_reminder(
        &self,
        message_id: u64,
        deliver_at: i64,
        note: &str,
    ) -> Result<u64> {
        #[derive(Deserialize)]
        struct Response {
            reminder_id: u64,
        }
        let params = Params::new()
            .raw("message_id", message_id)
            .raw("scheduled_delivery_timestamp", deliver_at)
            .raw("note", note);
        let response: Response = self.post("reminders", params).await?;
        Ok(response.reminder_id)
    }

    pub async fn delete_reminder(&self, id: u64) -> Result<()> {
        let path = format!("reminders/{id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::{ScheduledTo, live};

    fn tomorrow() -> i64 {
        SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64 + 86400
    }

    #[tokio::test]
    async fn live_scheduled_messages() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let find = async |id| {
            let all = alice.scheduled_messages().await.unwrap();
            all.into_iter().find(|m| m.scheduled_message_id == id)
        };
        let general = live::channel(&alice, "general").await;
        let to = Destination::Channel {
            stream_id: general,
            topic: "",
        };
        let at = tomorrow();
        let id = alice.schedule_message(to, "one", at).await.unwrap();
        let stored = find(id).await.unwrap();
        assert_eq!(stored.to, ScheduledTo::Channel(general));
        assert_eq!(stored.topic.as_deref(), Some(""));
        assert_eq!(stored.scheduled_delivery_timestamp, at);

        alice
            .edit_scheduled_message(id, None, Some("two"), Some(at + 60))
            .await
            .unwrap();
        let stored = find(id).await.unwrap();
        assert_eq!(stored.content, "two");
        assert_eq!(stored.scheduled_delivery_timestamp, at + 60);

        let ids = [live::snapshot(&alice).await.user_id];
        let to = Some(Destination::Direct(&ids));
        alice
            .edit_scheduled_message(id, to, None, None)
            .await
            .unwrap();
        assert!(matches!(find(id).await.unwrap().to, ScheduledTo::Direct(_)));

        alice.delete_scheduled_message(id).await.unwrap();
        assert!(find(id).await.is_none());
    }

    #[tokio::test]
    async fn live_reminders() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let find = async |id| {
            let all = alice.reminders().await.unwrap();
            all.into_iter().find(|r| r.reminder_id == id)
        };
        let message = live::snapshot(&alice).await.starred_messages[0];
        let id = alice
            .create_reminder(message, tomorrow(), "call back")
            .await
            .unwrap();
        let stored = find(id).await.unwrap();
        assert_eq!(stored.reminder_target_message_id, message);
        assert!(stored.content.contains("call back"));
        alice.delete_reminder(id).await.unwrap();
        assert!(find(id).await.is_none());
    }
}
