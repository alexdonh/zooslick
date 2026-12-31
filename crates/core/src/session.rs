//! Signing in and out, and the list of accounts.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use rusqlite::{OptionalExtension, Row, params};
use tokio::sync::watch;
use url::Url;
use zooslick_api::{Client, Credentials, ServerSettings, Snapshot};

use crate::{Core, Error, Result, SecretStore, db::Db, push, secret};

/// Zulip's API keys are 32 letters and digits. The one-time pad is that long in hex.
const API_KEY_LEN: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Account {
    pub id: i64,
    pub realm_url: String,
    pub realm_name: String,
    /// May be relative to the realm.
    pub realm_icon: String,
    pub user_id: u64,
    pub email: String,
    pub feature_level: u32,
    pub server_version: String,
}

impl Core {
    /// Looks up the server a person typed in, such as `chat.example.com`.
    pub async fn server_settings(&self, address: String) -> Result<ServerSettings> {
        self.run(async move { Ok(find_server(&address).await?.settings) })
            .await
    }

    pub async fn login_password(
        &self,
        address: String,
        username: String,
        password: String,
    ) -> Result<Account> {
        let (session, accounts) = (self.session.clone(), self.accounts.clone());
        self.run(async move {
            let account = session
                .login_password(&address, &username, &password)
                .await?;
            accounts.changed();
            Ok(account)
        })
        .await
    }

    /// Starts single sign-on. `login_url` comes from the server's list of external methods.
    /// Open the returned address in the browser, then pass the `zulip://login` link it leads
    /// to to [`Core::finish_browser_login`]. Starting again replaces an earlier attempt.
    pub async fn start_browser_login(&self, address: String, login_url: String) -> Result<Url> {
        let session = self.session.clone();
        self.run(async move { session.start_browser_login(&address, &login_url).await })
            .await
    }

    /// Any app or web page can open such a link, so only the one we wait for is accepted.
    /// Others change nothing.
    pub fn finish_browser_login(&self, link: &str) -> Result<Account> {
        let account = self.session.finish_browser_login(link)?;
        self.accounts.changed();
        Ok(account)
    }

    /// The most recently added first.
    pub fn accounts(&self) -> Result<Vec<Account>> {
        self.session.accounts()
    }

    /// Forgets the account and its key on this device.
    pub fn remove_account(&self, id: i64) -> Result<()> {
        self.disconnect(id);
        let device = self.push_device(id);
        self.session.remove_account(id)?;
        if let Some((client, device_id)) = device {
            self.forget_device(client, device_id);
        }
        if let Some(images) = &self.images {
            images.forget(id);
        }
        self.accounts.set(id, None);
        self.accounts.changed();
        Ok(())
    }
}

pub(crate) struct Session {
    pub db: Db,
    /// Tells of every change of drafts in the database, of any account.
    pub drafts_changed: watch::Sender<()>,
    pub secrets: Arc<dyn SecretStore>,
    pending: Mutex<Option<PendingLogin>>,
    /// Debug-only local mock base URL for GIF providers.
    gif_override: Mutex<Option<String>>,
}

struct PendingLogin {
    server: Server,
    otp: String,
}

struct Server {
    realm: Url,
    settings: ServerSettings,
}

impl Session {
    pub fn new(db: Db, secrets: Arc<dyn SecretStore>) -> Self {
        let initial_gif = {
            #[cfg(debug_assertions)]
            {
                std::env::var("ZOOSLICK_DEV_GIF_URL")
                    .ok()
                    .filter(|s| !s.is_empty())
            }
            #[cfg(not(debug_assertions))]
            {
                None
            }
        };
        Self {
            db,
            drafts_changed: watch::Sender::new(()),
            secrets,
            pending: Mutex::new(None),
            gif_override: Mutex::new(initial_gif),
        }
    }

    pub(crate) fn gif_override(&self) -> Option<String> {
        self.gif_override
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[cfg(debug_assertions)]
    pub(crate) fn set_gif_override(&self, url: Option<String>) {
        let url = url
            .map(|u| u.trim_end_matches('/').to_owned())
            .filter(|u| !u.is_empty());
        *self
            .gif_override
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = url;
    }

    async fn login_password(
        &self,
        address: &str,
        username: &str,
        password: &str,
    ) -> Result<Account> {
        let server = find_server(address).await?;
        let client = Client::new(server.realm.clone(), None)?;
        let key = client.fetch_api_key(username, password).await?;
        self.add_account(&server, key.user_id, &key.email, &key.api_key)
    }

    async fn start_browser_login(&self, address: &str, login_url: &str) -> Result<Url> {
        let server = find_server(address).await?;
        self.wait_for_link(server, login_url)
    }

    fn wait_for_link(&self, server: Server, login_url: &str) -> Result<Url> {
        let mut url = server.realm.join(login_url).ok();
        // the system opens this, so it must not be a file or another app's link
        let url = url.as_mut().filter(|u| u.scheme() == "https");
        let url = url.ok_or(Error::InvalidAddress)?;
        let mut bytes = [0; API_KEY_LEN];
        getrandom::fill(&mut bytes).expect("the system has random numbers");
        let otp: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        url.query_pairs_mut().append_pair("mobile_flow_otp", &otp);
        *self.pending() = Some(PendingLogin { server, otp });
        Ok(url.clone())
    }

    fn finish_browser_login(&self, link: &str) -> Result<Account> {
        let mut pending = self.pending();
        let PendingLogin { server, otp } = pending.as_ref().ok_or(Error::NoPendingLogin)?;
        let link = Url::parse(link).map_err(|_| Error::InvalidLoginLink)?;
        if link.scheme() != "zulip" || link.host_str() != Some("login") {
            return Err(Error::InvalidLoginLink);
        }
        let fields: HashMap<_, _> = link.query_pairs().collect();
        let field = |name| fields.get(name).ok_or(Error::InvalidLoginLink);

        let realm = Url::parse(field("realm")?).map_err(|_| Error::InvalidLoginLink)?;
        if realm.origin() != server.realm.origin() {
            return Err(Error::WrongRealm);
        }
        let user_id = field("user_id")?.parse();
        let user_id = user_id.map_err(|_| Error::InvalidLoginLink)?;
        let key = decrypt(field("otp_encrypted_api_key")?, otp).ok_or(Error::InvalidLoginLink)?;
        let account = self.add_account(server, user_id, field("email")?, &key)?;
        *pending = None;
        Ok(account)
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Option<PendingLogin>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Signing in again to the same account updates it and keeps its id.
    fn add_account(
        &self,
        server: &Server,
        user_id: u64,
        email: &str,
        api_key: &str,
    ) -> Result<Account> {
        let Server { realm, settings } = server;
        let mut db = self.db.lock();
        // undone when the key cannot be stored
        let transaction = db.transaction()?;
        let account = transaction.query_row(
            "INSERT INTO accounts (realm_url, realm_name, realm_icon, user_id, email,
                                   feature_level, server_version, last_used)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, unixepoch())
             ON CONFLICT (realm_url, user_id) DO UPDATE SET
                realm_name = excluded.realm_name, realm_icon = excluded.realm_icon,
                email = excluded.email, feature_level = excluded.feature_level,
                server_version = excluded.server_version, last_used = excluded.last_used
             RETURNING *",
            params![
                realm.as_str(),
                settings.realm_name.as_deref().unwrap_or_default(),
                settings.realm_icon.as_deref().unwrap_or_default(),
                user_id,
                email,
                settings.zulip_feature_level,
                settings.zulip_version,
            ],
            read_account,
        )?;
        self.secrets
            .set(secret::api_key(account.id), api_key.as_bytes().to_vec())?;
        transaction.commit()?;
        Ok(account)
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let db = self.db.lock();
        let mut query = db.prepare("SELECT * FROM accounts ORDER BY last_used DESC, id DESC")?;
        let accounts = query.query_map([], read_account)?;
        Ok(accounts.collect::<rusqlite::Result<_>>()?)
    }

    /// `None` when the key is gone and the person has to sign in again.
    pub fn client(&self, id: i64) -> Result<Option<Client>> {
        let account =
            self.db
                .lock()
                .query_row("SELECT * FROM accounts WHERE id = ?1", [id], read_account);
        let account = account.optional()?.ok_or(Error::NoAccount)?;
        let key = self.secrets.get(secret::api_key(id))?;
        let Some(api_key) = key.and_then(|k| String::from_utf8(k).ok()) else {
            return Ok(None);
        };
        let realm = Url::parse(&account.realm_url).map_err(|_| Error::InvalidAddress)?;
        let credentials = Credentials {
            email: account.email,
            api_key,
        };
        let client = Client::new(realm, Some(credentials))?;
        Ok(Some(client.with_feature_level(account.feature_level)))
    }

    pub fn user_id(&self, id: i64) -> Result<u64> {
        let user_id =
            self.db
                .lock()
                .query_row("SELECT user_id FROM accounts WHERE id = ?1", [id], |row| {
                    row.get(0)
                });
        user_id.optional()?.ok_or(Error::NoAccount)
    }

    /// Keeps what the account list shows in line with the server.
    pub fn refresh_account(&self, id: i64, snapshot: &Snapshot) -> Result<()> {
        self.db.lock().execute(
            "UPDATE accounts SET realm_name = ?2, realm_icon = ?3, feature_level = ?4,
                                 server_version = ?5 WHERE id = ?1",
            params![
                id,
                snapshot.realm.realm_name,
                snapshot.realm.realm_icon_url,
                snapshot.zulip_feature_level,
                snapshot.zulip_version,
            ],
        )?;
        Ok(())
    }

    fn remove_account(&self, id: i64) -> Result<()> {
        // the key first: if that fails the account stays, and removing it can be tried again
        self.secrets.delete(secret::api_key(id))?;
        let db = self.db.lock();
        push::delete_secrets(&db, &*self.secrets, id)?;
        db.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        // nor in the log beside it
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }
}

fn read_account(row: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get("id")?,
        realm_url: row.get("realm_url")?,
        realm_name: row.get("realm_name")?,
        realm_icon: row.get("realm_icon")?,
        user_id: row.get("user_id")?,
        email: row.get("email")?,
        feature_level: row.get("feature_level")?,
        server_version: row.get("server_version")?,
    })
}

async fn find_server(address: &str) -> Result<Server> {
    let client = Client::new(parse_address(address)?, None)?;
    let settings = client.server_settings().await?;
    settings.check_supported()?;
    let realm = settings.realm_url.clone().ok_or(Error::NoOrganization)?;
    Ok(Server { realm, settings })
}

/// Accepts a bare host name or a link copied from the browser. Only the origin counts.
fn parse_address(address: &str) -> Result<Url> {
    let address = address.trim();
    let url = if address.contains("://") {
        Url::parse(address)
    } else {
        Url::parse(&format!("https://{address}"))
    };
    let url = url.map_err(|_| Error::InvalidAddress)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::InvalidAddress);
    }
    Url::parse(&url.origin().ascii_serialization()).map_err(|_| Error::InvalidAddress)
}

/// Undoes the server's one-time pad. A result that is no API key means a wrong or forged link.
fn decrypt(encrypted: &str, otp: &str) -> Option<String> {
    if encrypted.len() != 2 * API_KEY_LEN || !encrypted.is_ascii() {
        return None;
    }
    let byte = |hex: &str, i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    let key = (0..encrypted.len()).step_by(2).map(|i| {
        let c = byte(encrypted, i)? ^ byte(otp, i)?;
        c.is_ascii_alphanumeric().then_some(c as char)
    });
    key.collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use super::*;

    #[derive(Default)]
    pub struct MemorySecrets {
        values: Mutex<HashMap<String, Vec<u8>>>,
        locked: bool,
    }

    impl SecretStore for MemorySecrets {
        fn get(&self, key: String) -> Result<Option<Vec<u8>>> {
            Ok(self.values.lock().unwrap().get(&key).cloned())
        }
        fn set(&self, key: String, value: Vec<u8>) -> Result<()> {
            if self.locked {
                return Err(Error::Secret("locked".into()));
            }
            self.values.lock().unwrap().insert(key, value);
            Ok(())
        }
        fn delete(&self, key: String) -> Result<()> {
            self.values.lock().unwrap().remove(&key);
            Ok(())
        }
    }

    const KEY: &str = "abcdefghijklmnopqrstuvwxyz012345";

    impl Session {
        pub fn api_key(&self, id: i64) -> String {
            let key = self.secrets.get(secret::api_key(id)).unwrap().unwrap();
            String::from_utf8(key).unwrap()
        }
    }

    fn session(locked: bool) -> (Session, Arc<MemorySecrets>) {
        crate::tests::enter_repository();
        let secrets = Arc::new(MemorySecrets {
            locked,
            ..Default::default()
        });
        (Session::new(Db::in_memory(), secrets.clone()), secrets)
    }

    fn server(host: &str) -> Server {
        let json = include_str!("../../zulip-api/tests/fixtures/server_settings.json");
        Server {
            realm: format!("https://{host}").parse().unwrap(),
            settings: serde_json::from_str(json).unwrap(),
        }
    }

    /// What the server does: `otp_encrypt_api_key` in `zerver/lib/mobile_auth_otp.py`.
    fn encrypt(key: &str, otp: &str) -> String {
        let hex: String = key.bytes().map(|b| format!("{b:02x}")).collect();
        let digits = hex.chars().zip(otp.chars());
        digits
            .map(|(a, b)| format!("{:x}", a.to_digit(16).unwrap() ^ b.to_digit(16).unwrap()))
            .collect()
    }

    fn start(session: &Session) -> String {
        let url = session
            .wait_for_link(server("chat.example.com"), "/accounts/login/social/x?a=b")
            .unwrap();
        assert_eq!(url.host_str(), Some("chat.example.com"));
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["a"], "b");
        query["mobile_flow_otp"].clone()
    }

    fn link(realm: &str, encrypted_key: &str) -> String {
        let query = [
            ("otp_encrypted_api_key", encrypted_key),
            ("email", "a+b@example.com"),
            ("user_id", "7"),
            ("realm", realm),
        ];
        Url::parse_with_params("zulip://login", query)
            .unwrap()
            .into()
    }

    const REALM: &str = "https://chat.example.com";

    #[test]
    fn decrypts_one_time_pad() {
        let otp = "0f".repeat(32);
        assert_eq!(decrypt(&encrypt(KEY, &otp), &otp).as_deref(), Some(KEY));
        assert_eq!(decrypt(&encrypt(KEY, &otp), &"f0".repeat(32)), None);
        assert_eq!(decrypt("6e", &otp), None);
        assert_eq!(decrypt(&"zz".repeat(32), &otp), None);
        assert_eq!(decrypt(&"é".repeat(32), &otp), None);
    }

    #[test]
    fn browser_login_works_once() {
        let (session, secrets) = session(false);
        let otp = start(&session);
        let link = link(REALM, &encrypt(KEY, &otp));
        let account = session.finish_browser_login(&link).unwrap();
        assert_eq!((account.user_id, &*account.email), (7, "a+b@example.com"));
        assert_eq!(session.accounts().unwrap(), std::slice::from_ref(&account));
        let stored = secrets.get(secret::api_key(account.id)).unwrap();
        assert_eq!(stored.unwrap(), KEY.as_bytes());

        let again = session.finish_browser_login(&link);
        assert!(matches!(again, Err(Error::NoPendingLogin)));
    }

    #[test]
    fn otp_differs_each_time() {
        let (session, _) = session(false);
        let first = start(&session);
        assert_eq!(first.len(), 64);
        assert_ne!(first, start(&session));
        // a link for the replaced attempt decrypts to garbage
        let old = session.finish_browser_login(&link(REALM, &encrypt(KEY, &first)));
        assert!(matches!(old, Err(Error::InvalidLoginLink)));
    }

    #[test]
    fn refuses_foreign_links_and_keeps_waiting() {
        let (session, _) = session(false);
        let nobody_waits = session.finish_browser_login(&link(REALM, &"0".repeat(64)));
        assert!(matches!(nobody_waits, Err(Error::NoPendingLogin)));

        let otp = start(&session);
        let key = encrypt(KEY, &otp);
        for realm in ["https://evil.example.com", "http://chat.example.com"] {
            let e = session.finish_browser_login(&link(realm, &key));
            assert!(matches!(e, Err(Error::WrongRealm)));
        }
        let good = link(REALM, &key);
        for bad in [
            good.replace("zulip://", "https://"),
            good.replace("login", "logout"),
            good.replace("user_id=7", "user_id=x"),
            good.replace("email", "mail"),
            link(REALM, &"0".repeat(64)),
        ] {
            let e = session.finish_browser_login(&bad);
            assert!(matches!(e, Err(Error::InvalidLoginLink)), "{bad}");
        }
        assert!(session.accounts().unwrap().is_empty());
        session.finish_browser_login(&good).unwrap();
    }

    #[test]
    fn refuses_to_open_other_schemes() {
        let (session, _) = session(false);
        for url in ["file:///etc/passwd", "http://chat.example.com/x"] {
            let e = session.wait_for_link(server("chat.example.com"), url);
            assert!(matches!(e, Err(Error::InvalidAddress)));
        }
    }

    #[test]
    fn accounts_are_kept_apart() {
        let (session, secrets) = session(false);
        let (a, b) = (server("a.example.com"), server("b.example.com"));
        let first = session.add_account(&a, 7, "x@example.com", "one").unwrap();
        let second = session.add_account(&b, 7, "x@example.com", "two").unwrap();
        assert_ne!(first.id, second.id);
        let again = session.add_account(&a, 7, "y@example.com", "new").unwrap();
        assert_eq!((again.id, &*again.email), (first.id, "y@example.com"));
        assert_eq!(session.accounts().unwrap().len(), 2);

        assert!(session.client(first.id).unwrap().is_some());
        secrets.delete(secret::api_key(first.id)).unwrap();
        assert!(session.client(first.id).unwrap().is_none());

        session.remove_account(first.id).unwrap();
        assert!(matches!(session.client(first.id), Err(Error::NoAccount)));
        assert_eq!(session.accounts().unwrap(), std::slice::from_ref(&second));
        assert_eq!(secrets.values.lock().unwrap().len(), 1);
        // ids are not reused, so a leftover key can never reach another account
        session.remove_account(second.id).unwrap();
        let third = session.add_account(&a, 7, "x@example.com", "x").unwrap();
        assert!(third.id > second.id);
    }

    #[test]
    fn refresh_updates_only_that_account() {
        let (session, _) = session(false);
        let (a, b) = (server("a.example.com"), server("b.example.com"));
        let first = session.add_account(&a, 7, "x@example.com", KEY).unwrap();
        let second = session.add_account(&b, 7, "x@example.com", KEY).unwrap();
        let mut snapshot = crate::store::tests::snapshot();
        snapshot.realm.realm_name = "Renamed".into();
        snapshot.zulip_feature_level = 529;
        session.refresh_account(first.id, &snapshot).unwrap();
        let accounts = session.accounts().unwrap();
        assert_eq!(accounts[0], second);
        assert_eq!(accounts[1].realm_name, "Renamed");
        assert_eq!(accounts[1].feature_level, 529);
    }

    #[test]
    fn no_account_without_its_key() {
        let (session, _) = session(true);
        let e = session.add_account(&server("a.example.com"), 7, "x@example.com", KEY);
        assert!(matches!(e, Err(Error::Secret(_))));
        assert!(session.accounts().unwrap().is_empty());
    }

    #[test]
    fn parses_addresses() {
        for (typed, expected) in [
            (" chat.example.com ", "https://chat.example.com/"),
            ("chat.example.com:8443", "https://chat.example.com:8443/"),
            (
                "https://chat.example.com/#narrow/x",
                "https://chat.example.com/",
            ),
            // refused later, by the client
            ("http://chat.example.com", "http://chat.example.com/"),
        ] {
            assert_eq!(parse_address(typed).unwrap().as_str(), expected);
        }
        for bad in ["", "not a host", "file:///x", "zulip://login"] {
            assert!(parse_address(bad).is_err(), "{bad}");
        }
    }

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);

    impl Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Needs `ZOOSLICK_DEV_CA`, like the apps. Every library logs as much as it can here.
    #[test]
    fn live_login_keeps_secrets_out_of_logs() {
        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let log = Log::default();
        let writer = log.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing_subscriber::filter::LevelFilter::TRACE)
            .with_writer(move || writer.clone())
            .init();

        let secrets = Arc::new(MemorySecrets::default());
        let core = crate::tests::core_with(secrets);
        let login = |password: &str| {
            futures_executor::block_on(core.login_password(
                "zulip.localhost:8443".into(),
                "bob@zooslick.test".into(),
                password.into(),
            ))
        };
        let wrong = login("wrong-password").unwrap_err();
        assert!(matches!(
            wrong,
            Error::Api(zooslick_api::Error::Unauthorized { .. })
        ));
        let account = login("zooslick-dev-password").unwrap();
        assert_eq!(account.email, "bob@zooslick.test");
        assert_eq!(account.realm_name, "Zooslick Dev");

        // a request that sends the key
        let key = core.session.api_key(account.id);
        let client = core.session.client(account.id).unwrap().unwrap();
        futures_executor::block_on(core.run(async move { Ok(client.scheduled_messages().await?) }))
            .unwrap();

        let log = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
        assert!(log.contains("zulip.localhost"), "nothing was logged");
        // `Authorization` holds base64 of `bob@zooslick.test:<key>`; its start gives it away
        for secret in [
            key.as_str(),
            "zooslick-dev-password",
            "Ym9iQHpvb3NsYWNrLnRlc3Q6",
        ] {
            assert!(!log.contains(secret), "found {secret:.6}… in the log");
        }
    }
}
