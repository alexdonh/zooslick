use serde::Deserialize;

use crate::{Client, Result, client::Params};

/// The key that the server encrypts notifications for the device with.
#[derive(Clone, PartialEq, Eq)]
pub struct PushKeyFields {
    pub push_key_id: u32,
    /// In Base64. A secret.
    pub push_key: String,
}

/// Where notifications go to, readable for the relay only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushTokenFields {
    /// `apns` or `fcm`.
    pub token_kind: &'static str,
    pub token_id: String,
    pub bouncer_public_key: String,
    pub encrypted_push_registration: String,
}

impl Client {
    /// Makes a device for this app, to register for notifications. Returns its id.
    pub async fn register_client_device(&self) -> Result<u64> {
        #[derive(Deserialize)]
        struct Response {
            device_id: u64,
        }
        let response: Response = self.post("register_client_device", Params::new()).await?;
        Ok(response.device_id)
    }

    /// Ends the notifications of a device.
    pub async fn remove_client_device(&self, device_id: u64) -> Result<()> {
        let params = Params::new().json("device_id", &device_id);
        self.run(reqwest::Method::POST, "remove_client_device", params)
            .await
    }

    /// Has a notification sent to a device, to see whether they arrive.
    pub async fn send_test_push(&self, device_id: u64) -> Result<()> {
        let params = Params::new().json("device_id", &device_id);
        let path = "mobile_push/e2ee/test_notification";
        self.run(reqwest::Method::POST, path, params).await
    }

    /// The first time with both the key and the token, later with what changed. The answer
    /// only means that the server will try; the outcome comes with an event of the device.
    pub async fn register_push(
        &self,
        device_id: u64,
        key: Option<PushKeyFields>,
        token: Option<PushTokenFields>,
    ) -> Result<()> {
        let mut params = Params::new().json("device_id", &device_id);
        if let Some(key) = key {
            params = params
                .json("push_key_id", &key.push_key_id)
                .raw("push_key", key.push_key);
        }
        if let Some(token) = token {
            params = params
                .raw("token_kind", token.token_kind)
                .raw("token_id", token.token_id)
                .raw("bouncer_public_key", token.bouncer_public_key)
                .raw(
                    "encrypted_push_registration",
                    token.encrypted_push_registration,
                );
        }
        self.run(reqwest::Method::POST, "mobile_push/register", params)
            .await
    }
}

#[cfg(test)]
mod tests {
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_string, path},
    };

    use super::*;
    use crate::{Error, live};

    #[tokio::test]
    async fn sends_only_what_is_given() {
        let server = MockServer::start().await;
        let ok = ResponseTemplate::new(200).set_body_json(serde_json::json!({}));
        for body in [
            "device_id=2&push_key_id=4294967295&push_key=MQ%3D%3D",
            "device_id=2&token_kind=fcm&token_id=AAE%3D&bouncer_public_key=pk\
             &encrypted_push_registration=sealed",
        ] {
            Mock::given(path("/api/v1/mobile_push/register"))
                .and(body_string(body))
                .respond_with(ok.clone())
                .expect(1)
                .mount(&server)
                .await;
        }
        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        let key = PushKeyFields {
            push_key_id: u32::MAX,
            push_key: "MQ==".into(),
        };
        let token = PushTokenFields {
            token_kind: "fcm",
            token_id: "AAE=".into(),
            bouncer_public_key: "pk".into(),
            encrypted_push_registration: "sealed".into(),
        };
        client.register_push(2, Some(key), None).await.unwrap();
        client.register_push(2, None, Some(token)).await.unwrap();
    }

    #[tokio::test]
    async fn live_device() {
        let Some(client) = live::user("erin").await else {
            return;
        };
        let id = client.register_client_device().await.unwrap();
        assert!(live::snapshot(&client).await.devices.contains_key(&id));
        // wrong on purpose, so that it fails with and without a push service
        let key = PushKeyFields {
            push_key_id: 1,
            push_key: "?".into(),
        };
        let refused = client.register_push(id, Some(key), None).await;
        assert!(matches!(refused, Err(Error::Api { .. })), "{refused:?}");
        client.remove_client_device(id).await.unwrap();
        assert!(!live::snapshot(&client).await.devices.contains_key(&id));
    }
}
