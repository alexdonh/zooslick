use std::time::Duration;

use reqwest::Method;
use serde::Deserialize;
use serde_json::Value;

use crate::{Client, Error, Event, Result, client::Params};

impl Client {
    /// Events after `last_event_id`. Waits for some if `block`, else may return none. `timeout` must be longer than the
    /// server's heartbeat, about a minute.
    pub async fn events(
        &self,
        queue_id: &str,
        last_event_id: i64,
        block: bool,
        timeout: Duration,
    ) -> Result<Vec<Event>> {
        #[derive(Deserialize)]
        struct Response {
            events: Vec<Value>,
        }
        let params = Params::new()
            .raw("queue_id", queue_id)
            .raw("last_event_id", last_event_id)
            .raw("dont_block", !block);
        let response: Response = self.call(Method::GET, "events", params, timeout).await?;
        let events = response.events.into_iter().map(Event::from_json);
        events
            .collect::<serde_json::Result<_>>()
            .map_err(|e| Error::Malformed {
                status: 200,
                detail: format!("event: {e}"),
            })
    }

    pub async fn delete_queue(&self, queue_id: &str) -> Result<()> {
        let params = Params::new().raw("queue_id", queue_id);
        self.run(Method::DELETE, "events", params).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EventData, client::TIMEOUT, live};

    #[tokio::test]
    async fn live_queue() {
        let Some(client) = live::user("alice").await else {
            return;
        };
        let queue = client.register().await.unwrap().queue_id;
        let params = Params::new().json("alert_words", &["zooslick-test"]);
        for method in [Method::POST, Method::DELETE] {
            let params = params.clone();
            client
                .run(method, "users/me/alert_words", params)
                .await
                .unwrap();
        }
        let events = client.events(&queue, -1, true, TIMEOUT).await.unwrap();
        let is_words = |e: &Event| matches!(e.data, EventData::AlertWords { .. });
        assert!(events.iter().any(is_words), "{events:?}");

        client.delete_queue(&queue).await.unwrap();
        let gone = client.events(&queue, -1, true, TIMEOUT).await;
        assert!(matches!(gone, Err(Error::Api { code, .. }) if code == "BAD_EVENT_QUEUE_ID"));
    }
}
