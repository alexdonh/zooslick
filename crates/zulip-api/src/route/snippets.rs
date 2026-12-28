use reqwest::Method;
use serde::Deserialize;

use crate::{Client, Result, client::Params, model::SavedSnippet};

impl Client {
    pub async fn saved_snippets(&self) -> Result<Vec<SavedSnippet>> {
        #[derive(Deserialize)]
        struct Response {
            saved_snippets: Vec<SavedSnippet>,
        }
        let response: Response = self.get("saved_snippets", Params::new()).await?;
        Ok(response.saved_snippets)
    }

    /// Returns the new id.
    pub async fn create_saved_snippet(&self, title: &str, content: &str) -> Result<u64> {
        #[derive(Deserialize)]
        struct Response {
            saved_snippet_id: u64,
        }
        let params = Params::new().raw("title", title).raw("content", content);
        let response: Response = self.post("saved_snippets", params).await?;
        Ok(response.saved_snippet_id)
    }

    pub async fn edit_saved_snippet(&self, id: u64, title: &str, content: &str) -> Result<()> {
        let params = Params::new().raw("title", title).raw("content", content);
        self.run(Method::PATCH, &format!("saved_snippets/{id}"), params)
            .await
    }

    pub async fn delete_saved_snippet(&self, id: u64) -> Result<()> {
        let path = format!("saved_snippets/{id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }
}

#[cfg(test)]
mod tests {
    use crate::live;

    #[tokio::test]
    async fn live_saved_snippets() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let find = async |id| {
            let all = alice.saved_snippets().await.unwrap();
            all.into_iter().find(|s| s.id == id)
        };
        let id = alice.create_saved_snippet("Hi", "one").await.unwrap();
        assert_eq!(find(id).await.unwrap().content, "one");
        alice.edit_saved_snippet(id, "Hello", "two").await.unwrap();
        let stored = find(id).await.unwrap();
        assert_eq!((&*stored.title, &*stored.content), ("Hello", "two"));
        alice.delete_saved_snippet(id).await.unwrap();
        assert!(find(id).await.is_none());
    }
}
