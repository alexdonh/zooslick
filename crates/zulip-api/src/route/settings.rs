//! Account settings endpoints: profile name, picture, custom profile fields, password,
//! time zone, alert words, and server notification / privacy preferences.

use reqwest::{
    Method,
    multipart::{Form, Part},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Client, Result,
    client::{Params, check, decode},
};

/// One entry for `PATCH /users/me/profile_data`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProfileDataUpdate {
    pub id: u64,
    /// String, array of user IDs (for `User` fields), or `null` to clear.
    pub value: Value,
}

impl Client {
    /// Updates a string setting on `PATCH /settings` that Zulip expects bare (not JSON-quoted),
    /// such as `full_name` or `timezone`.
    pub async fn change_raw_setting(&self, name: &'static str, value: &str) -> Result<()> {
        let params = Params::new().raw(name, value);
        self.run(Method::PATCH, "settings", params).await
    }

    pub async fn change_full_name(&self, full_name: &str) -> Result<()> {
        self.change_raw_setting("full_name", full_name).await
    }

    pub async fn change_timezone(&self, timezone: &str) -> Result<()> {
        self.change_raw_setting("timezone", timezone).await
    }

    pub async fn change_password(&self, old_password: &str, new_password: &str) -> Result<()> {
        let params = Params::new()
            .raw("old_password", old_password)
            .raw("new_password", new_password);
        self.run(Method::PATCH, "settings", params).await
    }

    /// Uploads a new profile picture (`POST /users/me/avatar`) and returns its new `avatar_url`.
    pub async fn upload_avatar(&self, filename: &str, data: Vec<u8>) -> Result<String> {
        #[derive(Deserialize)]
        struct Response {
            avatar_url: String,
        }
        let mime = match &data[..] {
            [b'G', b'I', b'F', ..] => "image/gif",
            [0xFF, 0xD8, ..] => "image/jpeg",
            [b'R', b'I', b'F', b'F', ..] => "image/webp",
            _ => "image/png",
        };
        let name = if filename.is_empty() {
            "avatar.png".to_owned()
        } else {
            filename.to_owned()
        };
        let part = Part::bytes(data).file_name(name).mime_str(mime)?;
        let request = self
            .request(Method::POST, "/api/v1/users/me/avatar")?
            .timeout(super::uploads::TRANSFER_TIMEOUT)
            .multipart(Form::new().part("file", part));
        let response: Response = decode(&check(request.send().await?).await?)?;
        Ok(response.avatar_url)
    }

    /// Reverts the user's profile picture to the organization's default (`DELETE /users/me/avatar`).
    pub async fn delete_avatar(&self) -> Result<()> {
        self.run(Method::DELETE, "users/me/avatar", Params::new())
            .await
    }

    /// Updates one or more custom profile fields (`PATCH /users/me/profile_data`).
    pub async fn update_profile_data(&self, updates: &[ProfileDataUpdate]) -> Result<()> {
        let params = Params::new().json("data", updates);
        self.run(Method::PATCH, "users/me/profile_data", params)
            .await
    }

    /// Adds alert words (`POST /users/me/alert_words`) and returns the full updated list.
    pub async fn add_alert_words(&self, words: &[&str]) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Response {
            alert_words: Vec<String>,
        }
        let params = Params::new().json("alert_words", words);
        let response: Response = self.post("users/me/alert_words", params).await?;
        Ok(response.alert_words)
    }

    /// Removes alert words (`DELETE /users/me/alert_words`) and returns the full updated list.
    pub async fn remove_alert_words(&self, words: &[&str]) -> Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Response {
            alert_words: Vec<String>,
        }
        let params = Params::new().json("alert_words", words);
        let body = self
            .call_raw(
                Method::DELETE,
                "users/me/alert_words",
                params,
                crate::client::TIMEOUT,
            )
            .await?;
        let response: Response = decode(&body)?;
        Ok(response.alert_words)
    }
}

#[cfg(test)]
mod tests {
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers};

    use super::*;
    use crate::live;

    #[tokio::test]
    async fn encodes_raw_and_json_settings_endpoints() {
        let server = MockServer::start().await;
        let ok = serde_json::json!({"result": "success", "msg": ""});
        Mock::given(matchers::method("PATCH"))
            .and(matchers::path("/api/v1/settings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;
        Mock::given(matchers::method("PATCH"))
            .and(matchers::path("/api/v1/users/me/profile_data"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;
        Mock::given(matchers::method("POST"))
            .and(matchers::path("/api/v1/users/me/alert_words"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "result": "success",
                "msg": "",
                "alert_words": ["urgent"],
            })))
            .mount(&server)
            .await;
        Mock::given(matchers::method("DELETE"))
            .and(matchers::path("/api/v1/users/me/alert_words"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "result": "success",
                "msg": "",
                "alert_words": [],
            })))
            .mount(&server)
            .await;

        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        client.change_full_name("New Name").await.unwrap();
        client.change_timezone("Asia/Ho_Chi_Minh").await.unwrap();
        client
            .update_profile_data(&[ProfileDataUpdate {
                id: 7,
                value: Value::Null,
            }])
            .await
            .unwrap();
        assert_eq!(
            client.add_alert_words(&["urgent"]).await.unwrap(),
            ["urgent"]
        );
        assert!(
            client
                .remove_alert_words(&["urgent"])
                .await
                .unwrap()
                .is_empty()
        );

        let reqs = server.received_requests().await.unwrap();
        let body = |i: usize| String::from_utf8(reqs[i].body.clone()).unwrap();
        // Raw string params must NOT be JSON-quoted.
        assert_eq!(body(0), "full_name=New+Name");
        assert_eq!(body(1), "timezone=Asia%2FHo_Chi_Minh");
        assert!(body(2).contains("data="));
    }

    #[tokio::test]
    async fn live_account_settings_round_trip() {
        let Some(dave) = live::user("dave").await else {
            return;
        };
        let before = live::snapshot(&dave).await;
        let orig_tz = before.user_settings.timezone.clone();
        let orig_24h = before.user_settings.twenty_four_hour_time.unwrap_or(false);
        let orig_rr = before.user_settings.send_read_receipts;

        // Timezone + time format + privacy bool + alert words + avatar upload/delete
        dave.change_timezone("Asia/Tokyo").await.unwrap();
        dave.change_setting("twenty_four_hour_time", !orig_24h)
            .await
            .unwrap();
        dave.change_setting("send_read_receipts", !orig_rr)
            .await
            .unwrap();
        let words = dave.add_alert_words(&["p619test"]).await.unwrap();
        assert!(words.iter().any(|w| w == "p619test"));

        let png = include_bytes!("../../tests/fixtures/blue.png").to_vec();
        let avatar = dave.upload_avatar("blue.png", png).await.unwrap();
        assert!(avatar.contains("/user_avatars/"), "{avatar}");

        let mid = live::snapshot(&dave).await;
        assert_eq!(mid.user_settings.timezone, "Asia/Tokyo");
        assert_eq!(mid.user_settings.twenty_four_hour_time, Some(!orig_24h));
        assert_eq!(mid.user_settings.send_read_receipts, !orig_rr);
        assert!(mid.alert_words.iter().any(|w| w == "p619test"));

        // Restore everything cleanly.
        dave.delete_avatar().await.unwrap();
        let after_words = dave.remove_alert_words(&["p619test"]).await.unwrap();
        assert!(!after_words.iter().any(|w| w == "p619test"));
        dave.change_timezone(&orig_tz).await.unwrap();
        dave.change_setting("twenty_four_hour_time", orig_24h)
            .await
            .unwrap();
        dave.change_setting("send_read_receipts", orig_rr)
            .await
            .unwrap();
    }
}
