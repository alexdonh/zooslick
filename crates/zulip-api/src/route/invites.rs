//! Organization invitations: email invites, reusable invite links, listing, and revoking.

use reqwest::Method;
use serde::Deserialize;

use crate::{Client, Result, Role, client::Params};

/// An active email or reusable link invitation returned by `GET /invites`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Invitation {
    pub id: u64,
    pub invited_by_user_id: u64,
    /// Unix seconds when sent/created.
    pub invited: i64,
    /// Unix seconds when it expires, or `None` if it never expires.
    pub expiry_date: Option<i64>,
    pub invited_as: Role,
    pub is_multiuse: bool,
    /// Present for email invitations (`is_multiuse == false`).
    pub email: Option<String>,
    /// Present for reusable invite links (`is_multiuse == true`).
    pub link_url: Option<String>,
}

/// Parameters for `POST /invites`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteRequest {
    /// Comma- or newline-separated email addresses.
    pub invitee_emails: String,
    pub stream_ids: Vec<u64>,
    pub invite_as: Role,
    /// `None`: server default; `Some(None)`: never expires; `Some(Some(m))`: expires after `m` minutes.
    pub invite_expires_in_minutes: Option<Option<u64>>,
    pub include_realm_default_subscriptions: bool,
}

/// Parameters for `POST /invites/multiuse`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiuseInviteRequest {
    pub stream_ids: Vec<u64>,
    pub invite_as: Role,
    /// `None`: server default; `Some(None)`: never expires; `Some(Some(m))`: expires after `m` minutes.
    pub invite_expires_in_minutes: Option<Option<u64>>,
    pub include_realm_default_subscriptions: bool,
}

impl Client {
    /// Lists invitations controllable by the current user (`GET /invites`).
    pub async fn invites(&self) -> Result<Vec<Invitation>> {
        #[derive(Deserialize)]
        struct Response {
            invites: Vec<Invitation>,
        }
        let response: Response = self.get("invites", Params::new()).await?;
        Ok(response.invites)
    }

    /// Sends email invitations (`POST /invites`).
    pub async fn invite_by_email(&self, request: &InviteRequest) -> Result<()> {
        let mut params = Params::new()
            .raw("invitee_emails", &request.invitee_emails)
            .json("stream_ids", &request.stream_ids)
            .json("invite_as", &request.invite_as)
            .json(
                "include_realm_default_subscriptions",
                &request.include_realm_default_subscriptions,
            );
        if let Some(minutes) = request.invite_expires_in_minutes {
            params = params.json("invite_expires_in_minutes", &minutes);
        }
        self.run(Method::POST, "invites", params).await
    }

    /// Creates a reusable invitation link (`POST /invites/multiuse`).
    pub async fn create_invite_link(&self, request: &MultiuseInviteRequest) -> Result<String> {
        #[derive(Deserialize)]
        struct Response {
            invite_link: String,
        }
        let mut params = Params::new()
            .json("stream_ids", &request.stream_ids)
            .json("invite_as", &request.invite_as)
            .json(
                "include_realm_default_subscriptions",
                &request.include_realm_default_subscriptions,
            );
        if let Some(minutes) = request.invite_expires_in_minutes {
            params = params.json("invite_expires_in_minutes", &minutes);
        }
        let response: Response = self.post("invites/multiuse", params).await?;
        Ok(response.invite_link)
    }

    /// Revokes an email invitation (`DELETE /invites/{id}`).
    pub async fn revoke_invite(&self, id: u64) -> Result<()> {
        self.run(Method::DELETE, &format!("invites/{id}"), Params::new())
            .await
    }

    /// Revokes a reusable invitation link (`DELETE /invites/multiuse/{id}`).
    pub async fn revoke_invite_link(&self, id: u64) -> Result<()> {
        self.run(
            Method::DELETE,
            &format!("invites/multiuse/{id}"),
            Params::new(),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers};

    use super::*;
    use crate::live;

    #[tokio::test]
    async fn invites_encode_and_parse_correctly() {
        let server = MockServer::start().await;
        let ok = serde_json::json!({"result": "success", "msg": ""});
        Mock::given(matchers::method("POST"))
            .and(matchers::path("/api/v1/invites"))
            .and(matchers::body_string_contains(
                "invitee_emails=new%40example.com",
            ))
            .and(matchers::body_string_contains("invite_as=400"))
            .and(matchers::body_string_contains("stream_ids=%5B%5D"))
            .and(matchers::body_string_contains(
                "include_realm_default_subscriptions=true",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;
        Mock::given(matchers::method("POST"))
            .and(matchers::path("/api/v1/invites/multiuse"))
            .and(matchers::body_string_contains(
                "invite_expires_in_minutes=null",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "result": "success",
                "msg": "",
                "invite_link": "https://chat.example.com/join/abc123/",
            })))
            .mount(&server)
            .await;
        Mock::given(matchers::method("GET"))
            .and(matchers::path("/api/v1/invites"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "result": "success",
                "msg": "",
                "invites": [
                    {
                        "id": 10,
                        "invited_by_user_id": 8,
                        "invited": 1700000000,
                        "expiry_date": 1700864000,
                        "invited_as": 400,
                        "is_multiuse": false,
                        "email": "new@example.com"
                    },
                    {
                        "id": 11,
                        "invited_by_user_id": 8,
                        "invited": 1700000010,
                        "expiry_date": null,
                        "invited_as": 600,
                        "is_multiuse": true,
                        "link_url": "https://chat.example.com/join/abc123/"
                    }
                ]
            })))
            .mount(&server)
            .await;
        Mock::given(matchers::method("DELETE"))
            .and(matchers::path("/api/v1/invites/10"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;
        Mock::given(matchers::method("DELETE"))
            .and(matchers::path("/api/v1/invites/multiuse/11"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;

        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        client
            .invite_by_email(&InviteRequest {
                invitee_emails: "new@example.com".into(),
                stream_ids: vec![],
                invite_as: Role::Member,
                invite_expires_in_minutes: Some(Some(1440)),
                include_realm_default_subscriptions: true,
            })
            .await
            .unwrap();
        let link = client
            .create_invite_link(&MultiuseInviteRequest {
                stream_ids: vec![],
                invite_as: Role::Guest,
                invite_expires_in_minutes: Some(None),
                include_realm_default_subscriptions: true,
            })
            .await
            .unwrap();
        assert_eq!(link, "https://chat.example.com/join/abc123/");
        let list = client.invites().await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].email.as_deref(), Some("new@example.com"));
        assert!(!list[0].is_multiuse);
        assert_eq!(list[1].invited_as, Role::Guest);
        assert!(list[1].is_multiuse);
        assert_eq!(
            list[1].link_url.as_deref(),
            Some("https://chat.example.com/join/abc123/")
        );
        client.revoke_invite(10).await.unwrap();
        client.revoke_invite_link(11).await.unwrap();
    }

    #[tokio::test]
    async fn live_invites_and_multiuse_link_reaches_registration() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let link = alice
            .create_invite_link(&MultiuseInviteRequest {
                stream_ids: vec![],
                invite_as: Role::Member,
                invite_expires_in_minutes: Some(Some(60)),
                include_realm_default_subscriptions: true,
            })
            .await
            .unwrap();
        assert!(link.contains("/join/"), "unexpected link: {link}");

        let list = alice.invites().await.unwrap();
        let created = list
            .iter()
            .find(|inv| inv.is_multiuse && inv.link_url.as_deref() == Some(link.as_str()))
            .expect("multiuse invite listed");

        // Verify an unauthenticated visitor can open the invitation link on the dev server.
        let visitor = Client::new(alice.realm().clone(), None).unwrap();
        let page = visitor.download(&link).await.unwrap();
        let html = String::from_utf8_lossy(&page);
        assert!(
            html.contains("register") || html.contains("Sign up") || html.contains("email"),
            "invite page did not render registration form"
        );

        alice.revoke_invite_link(created.id).await.unwrap();
        let after = alice.invites().await.unwrap();
        assert!(
            !after
                .iter()
                .any(|inv| inv.id == created.id && inv.is_multiuse)
        );
    }
}
