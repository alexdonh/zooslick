//! User group management: create, edit, add/remove members, deactivate.

use reqwest::Method;
use serde::Deserialize;

use crate::{Client, Result, client::Params};

impl Client {
    /// Creates a new named user group (`POST /user_groups/create`) and returns its ID.
    pub async fn create_group(
        &self,
        name: &str,
        description: &str,
        members: &[u64],
    ) -> Result<u64> {
        #[derive(Deserialize)]
        struct Response {
            group_id: u64,
        }
        let params = Params::new()
            .raw("name", name)
            .raw("description", description)
            .json("members", &members);
        let response: Response = self.post("user_groups/create", params).await?;
        Ok(response.group_id)
    }

    /// Updates a user group's name and/or description (`PATCH /user_groups/{id}`).
    pub async fn update_group(
        &self,
        group_id: u64,
        name: Option<&str>,
        description: Option<&str>,
    ) -> Result<()> {
        let params = Params::new()
            .raw_opt("name", name)
            .raw_opt("description", description);
        self.run(Method::PATCH, &format!("user_groups/{group_id}"), params)
            .await
    }

    /// Adds and/or removes direct members of a user group (`POST /user_groups/{id}/members`).
    pub async fn update_group_members(
        &self,
        group_id: u64,
        add: &[u64],
        delete: &[u64],
    ) -> Result<()> {
        let mut params = Params::new();
        if !add.is_empty() {
            params = params.json("add", &add);
        }
        if !delete.is_empty() {
            params = params.json("delete", &delete);
        }
        self.run(
            Method::POST,
            &format!("user_groups/{group_id}/members"),
            params,
        )
        .await
    }

    /// Deactivates a user group (`POST /user_groups/{id}/deactivate`).
    pub async fn deactivate_group(&self, group_id: u64) -> Result<()> {
        self.run(
            Method::POST,
            &format!("user_groups/{group_id}/deactivate"),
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
    async fn group_routes_encode_parameters() {
        let server = MockServer::start().await;
        let ok = serde_json::json!({"result": "success", "msg": ""});
        Mock::given(matchers::method("POST"))
            .and(matchers::path("/api/v1/user_groups/create"))
            .and(matchers::body_string_contains("name=Design"))
            .and(matchers::body_string_contains("description=Product+design"))
            .and(matchers::body_string_contains("members=%5B8%2C9%5D"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "result": "success",
                "msg": "",
                "group_id": 42,
            })))
            .mount(&server)
            .await;
        Mock::given(matchers::method("PATCH"))
            .and(matchers::path("/api/v1/user_groups/42"))
            .and(matchers::body_string_contains("name=Design+Team"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;
        Mock::given(matchers::method("POST"))
            .and(matchers::path("/api/v1/user_groups/42/members"))
            .and(matchers::body_string_contains("add=%5B10%5D"))
            .and(matchers::body_string_contains("delete=%5B9%5D"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;
        Mock::given(matchers::method("POST"))
            .and(matchers::path("/api/v1/user_groups/42/deactivate"))
            .respond_with(ResponseTemplate::new(200).set_body_json(&ok))
            .mount(&server)
            .await;

        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        let id = client
            .create_group("Design", "Product design", &[8, 9])
            .await
            .unwrap();
        assert_eq!(id, 42);
        client
            .update_group(42, Some("Design Team"), Some("Core design"))
            .await
            .unwrap();
        client.update_group_members(42, &[10], &[9]).await.unwrap();
        client.deactivate_group(42).await.unwrap();
    }

    #[tokio::test]
    async fn live_user_groups_lifecycle() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let bob = live::user("bob").await.unwrap();
        let alice_id = live::snapshot(&alice).await.user_id;
        let bob_id = live::snapshot(&bob).await.user_id;
        let unique = format!(
            "p620-api-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis()
        );
        let group_id = alice
            .create_group(&unique, "initial", &[alice_id])
            .await
            .unwrap();

        let renamed = format!("{unique}-v2");
        alice
            .update_group(group_id, Some(&renamed), Some("updated"))
            .await
            .unwrap();
        alice
            .update_group_members(group_id, &[bob_id], &[])
            .await
            .unwrap();

        let snap = live::snapshot(&alice).await;
        let group = snap
            .realm_user_groups
            .iter()
            .find(|g| g.id == group_id)
            .expect("created group in snapshot");
        assert_eq!(group.name, renamed);
        assert_eq!(group.description, "updated");
        assert!(group.members.contains(&bob_id));

        alice
            .update_group_members(group_id, &[], &[bob_id])
            .await
            .unwrap();
        alice.deactivate_group(group_id).await.unwrap();
    }
}
