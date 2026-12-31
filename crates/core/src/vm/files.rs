//! Files shared in a channel or thread (`has:attachment`, `has:image`) and the user's own
//! uploaded files (`/attachments`).

use std::{cmp::Reverse, collections::HashSet};

use url::Url;
use zooslick_api::{Anchor, Message, Narrow, Range, Recipient};

use super::{TimelineTarget, absolute, person, threads::split_name};
use crate::{
    Core, Error, Result,
    content::{Block, Image, Inline, parse, plain_text},
    store::Store,
};

const PAGE: u32 = 30;

/// Which shared items to fetch for a conversation's Files tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum FileFilter {
    /// Messages matching `has:attachment`.
    Attachments,
    /// Messages matching `has:image`.
    Images,
}

/// One file or image shared inside a channel, thread, or direct message.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SharedFile {
    pub name: String,
    /// Full address of the file or image.
    pub url: String,
    /// Thumbnail address when the server rendered an image preview.
    pub preview_url: Option<String>,
    pub is_image: bool,
    pub message_id: u64,
    pub sender_name: String,
    pub timestamp: i64,
    /// Where the message lives.
    pub target: TimelineTarget,
    /// Topic display name when the message is in a named thread.
    pub topic: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FilePage {
    pub files: Vec<SharedFile>,
    /// Pass as `before` to load older files.
    pub next: Option<u64>,
}

/// All files uploaded by the current user, from `GET /attachments`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MyFiles {
    /// Newest first.
    pub files: Vec<MyFile>,
    /// Sum of the user's own uploaded files, in bytes.
    pub own_space_used: u64,
    /// Total upload space used across the organization, in bytes.
    pub org_space_used: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct MyFile {
    pub id: u64,
    pub name: String,
    /// Full URL (`{realm}/user_uploads/{path_id}`).
    pub url: String,
    /// Relative `/user_uploads/{path_id}` path for cache eviction.
    pub upload_path: String,
    /// Thumbnail address when the file is an image.
    pub preview_url: Option<String>,
    pub size: u64,
    /// Seconds since 1970.
    pub created_at: i64,
    /// Message IDs referencing this file (empty when unused).
    pub message_ids: Vec<u64>,
}

/// Formats a byte count for display (`512 B`, `12.4 KB`, `3.2 MB`, `1.1 GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

impl Core {
    /// Files or images shared in a channel (including all its threads), a thread, or a DM.
    pub async fn conversation_files(
        &self,
        account_id: i64,
        target: TimelineTarget,
        filter: FileFilter,
        before: Option<u64>,
    ) -> Result<FilePage> {
        let client = self.client(account_id)?;
        let self_id = self.session.user_id(account_id)?;
        let narrow = conversation_narrow(&target, self_id, filter);
        let range = Range {
            anchor: before.map_or(Anchor::Newest, Anchor::Id),
            include_anchor: before.is_none(),
            num_before: PAGE,
            num_after: 0,
        };
        let page = self
            .run(async move { Ok(client.messages(&narrow, &range).await?) })
            .await?;
        let next = page
            .messages
            .first()
            .map(|m| m.id)
            .filter(|_| !page.found_oldest);
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let mut files = vec![];
            // Newest message first.
            for message in page.messages.iter().rev() {
                files.extend(extract_message_files(store, live.realm(), message, filter));
            }
            Ok(FilePage { files, next })
        })?
    }

    /// Files uploaded by the current user (`GET /attachments`).
    pub async fn my_files(&self, account_id: i64) -> Result<MyFiles> {
        let client = self.client(account_id)?;
        let realm = client.realm().clone();
        let data = self
            .run(async move { Ok(client.attachments().await?) })
            .await?;
        let own_space_used = data.attachments.iter().map(|a| a.size).sum();
        let mut files: Vec<_> = data
            .attachments
            .into_iter()
            .map(|a| {
                let upload_path = format!("/user_uploads/{}", a.path_id);
                MyFile {
                    id: a.id,
                    name: a.name,
                    preview_url: is_thumbnailed(&upload_path)
                        .then(|| absolute(&realm, &thumbnail(&upload_path))),
                    url: absolute(&realm, &upload_path),
                    upload_path,
                    size: a.size,
                    created_at: a.create_time,
                    message_ids: a.message_ids,
                }
            })
            .collect();
        files.sort_by_key(|f| Reverse((f.created_at, f.id)));
        Ok(MyFiles {
            files,
            own_space_used,
            org_space_used: data.upload_space_used,
        })
    }

    /// Permanently deletes an uploaded file owned by the current user (`DELETE /attachments/{id}`).
    pub async fn delete_file(
        &self,
        account_id: i64,
        attachment_id: u64,
        url: Option<String>,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let images = self.images.clone();
        self.run(async move {
            client.delete_attachment(attachment_id).await?;
            if let (Some(images), Some(url)) = (images, url) {
                images.remove(account_id, &url);
                images.remove(account_id, &thumbnail(&url));
                if let Ok(parsed) = Url::parse(&url) {
                    images.remove(account_id, parsed.path());
                }
            }
            Ok(())
        })
        .await
    }
}

fn conversation_narrow(target: &TimelineTarget, self_id: u64, filter: FileFilter) -> Narrow {
    let base = match target {
        // Channel Files tab includes files across the channel's main messages and all threads.
        TimelineTarget::Topic { channel_id, topic } if topic.is_empty() => {
            Narrow::default().channel(*channel_id)
        }
        TimelineTarget::NewThread { channel_id, .. } => Narrow::default().channel(*channel_id),
        _ => target.narrow(self_id),
    };
    let has = match filter {
        FileFilter::Attachments => "attachment",
        FileFilter::Images => "image",
    };
    base.term("has", has)
}

fn message_target(message: &Message, self_id: u64) -> Option<(TimelineTarget, Option<String>)> {
    match (&message.display_recipient, message.stream_id) {
        (Recipient::Users(users), _) => {
            let mut user_ids: Vec<_> = users
                .iter()
                .map(|u| u.id)
                .filter(|id| *id != self_id)
                .collect();
            user_ids.sort_unstable();
            Some((TimelineTarget::Dm { user_ids }, None))
        }
        (_, Some(channel_id)) => {
            let topic = message.subject.clone();
            let display = (!topic.is_empty()).then(|| split_name(&topic).0.to_owned());
            Some((TimelineTarget::Topic { channel_id, topic }, display))
        }
        _ => None,
    }
}

fn is_realm_upload(url: &str, realm: &Url) -> bool {
    Url::parse(url)
        .ok()
        .is_some_and(|u| u.origin() == realm.origin() && u.path().starts_with("/user_uploads/"))
}

/// By name, because the server does not list the type. It makes thumbnails of these kinds.
pub(crate) fn is_thumbnailed(upload: &str) -> bool {
    let kinds = [
        "avif", "gif", "heic", "jpeg", "jpg", "png", "tif", "tiff", "webp",
    ];
    let kind = upload.rsplit_once('.').map_or("", |(_, kind)| kind);
    kinds.iter().any(|k| k.eq_ignore_ascii_case(kind))
}

/// The server answers with the closest size when it does not make this one.
fn thumbnail(upload: &str) -> String {
    let path = upload.replacen("/user_uploads/", "/user_uploads/thumbnail/", 1);
    path + "/840x560.webp"
}

fn filename_from_url(url: &str) -> String {
    let path = Url::parse(url)
        .ok()
        .map(|u| u.path().to_owned())
        .unwrap_or_else(|| url.to_owned());
    let raw = path.rsplit('/').next().unwrap_or("file");
    percent_decode(raw)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "file".into())
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = char::from(bytes[i + 1]).to_digit(16);
            let lo = char::from(bytes[i + 2]).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

struct FoundItem {
    name: String,
    url: String,
    preview_url: Option<String>,
    is_image: bool,
}

fn extract_message_files(
    store: &Store,
    realm: &Url,
    message: &Message,
    filter: FileFilter,
) -> Vec<SharedFile> {
    let Some((target, topic)) = message_target(message, store.user_id) else {
        return vec![];
    };
    let (sender_name, _) = person(
        store,
        realm,
        message.sender_id,
        &message.sender_full_name,
        message.avatar_url.as_deref(),
    );
    let blocks = parse(&message.content, realm);
    let mut items = vec![];
    let mut seen = HashSet::new();
    collect_blocks(&blocks, realm, filter, &mut seen, &mut items);
    items
        .into_iter()
        .map(|item| SharedFile {
            name: item.name,
            url: item.url,
            preview_url: item.preview_url,
            is_image: item.is_image,
            message_id: message.id,
            sender_name: sender_name.clone(),
            timestamp: message.timestamp,
            target: target.clone(),
            topic: topic.clone(),
        })
        .collect()
}

fn collect_image(
    image: &Image,
    realm: &Url,
    filter: FileFilter,
    seen: &mut HashSet<String>,
    out: &mut Vec<FoundItem>,
) {
    let full = image.full_url().to_owned();
    if filter == FileFilter::Attachments && !is_realm_upload(&full, realm) {
        return;
    }
    if !seen.insert(full.clone()) {
        return;
    }
    let name = image
        .alt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| filename_from_url(&full));
    out.push(FoundItem {
        name,
        url: full,
        preview_url: Some(image.url.clone()),
        is_image: true,
    });
}

fn collect_blocks(
    blocks: &[Block],
    realm: &Url,
    filter: FileFilter,
    seen: &mut HashSet<String>,
    out: &mut Vec<FoundItem>,
) {
    // Visit image previews first so an uploaded image keeps its thumbnail instead of becoming a
    // plain link when the message also contains an `<a href="/user_uploads/...">` anchor.
    for block in blocks {
        if let Block::Images(images) = block {
            for image in images {
                collect_image(image, realm, filter, seen, out);
            }
        }
    }
    for block in blocks {
        match block {
            Block::Paragraph(inlines)
            | Block::Heading {
                content: inlines, ..
            } => {
                collect_inlines(inlines, realm, filter, seen, out);
            }
            Block::ListBlock { items, .. } => {
                for item in items {
                    collect_blocks(item, realm, filter, seen, out);
                }
            }
            Block::Quote(inner) => collect_blocks(inner, realm, filter, seen, out),
            Block::Spoiler { header, body } => {
                collect_blocks(header, realm, filter, seen, out);
                collect_blocks(body, realm, filter, seen, out);
            }
            Block::Table(rows) => {
                for row in rows {
                    for cell in &row.cells {
                        collect_inlines(&cell.content, realm, filter, seen, out);
                    }
                }
            }
            Block::Video { url } => {
                if filter == FileFilter::Attachments
                    && is_realm_upload(url, realm)
                    && seen.insert(url.clone())
                {
                    out.push(FoundItem {
                        name: filename_from_url(url),
                        url: url.clone(),
                        preview_url: None,
                        is_image: false,
                    });
                }
            }
            Block::Images(_)
            | Block::VideoLink { .. }
            | Block::LinkPreview { .. }
            | Block::CodeBlock { .. }
            | Block::Rule
            | Block::MathBlock(_)
            | Block::UnknownBlock(_) => {}
        }
    }
}

fn collect_inlines(
    inlines: &[Inline],
    realm: &Url,
    filter: FileFilter,
    seen: &mut HashSet<String>,
    out: &mut Vec<FoundItem>,
) {
    for inline in inlines {
        match inline {
            Inline::InlineImage(image) => collect_image(image, realm, filter, seen, out),
            Inline::Link { url, content } => {
                if filter == FileFilter::Attachments
                    && is_realm_upload(url, realm)
                    && seen.insert(url.clone())
                {
                    let label = plain_text(&[Block::Paragraph(content.clone())]);
                    let label = label.trim();
                    let name = if label.is_empty() {
                        filename_from_url(url)
                    } else {
                        label.to_owned()
                    };
                    out.push(FoundItem {
                        name,
                        url: url.clone(),
                        preview_url: None,
                        is_image: false,
                    });
                }
                collect_inlines(content, realm, filter, seen, out);
            }
            Inline::Bold(inner)
            | Inline::Italic(inner)
            | Inline::Strike(inner)
            | Inline::Code(inner) => collect_inlines(inner, realm, filter, seen, out),
            Inline::Text { .. }
            | Inline::LineBreak
            | Inline::UserMention { .. }
            | Inline::GroupMention { .. }
            | Inline::WildcardMention { .. }
            | Inline::UnicodeEmoji { .. }
            | Inline::CustomEmoji { .. }
            | Inline::Time { .. }
            | Inline::Math(_)
            | Inline::UnknownInline(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::store::tests::snapshot;

    fn realm() -> Url {
        "https://zulip.example/".parse().unwrap()
    }

    fn msg(id: u64, html: &str, topic: &str) -> Message {
        serde_json::from_value(json!({
            "id": id,
            "type": "stream",
            "sender_id": 9,
            "sender_full_name": "Bob",
            "avatar_url": null,
            "content": html,
            "timestamp": 1_700_000_000,
            "stream_id": 3,
            "subject": topic,
            "display_recipient": "general",
            "reactions": [],
            "submessages": [],
        }))
        .unwrap()
    }

    #[test]
    fn formats_byte_sizes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn finds_thumbnails_of_uploads() {
        assert!(is_thumbnailed("/user_uploads/2/ab/photo.JPG"));
        assert!(!is_thumbnailed("/user_uploads/2/ab/notes.txt"));
        assert!(!is_thumbnailed("/user_uploads/2/ab/png"));
        assert_eq!(
            thumbnail("https://zulip.example/user_uploads/2/ab/photo.png"),
            "https://zulip.example/user_uploads/thumbnail/2/ab/photo.png/840x560.webp"
        );
    }

    #[test]
    fn extracts_uploads_and_images_without_duplicates() {
        let store = Store::new(snapshot());
        let html = r#"
            <p>See <a href="/user_uploads/2/ab/report%20Q4.pdf">Q4 report.pdf</a>
               and <a href="https://example.com/external.pdf">external</a>
               and <a href="/user_uploads/2/cd/photo.png">photo.png</a></p>
            <div class="message_inline_image">
                <a href="/user_uploads/2/cd/photo.png" title="photo.png">
                    <img src="/user_uploads/thumbnail/2/cd/photo.png/840x560.webp">
                </a>
            </div>
            <div class="message_inline_image">
                <a href="https://media.giphy.com/cat.gif" title="cat">
                    <img src="https://media.giphy.com/cat.gif">
                </a>
            </div>
        "#;
        let message = msg(42, html, "✔ design");

        // Attachments filter includes uploaded PDF and uploaded image (deduped), skips external links/GIFs.
        let attachments =
            extract_message_files(&store, &realm(), &message, FileFilter::Attachments);
        assert_eq!(attachments.len(), 2);
        assert_eq!(attachments[0].name, "photo.png");
        assert!(attachments[0].is_image);
        assert_eq!(
            attachments[0].url,
            "https://zulip.example/user_uploads/2/cd/photo.png"
        );
        assert!(attachments[0].preview_url.is_some());
        assert_eq!(attachments[0].topic.as_deref(), Some("design"));

        assert_eq!(attachments[1].name, "Q4 report.pdf");
        assert!(!attachments[1].is_image);
        assert_eq!(
            attachments[1].url,
            "https://zulip.example/user_uploads/2/ab/report%20Q4.pdf"
        );

        // Images filter includes both uploaded and external images, skips PDFs.
        let images = extract_message_files(&store, &realm(), &message, FileFilter::Images);
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].name, "photo.png");
        assert_eq!(images[1].name, "cat.gif");
        assert!(images.iter().all(|f| f.is_image));
    }

    #[test]
    fn builds_expected_narrows() {
        let ch = TimelineTarget::Topic {
            channel_id: 3,
            topic: String::new(),
        };
        assert_eq!(
            serde_json::to_value(conversation_narrow(&ch, 8, FileFilter::Attachments)).unwrap(),
            json!([
                {"operator": "channel", "operand": 3},
                {"operator": "has", "operand": "attachment"},
            ])
        );
        let thread = TimelineTarget::Topic {
            channel_id: 3,
            topic: "specs".into(),
        };
        assert_eq!(
            serde_json::to_value(conversation_narrow(&thread, 8, FileFilter::Images)).unwrap(),
            json!([
                {"operator": "channel", "operand": 3},
                {"operator": "topic", "operand": "specs"},
                {"operator": "has", "operand": "image"},
            ])
        );
    }

    #[test]
    fn live_conversation_files_and_my_files_delete() {
        use futures_executor::block_on;
        use zooslick_api::{Destination, NewMessage};

        use crate::tests::{core_with, live_account};

        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core = core_with(Default::default());
        let alice = live_account(&core, "alice");
        core.connect(alice).unwrap();
        let start = std::time::Instant::now();
        while core.me(alice).is_err() {
            assert!(start.elapsed().as_secs() < 20, "never connected");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let client = core.session.client(alice).unwrap().unwrap();
        let topic = format!(
            "files-{}",
            std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
        );
        let upload = block_on(core.run({
            let client = client.clone();
            async move {
                Ok(client
                    .upload("notes.txt", b"hello files".to_vec(), |_| {})
                    .await?)
            }
        }))
        .unwrap();
        let msg_id = block_on(core.run({
            let client = client.clone();
            let topic = topic.clone();
            let content = format!("[notes.txt]({})", upload.url);
            async move {
                let msg = NewMessage {
                    to: Destination::Channel {
                        stream_id: 2,
                        topic: &topic,
                    },
                    content: &content,
                    queue_id: "",
                    local_id: "",
                    idempotency_key: "",
                };
                Ok(client.send_message(msg).await?.id)
            }
        }))
        .unwrap();

        // Thread Files tab (`has:attachment`) lists the uploaded file.
        let target = TimelineTarget::Topic {
            channel_id: 2,
            topic: topic.clone(),
        };
        let page = block_on(core.conversation_files(alice, target, FileFilter::Attachments, None))
            .unwrap();
        assert!(
            page.files
                .iter()
                .any(|f| f.message_id == msg_id && f.name == "notes.txt"),
            "{page:?}"
        );

        // My files lists it with size and referencing message_id.
        let mine = block_on(core.my_files(alice)).unwrap();
        let item = mine
            .files
            .iter()
            .find(|f| f.upload_path == upload.url)
            .expect("listed in my_files");
        assert_eq!(item.size, 11);
        assert!(item.message_ids.contains(&msg_id));

        // Deleting it makes its link fail via Core::open_link too!
        block_on(core.delete_file(alice, item.id, Some(item.url.clone()))).unwrap();
        assert!(block_on(core.open_link(alice, item.url.clone())).is_err());

        // Clean up test message.
        let _ = block_on(core.delete_message(alice, msg_id));
    }
}
