use reqwest::Method;
use serde::Deserialize;

use crate::{Client, Error, Result, client::Params, model::Draft};

impl Client {
    pub async fn drafts(&self) -> Result<Vec<Draft>> {
        #[derive(Deserialize)]
        struct Response {
            drafts: Vec<Draft>,
        }
        let response: Response = self.get("drafts", Params::new()).await?;
        Ok(response.drafts)
    }

    /// Returns the id of the new draft.
    pub async fn create_draft(&self, draft: &Draft) -> Result<u64> {
        #[derive(Deserialize)]
        struct Response {
            ids: Vec<u64>,
        }
        let params = Params::new().json("drafts", &[draft]);
        let response: Response = self.post("drafts", params).await?;
        response.ids.first().copied().ok_or(Error::Malformed {
            status: 200,
            detail: "no draft id".into(),
        })
    }

    pub async fn edit_draft(&self, id: u64, draft: &Draft) -> Result<()> {
        let params = Params::new().json("draft", draft);
        self.run(Method::PATCH, &format!("drafts/{id}"), params)
            .await
    }

    pub async fn delete_draft(&self, id: u64) -> Result<()> {
        let path = format!("drafts/{id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DraftType, live};

    #[tokio::test]
    async fn live_drafts() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let find = async |id| {
            let drafts = alice.drafts().await.unwrap();
            drafts.into_iter().find(|d| d.id == Some(id))
        };
        let draft = Draft {
            id: None,
            kind: DraftType::None,
            to: vec![],
            topic: "".into(),
            content: "one".into(),
            timestamp: None,
        };
        let id = alice.create_draft(&draft).await.unwrap();
        let mut stored = find(id).await.unwrap();
        assert_eq!((stored.kind, &*stored.content), (DraftType::None, "one"));

        stored.content = "two".into();
        alice.edit_draft(id, &stored).await.unwrap();
        assert_eq!(find(id).await.unwrap().content, "two");

        alice.delete_draft(id).await.unwrap();
        assert!(find(id).await.is_none());
    }
}
