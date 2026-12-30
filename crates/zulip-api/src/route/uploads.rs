use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use futures_util::stream;
use reqwest::{Body, Method, header};
use serde::Deserialize;
use url::Url;

use crate::{
    Client, Error, Result,
    client::{Params, check, decode},
};

pub(super) const TRANSFER_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const CHUNK: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Upload {
    /// Relative to the realm.
    pub url: String,
    pub filename: String,
}

/// An uploaded file owned by the current user, from `GET /attachments`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ServerAttachment {
    pub id: u64,
    pub name: String,
    /// Relative to `/user_uploads/`.
    pub path_id: String,
    /// Size in bytes.
    pub size: u64,
    /// Seconds since 1970 (Zulip 12.0+, feature level 443+).
    pub create_time: i64,
    /// IDs of messages referencing this attachment (Zulip 12.0+, feature level 472+).
    #[serde(default)]
    pub message_ids: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Attachments {
    pub attachments: Vec<ServerAttachment>,
    /// Total upload space used across the organization, in bytes.
    pub upload_space_used: u64,
}

impl Client {
    /// `progress` receives the number of bytes handed to the network so far. A file that is
    /// too large, or over the organization's quota, gives [`Error::Malformed`] with status 413.
    ///
    /// Uses the tus endpoint, because servers limit the older `POST /user_uploads` to 25 MB.
    // ponytail: one request, starts over when interrupted; tus can resume if that matters
    pub async fn upload(
        &self,
        filename: &str,
        data: Vec<u8>,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> Result<Upload> {
        let len = data.len();
        let chunks = (0..len).step_by(CHUNK).map(move |start| {
            let end = len.min(start + CHUNK);
            progress(end as u64);
            Ok::<_, std::io::Error>(data[start..end].to_vec())
        });
        let request = self
            .request(Method::POST, "/api/v1/tus/")?
            .timeout(TRANSFER_TIMEOUT)
            .header("Tus-Resumable", "1.0.0")
            .header("Upload-Length", len)
            .header(
                "Upload-Metadata",
                format!("filename {}", BASE64_STANDARD.encode(filename)),
            )
            .header(header::CONTENT_TYPE, "application/offset+octet-stream")
            .header(header::CONTENT_LENGTH, len)
            .body(Body::wrap_stream(stream::iter(chunks)));
        decode(&check(request.send().await?).await?)
    }

    /// Any file, relative to the realm or absolute: uploads, thumbnails, avatars, previews.
    /// Only the realm's own origin sees our credentials.
    // ponytail: whole file in memory; stream to disk if large videos are saved through this
    pub async fn download(&self, url: &str) -> Result<Vec<u8>> {
        let request = self.request(Method::GET, url)?.timeout(TRANSFER_TIMEOUT);
        check(request.send().await?).await
    }

    /// An address that works without signing in for about a minute, for other programs.
    pub async fn temporary_url(&self, upload_url: &str) -> Result<Url> {
        #[derive(Deserialize)]
        struct Response {
            url: String,
        }
        let path = format!("user_uploads/{}", self.path_id(upload_url)?);
        let response: Response = self.get(&path, Params::new()).await?;
        self.resolve(&response.url)
    }

    /// Whether the server has finished making thumbnails of an uploaded image.
    pub async fn has_thumbnail(&self, upload_url: &str) -> Result<bool> {
        #[derive(Deserialize)]
        struct Response {
            has_thumbnail: bool,
        }
        let path = format!("thumbnail/status/{}", self.path_id(upload_url)?);
        let response: Response = self.get(&path, Params::new()).await?;
        Ok(response.has_thumbnail)
    }

    /// Lists files uploaded by the current user along with organization upload usage.
    pub async fn attachments(&self) -> Result<Attachments> {
        self.get("attachments", Params::new()).await
    }

    /// Permanently deletes an uploaded file owned by the current user.
    pub async fn delete_attachment(&self, attachment_id: u64) -> Result<()> {
        let path = format!("attachments/{attachment_id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }

    /// The part after `/user_uploads/`. Links come from messages, so anything else is refused.
    fn path_id(&self, upload_url: &str) -> Result<String> {
        let url = self.resolve(upload_url)?;
        let path = url.path().strip_prefix("/user_uploads/");
        path.filter(|_| url.origin() == self.realm().origin())
            .map(str::to_owned)
            .ok_or_else(|| Error::InvalidUrl(upload_url.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::live;

    #[test]
    fn path_id_accepts_only_own_uploads() {
        let realm = "https://zulip.example.com".parse().unwrap();
        let client = Client::build(realm, None, None).unwrap();
        for url in [
            "/user_uploads/1/ab/x.png",
            "https://zulip.example.com/user_uploads/1/ab/x.png",
        ] {
            assert_eq!(client.path_id(url).unwrap(), "1/ab/x.png");
        }
        for url in [
            "https://evil.example.com/user_uploads/1/ab/x.png",
            "/user_uploads/../api/v1/users/me",
            "/avatar/1",
        ] {
            assert!(matches!(client.path_id(url), Err(Error::InvalidUrl(_))));
        }
    }

    /// Removes an upload no message uses.
    async fn delete(client: &Client, upload: &Upload) {
        let list = client.attachments().await.unwrap();
        let ours = |a: &&ServerAttachment| upload.url.ends_with(&a.path_id);
        let id = list.attachments.iter().find(ours).unwrap().id;
        client.delete_attachment(id).await.unwrap();
    }

    #[tokio::test]
    async fn live_attachments_list_and_delete() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let payload = b"zooslack attachment test payload".to_vec();
        let upload = alice
            .upload("p618-check.txt", payload.clone(), |_| {})
            .await
            .unwrap();
        let list = alice.attachments().await.unwrap();
        let item = list
            .attachments
            .iter()
            .find(|a| upload.url.ends_with(&a.path_id))
            .expect("uploaded file listed in /attachments");
        assert_eq!(item.name, "p618-check.txt");
        assert_eq!(item.size, payload.len() as u64);
        assert!(list.upload_space_used >= item.size);

        alice.delete_attachment(item.id).await.unwrap();
        // Once deleted, fetching the temporary URL fails on the server.
        assert!(alice.temporary_url(&upload.url).await.is_err());
        let after = alice.attachments().await.unwrap();
        assert!(!after.attachments.iter().any(|a| a.id == item.id));
    }

    #[tokio::test]
    async fn live_upload() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        // not compressible to nothing, and different in every place
        let data: Vec<u8> = (0..5 * 1024 * 1024 / 4u32)
            .flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes())
            .collect();
        let steps = Arc::new(Mutex::new(vec![]));
        let log = steps.clone();
        let upload = alice
            .upload("ảnh [1].bin", data.clone(), move |n| {
                log.lock().unwrap().push(n)
            })
            .await
            .unwrap();
        assert_eq!(upload.filename, "ảnh [1].bin");
        let steps = steps.lock().unwrap().clone();
        assert!(steps.len() > 10 && steps.is_sorted());
        assert_eq!(*steps.last().unwrap(), data.len() as u64);
        assert!(alice.download(&upload.url).await.unwrap() == data);

        // other programs can fetch it without our key
        let public = alice.temporary_url(&upload.url).await.unwrap();
        let anonymous = live::anonymous().unwrap();
        assert!(anonymous.download(public.as_str()).await.unwrap() == data);
        delete(&alice, &upload).await;
    }

    #[tokio::test]
    async fn live_thumbnail() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let png = include_bytes!("../../tests/fixtures/blue.png").to_vec();
        let upload = alice.upload("blue.png", png, |_| {}).await.unwrap();
        for _ in 0..50 {
            if alice.has_thumbnail(&upload.url).await.unwrap() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        assert!(alice.has_thumbnail(&upload.url).await.unwrap());
        let formats = live::snapshot(&alice).await.server_thumbnail_formats;
        let still = formats.iter().find(|f| !f.animated).unwrap();
        let thumbnail = upload
            .url
            .replace("/user_uploads/", "/user_uploads/thumbnail/");
        let url = format!("{thumbnail}/{}", still.name);
        assert!(alice.download(&url).await.unwrap().starts_with(b"RIFF"));
        delete(&alice, &upload).await;
    }
}
