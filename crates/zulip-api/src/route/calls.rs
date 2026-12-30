use serde::Deserialize;

use crate::{Client, Result, client::Params};

#[derive(Deserialize)]
struct CallResponse {
    url: String,
}

impl Client {
    /// Creates a Zoom, Webex, Google Meet or Constructor Groups call via `/api/v1/calls/{provider}/create`.
    pub async fn create_call(&self, provider: &str, is_video_call: Option<bool>) -> Result<String> {
        let mut params = Params::new();
        if let Some(video) = is_video_call {
            params = params.json("is_video_call", &video);
        }
        let response: CallResponse = self
            .post(&format!("calls/{provider}/create"), params)
            .await?;
        Ok(response.url)
    }

    pub async fn create_bigbluebutton_call(
        &self,
        meeting_name: &str,
        voice_only: bool,
    ) -> Result<String> {
        let params = Params::new()
            .raw("meeting_name", meeting_name)
            .json("voice_only", &voice_only);
        let response: CallResponse = self.get("calls/bigbluebutton/create", params).await?;
        Ok(self.resolve(&response.url)?.to_string())
    }

    pub async fn create_nextcloud_talk_call(&self, room_name: &str) -> Result<String> {
        let params = Params::new().raw("room_name", room_name);
        let response: CallResponse = self.post("calls/nextcloud_talk/create", params).await?;
        Ok(response.url)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{method, path},
    };

    use super::*;

    #[tokio::test]
    async fn calls_provider_endpoints() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/calls/zoom/create"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"url": "https://zoom.us/j/123"})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v1/calls/bigbluebutton/create"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"url": "/calls/bigbluebutton/join?bigbluebutton=tok"})),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/v1/calls/nextcloud_talk/create"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"url": "https://nc.example/index.php/call/abc"})),
            )
            .mount(&server)
            .await;
        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        assert_eq!(
            client.create_call("zoom", Some(true)).await.unwrap(),
            "https://zoom.us/j/123"
        );
        let bbb = client
            .create_bigbluebutton_call("Standup", false)
            .await
            .unwrap();
        assert_eq!(
            bbb,
            format!(
                "{}/calls/bigbluebutton/join?bigbluebutton=tok",
                server.uri()
            )
        );
        assert_eq!(
            client.create_nextcloud_talk_call("Standup").await.unwrap(),
            "https://nc.example/index.php/call/abc"
        );
    }
}
