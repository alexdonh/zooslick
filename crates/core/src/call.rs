//! Video call link creation for the organization's configured provider.

use url::Url;
use zooslick_api::VideoChatProvider;

use crate::{Core, Error, Result, store::Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CallProvider {
    JitsiMeet,
    Zoom,
    BigBlueButton,
    ConstructorGroups,
    NextcloudTalk,
    Webex,
    GoogleMeet,
}

impl CallProvider {
    pub fn name(self) -> &'static str {
        match self {
            Self::JitsiMeet => "Jitsi Meet",
            Self::Zoom => "Zoom",
            Self::BigBlueButton => "BigBlueButton",
            Self::ConstructorGroups => "Constructor Groups",
            Self::NextcloudTalk => "Nextcloud Talk",
            Self::Webex => "Webex",
            Self::GoogleMeet => "Google Meet",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CreatedCall {
    /// Address to open in the browser.
    pub url: String,
    /// Markdown to insert into the composer, matching Zulip's web app.
    pub markdown: String,
}

pub(crate) fn provider_in(store: &Store) -> Option<CallProvider> {
    match store.realm.settings.realm_video_chat_provider {
        VideoChatProvider::Disabled | VideoChatProvider::Unknown => None,
        VideoChatProvider::JitsiMeet => jitsi_base(store).map(|_| CallProvider::JitsiMeet),
        VideoChatProvider::Zoom | VideoChatProvider::ZoomServerToServer => Some(CallProvider::Zoom),
        VideoChatProvider::BigBlueButton => Some(CallProvider::BigBlueButton),
        VideoChatProvider::ConstructorGroups => Some(CallProvider::ConstructorGroups),
        VideoChatProvider::NextcloudTalk => Some(CallProvider::NextcloudTalk),
        VideoChatProvider::Webex => Some(CallProvider::Webex),
        VideoChatProvider::GoogleMeet => Some(CallProvider::GoogleMeet),
    }
}

fn jitsi_base(store: &Store) -> Option<Url> {
    let raw = store
        .realm
        .settings
        .realm_jitsi_server_url
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            store
                .realm
                .server_jitsi_server_url
                .as_deref()
                .filter(|s| !s.is_empty())
        })?;
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https").then_some(url)
}

fn jitsi_url(base: &Url) -> Url {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    // 15 decimal digits, matching Zulip's web app
    let room = 100_000_000_000_000u64 + (u64::from_le_bytes(bytes) % 900_000_000_000_000);
    let mut url = base.clone();
    let path = url.path().trim_end_matches('/');
    url.set_path(&format!("{path}/{room}"));
    url
}

fn call_markdown(url: &str) -> String {
    format!("[Join video call.]({url})")
}

impl Core {
    /// Active video call provider of the organization, or `None` when calls are disabled.
    pub fn call_provider(&self, account_id: i64) -> Result<Option<CallProvider>> {
        self.read_live(account_id, |live| live.store.as_ref().and_then(provider_in))
    }

    /// Creates a new video call link for the organization's provider.
    pub async fn create_call(&self, account_id: i64, room_name: String) -> Result<CreatedCall> {
        let (provider, jitsi) = self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let provider = provider_in(store).ok_or(Error::CallsUnavailable)?;
            Ok::<_, Error>((provider, jitsi_base(store)))
        })??;
        if provider == CallProvider::JitsiMeet {
            let base = jitsi.ok_or(Error::CallsUnavailable)?;
            let url = jitsi_url(&base).to_string();
            let markdown = call_markdown(&url);
            return Ok(CreatedCall { url, markdown });
        }
        let client = self.client(account_id)?;
        let room_name = match room_name.trim() {
            "" => "Zulip call".to_owned(),
            name => name.to_owned(),
        };
        let url = self
            .run(async move {
                let raw = match provider {
                    CallProvider::JitsiMeet => unreachable!(),
                    CallProvider::Zoom => client.create_call("zoom", Some(true)).await?,
                    CallProvider::Webex => client.create_call("webex", None).await?,
                    CallProvider::GoogleMeet => client.create_call("google_meet", None).await?,
                    CallProvider::ConstructorGroups => {
                        client.create_call("constructorgroups", None).await?
                    }
                    CallProvider::BigBlueButton => {
                        client.create_bigbluebutton_call(&room_name, false).await?
                    }
                    CallProvider::NextcloudTalk => {
                        client.create_nextcloud_talk_call(&room_name).await?
                    }
                };
                let parsed = Url::parse(&raw).map_err(|_| Error::UnsafeLink)?;
                if !matches!(parsed.scheme(), "https" | "http") {
                    return Err(Error::UnsafeLink);
                }
                Ok(parsed.to_string())
            })
            .await?;
        let markdown = call_markdown(&url);
        Ok(CreatedCall { url, markdown })
    }
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;
    use serde_json::json;

    use super::*;
    use crate::{store::tests::snapshot, tests::core_with};

    #[test]
    fn provider_depends_on_realm_setting_and_jitsi_url() {
        let mut s = snapshot();
        assert_eq!(
            provider_in(&Store::new(s.clone())),
            Some(CallProvider::JitsiMeet)
        );

        // no server or realm Jitsi URL hides Jitsi
        s.server_jitsi_server_url = None;
        s.realm.realm_jitsi_server_url = None;
        assert_eq!(provider_in(&Store::new(s.clone())), None);

        // realm override takes precedence over server default
        s.realm.realm_jitsi_server_url = Some("https://jitsi.company.example/rooms".into());
        let base = jitsi_base(&Store::new(s.clone())).unwrap();
        let built = jitsi_url(&base);
        assert!(
            built
                .as_str()
                .starts_with("https://jitsi.company.example/rooms/")
        );
        let room = built.path().rsplit('/').next().unwrap();
        assert_eq!(room.len(), 15);
        assert!(room.bytes().all(|b| b.is_ascii_digit()));

        // insecure Jitsi URL is refused
        s.realm.realm_jitsi_server_url = Some("http://jitsi.example".into());
        assert_eq!(provider_in(&Store::new(s.clone())), None);

        // disabled provider hides button
        s.realm.realm_video_chat_provider = VideoChatProvider::Disabled;
        assert_eq!(provider_in(&Store::new(s.clone())), None);

        // other providers map cleanly
        s.realm.realm_video_chat_provider = VideoChatProvider::ZoomServerToServer;
        assert_eq!(
            provider_in(&Store::new(s.clone())),
            Some(CallProvider::Zoom)
        );
        s.realm.realm_video_chat_provider = VideoChatProvider::BigBlueButton;
        assert_eq!(
            provider_in(&Store::new(s)),
            Some(CallProvider::BigBlueButton)
        );
    }

    #[test]
    fn creates_jitsi_call_and_follows_realm_updates() {
        let core = core_with(Default::default());
        let sql =
            "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 517, '', 0)";
        core.session.db.lock().execute(sql, []).unwrap();
        let live = core.pretend(1, snapshot());

        assert_eq!(
            core.call_provider(1).unwrap(),
            Some(CallProvider::JitsiMeet)
        );
        let call = block_on(core.create_call(1, "general".into())).unwrap();
        assert!(call.url.starts_with("https://meet.jit.si/"), "{}", call.url);
        assert_eq!(call.markdown, format!("[Join video call.]({})", call.url));

        // disabling calls via realm event removes the provider live
        live.lock().event(json!({
            "id": 1, "type": "realm", "op": "update",
            "property": "video_chat_provider", "value": 0
        }));
        assert_eq!(core.call_provider(1).unwrap(), None);
        assert!(matches!(
            block_on(core.create_call(1, "general".into())),
            Err(Error::CallsUnavailable)
        ));
    }
}
