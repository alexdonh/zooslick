//! The names of Unicode emoji, which are the server's own.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use serde::Deserialize;
use tokio::{sync::Notify, time::sleep};
use zooslack_api::Client;

use crate::sync::Live;

/// Codes and their names, the main one first.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct EmojiNames {
    pub code_to_names: BTreeMap<String, Vec<String>>,
}

/// Loads the list, and again when the server has a new one.
// ponytail: 60 kB at each start; keep it on disk if that matters
pub(crate) async fn load(client: Client, live: Arc<Live>, wanted: Arc<Notify>) {
    let mut loaded = String::new();
    loop {
        let url = live.lock().emoji_url().to_owned();
        // empty before the first snapshot
        if url == loaded {
            wanted.notified().await;
            continue;
        }
        let list = client.download(&url).await.map_err(|e| e.to_string());
        let list = list.and_then(|json| serde_json::from_slice(&json).map_err(|e| e.to_string()));
        match list {
            Ok(names) => {
                let mut live = live.lock();
                live.emoji = Arc::new(names);
                live.emoji_changed();
                loaded = url;
            }
            Err(e) => {
                tracing::warn!("cannot load the names of emoji: {e}");
                sleep(Duration::from_secs(60)).await;
            }
        }
    }
}
