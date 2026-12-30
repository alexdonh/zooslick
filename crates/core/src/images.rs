//! Pictures from the server, kept on disk.

use std::{
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use zooslack_api::Client;

use crate::{Core, Error, Result};

const LIMIT: u64 = 200 * 1024 * 1024;

impl Core {
    /// Keeps pictures in `dir`, which must hold nothing else. A folder that the system leaves
    /// out of backups fits best.
    pub fn with_image_cache(mut self, dir: PathBuf) -> Self {
        self.images = Some(Arc::new(ImageCache { dir, limit: LIMIT }));
        self
    }

    /// The file behind a picture's address: a thumbnail, an avatar, an emoji. Only the
    /// account's own server sees its key.
    pub async fn image(&self, account_id: i64, url: String) -> Result<Vec<u8>> {
        let client = {
            let connections = self.connections.lock();
            connections.get(&account_id).map(|c| c.client.clone())
        };
        let cache = self.images.clone();
        self.run(async move {
            if let Some(cache) = cache.clone() {
                let url = url.clone();
                let saved = move || cache.get(account_id, &url);
                if let Ok(Some(image)) = tokio::task::spawn_blocking(saved).await {
                    return Ok(image);
                }
            }
            let image = client.ok_or(Error::NotConnected)?.download(&url).await?;
            let Some(cache) = cache else {
                return Ok(image);
            };
            let save = move || {
                if let Err(e) = cache.put(account_id, &url, &image) {
                    tracing::warn!("cannot keep an image: {e}");
                }
                image
            };
            Ok(tokio::task::spawn_blocking(save).await.expect("no panic"))
        })
        .await
    }
}

pub(crate) struct ImageCache {
    dir: PathBuf,
    /// In bytes, for all accounts.
    limit: u64,
}

impl ImageCache {
    fn path(&self, account_id: i64, url: &str) -> PathBuf {
        let mut hash = DefaultHasher::new();
        url.hash(&mut hash);
        let name = format!("{:016x}", hash.finish());
        self.dir.join(account_id.to_string()).join(name)
    }

    /// Files start with a line that holds the address, because hashes can collide.
    fn get(&self, account_id: i64, url: &str) -> Option<Vec<u8>> {
        let path = self.path(account_id, url);
        let mut file = fs::read(&path).ok()?;
        let header = [url.as_bytes(), b"\n"].concat();
        if !file.starts_with(&header) {
            return None;
        }
        file.drain(..header.len());
        // the time of the last use decides what goes first
        let now = SystemTime::now();
        let _ = File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(now));
        Some(file)
    }

    fn put(&self, account_id: i64, url: &str, image: &[u8]) -> io::Result<()> {
        let content = [url.as_bytes(), b"\n", image].concat();
        self.write(&self.path(account_id, url), &content)?;
        Ok(())
    }

    /// Removes what was not used for the longest time.
    // ponytail: looks at all files for each new one; keep a total if that ever shows
    fn shrink_to(&self, limit: u64) -> io::Result<()> {
        let mut files = vec![];
        for account in fs::read_dir(&self.dir)?.flatten() {
            files.extend(list(&account.path())?);
        }
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        files.sort_by_key(|(used, ..)| *used);
        for (_, size, path) in files {
            if total <= limit {
                break;
            }
            fs::remove_file(path)?;
            total -= size;
        }
        Ok(())
    }

    /// Sound or video as a file that a player can open. `None` if it is too large to keep.
    // ponytail: comes whole through memory; the limit of the cache is the ceiling
    pub async fn media(
        self: Arc<Self>,
        account_id: i64,
        client: &Client,
        url: &str,
    ) -> Result<Option<PathBuf>> {
        let Some(name) = media_name(url) else {
            return Ok(None);
        };
        let path = self.path(account_id, url);
        let id = path.file_name().expect("a hash").to_string_lossy();
        let path = path.with_file_name(format!("{id}-{name}"));
        if path.is_file() {
            return Ok(Some(path));
        }
        let media = client.download(url).await?;
        let save = move || {
            self.write(&path, &media)
                .map(|is_kept| is_kept.then_some(path))
        };
        let saved = tokio::task::spawn_blocking(save).await.expect("no panic");
        Ok(saved.unwrap_or_else(|e| {
            tracing::warn!("cannot keep a media file: {e}");
            None
        }))
    }

    /// False if it is larger than all that we keep.
    fn write(&self, path: &Path, content: &[u8]) -> io::Result<bool> {
        let size = content.len() as u64;
        if size > self.limit {
            return Ok(false);
        }
        fs::create_dir_all(path.parent().expect("has a folder"))?;
        // first, so that the cache is never over its limit
        self.shrink_to(self.limit - size)?;
        // a half-written file must not count as a whole one
        let part = path.with_extension(format!("{:?}.part", std::thread::current().id()));
        fs::write(&part, content)?;
        fs::rename(part, path)?;
        Ok(true)
    }

    /// Removes a deleted attachment from the local cache (both image and media forms).
    pub fn remove(&self, account_id: i64, url: &str) {
        let path = self.path(account_id, url);
        let _ = fs::remove_file(&path);
        if let Some(name) = media_name(url) {
            let id = path.file_name().expect("a hash").to_string_lossy();
            let _ = fs::remove_file(path.with_file_name(format!("{id}-{name}")));
        }
    }

    /// For an account that signs out.
    pub fn forget(&self, account_id: i64) {
        match fs::remove_dir_all(self.dir.join(account_id.to_string())) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                tracing::warn!("cannot remove the images of an account: {e}");
            }
            _ => {}
        }
    }
}

/// What to call the file of an upload if it is sound or video. The name decides which program
/// the system starts, and other people choose it, so everything else is refused.
pub(crate) fn media_name(url: &str) -> Option<String> {
    const MEDIA: [&str; 13] = [
        "aac", "flac", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "oga", "ogg", "opus", "wav",
        "webm",
    ];
    let (name, kind) = url.rsplit('/').next()?.rsplit_once('.')?;
    let kind = kind.to_ascii_lowercase();
    if !MEDIA.contains(&&*kind) {
        return None;
    }
    let is_plain = |c: &char| c.is_ascii_alphanumeric() || "-_".contains(*c);
    let name: String = name.chars().filter(is_plain).take(60).collect();
    Some(format!("{name}.{kind}"))
}

fn list(dir: &Path) -> io::Result<Vec<(SystemTime, u64, PathBuf)>> {
    let mut files = vec![];
    for file in fs::read_dir(dir)?.flatten() {
        // another thread can remove files at the same time
        if let Ok(data) = file.metadata() {
            files.push((data.modified()?, data.len(), file.path()));
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_executor::block_on;

    use super::*;
    use crate::vm::Opening;

    /// Removed at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("zooslack-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        fn size(&self) -> u64 {
            let accounts = fs::read_dir(&self.0).unwrap().flatten();
            let files = accounts.flat_map(|dir| list(&dir.path()).unwrap());
            files.map(|(_, size, _)| size).sum()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn stays_under_its_limit() {
        let folder = Folder::new("limit");
        let cache = ImageCache {
            dir: folder.0.clone(),
            limit: 350,
        };
        let age = |url: &str, seconds| {
            let time = SystemTime::now() - Duration::from_secs(seconds);
            let file = File::options().write(true).open(cache.path(1, url));
            file.unwrap().set_modified(time).unwrap();
        };
        // 100 bytes each, with the address
        cache.put(1, "a", &[1; 98]).unwrap();
        cache.put(1, "b", &[2; 98]).unwrap();
        cache.put(2, "a", &[3; 98]).unwrap();
        age("a", 200);
        age("b", 100);
        assert_eq!(cache.get(1, "a").unwrap(), [1; 98]);
        cache.put(1, "c", &[4; 98]).unwrap();
        assert_eq!(folder.size(), 300);
        assert!(cache.get(1, "a").is_some(), "used a moment ago");
        assert!(cache.get(1, "b").is_none(), "the oldest");
        assert_eq!(cache.get(2, "a").unwrap(), [3; 98], "another account");

        cache.put(1, "large", &[5; 400]).unwrap();
        assert!(cache.get(1, "large").is_none());
        assert_eq!(folder.size(), 300);

        cache.forget(1);
        assert!(cache.get(1, "a").is_none());
        assert_eq!(folder.size(), 100);
    }

    #[test]
    fn a_file_of_another_address_is_no_hit() {
        let folder = Folder::new("collision");
        let cache = ImageCache {
            dir: folder.0.clone(),
            limit: 1000,
        };
        cache.put(1, "a", b"image").unwrap();
        fs::rename(cache.path(1, "a"), cache.path(1, "b")).unwrap();
        assert_eq!(cache.get(1, "b"), None);
    }

    #[test]
    fn only_sound_and_video_open_in_other_programs() {
        let name = |url| media_name(url);
        assert_eq!(name("/user_uploads/2/ab/a.mp4").unwrap(), "a.mp4");
        assert_eq!(name("2/ab/Ein Lied (1).MP3").unwrap(), "EinLied1.mp3");
        assert_eq!(name("2/ab/%2e%2e%2fa.ogg").unwrap(), "2e2e2fa.ogg");
        for other in [
            "a.app",
            "a.mp4/b.command",
            "mp4",
            "a.mp4.exe",
            "a.html",
            "a.",
        ] {
            assert_eq!(name(other), None, "{other}");
        }
    }

    #[test]
    fn live_media_becomes_a_file() {
        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let folder = Folder::new("media");
        let core = crate::tests::core_with(Default::default()).with_image_cache(folder.0.clone());
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            "alice@zooslack.test".into(),
            "zooslack-dev-password".into(),
        );
        let account = block_on(login).unwrap();
        let _states = core.connect(account.id).unwrap();
        let client = core.client(account.id).unwrap();
        let upload = |name: &'static str| {
            let client = client.clone();
            let work = async move { Ok(client.upload(name, b"sound".to_vec(), |_| {}).await?) };
            block_on(core.run(work)).unwrap().url
        };
        let start = std::time::Instant::now();
        while core.me(account.id).is_err() {
            assert!(start.elapsed().as_secs() < 20, "not connected");
            std::thread::sleep(Duration::from_millis(10));
        }
        let open = |url: &str| {
            let url = format!("https://zulip.localhost:8443{url}");
            block_on(core.open_link(account.id, url)).unwrap()
        };
        let song = upload("song.mp3");
        let Opening::File(path) = open(&song) else {
            panic!("no file");
        };
        assert_eq!(fs::read(&path).unwrap(), b"sound");
        assert!(path.to_string_lossy().ends_with("song.mp3"));
        assert_eq!(open(&song), Opening::File(path), "kept");
        assert!(matches!(open(&upload("run.command")), Opening::Browser(_)));
        core.disconnect(account.id);
    }

    #[test]
    fn live_images_come_from_the_disk() {
        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let folder = Folder::new("live");
        let core = crate::tests::core_with(Default::default()).with_image_cache(folder.0.clone());
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            "alice@zooslack.test".into(),
            "zooslack-dev-password".into(),
        );
        let account = block_on(login).unwrap();
        let _states = core.connect(account.id).unwrap();
        let image = |url: &str| block_on(core.image(account.id, url.into()));
        let url = format!("https://zulip.localhost:8443/avatar/{}", account.user_id);
        let avatar = image(&url).unwrap();
        assert!(folder.size() > avatar.len() as u64);
        // only the disk is left
        core.disconnect(account.id);
        assert_eq!(image(&url).unwrap(), avatar);
        assert!(matches!(image("x"), Err(Error::NotConnected)));
        core.remove_account(account.id).unwrap();
        assert!(image(&url).is_err());
    }
}
