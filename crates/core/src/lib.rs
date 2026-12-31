//! Sync, store, view models and threads shared by all Zooslick apps.
#![cfg_attr(feature = "uniffi", allow(unsafe_code))]

#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

pub mod call;
pub mod content;
mod db;
mod error;
pub mod gif;
mod images;
mod notify;
mod presence;
mod push;
mod secret;
mod session;
mod store;
mod sync;
mod thread;
pub mod vm;

use std::{path::Path, sync::Arc};

use tokio::{runtime::Runtime, sync::watch, task::JoinHandle};

pub use call::{CallProvider, CreatedCall};
pub use error::{Error, Result};
pub use gif::{GifItem, GifPage, GifProvider, gif_markdown};
pub use notify::Notice;
pub use push::{PushNotice, PushNotification, PushSetup, PushState, open_push, open_push_notice};
pub use secret::SecretStore;
pub use session::Account;
pub use sync::ConnectionState;
pub use zooslick_api as api;
pub use zooslick_push_proto as push_proto;

use db::Db;
use images::ImageCache;
use session::Session;
use sync::Connections;
use vm::{accounts::Accounts, composer::Composers};

/// What the apps talk to. Its async functions work on any executor, because the work itself
/// runs on a tokio runtime that lives in here.
pub struct Core {
    rt: Runtime,
    session: Arc<Session>,
    accounts: Arc<Accounts>,
    composers: Arc<Composers>,
    connections: Arc<Connections>,
    images: Option<Arc<ImageCache>>,
    last_input: presence::LastInput,
    suspended: watch::Sender<bool>,
    push_setup: watch::Sender<Option<PushSetup>>,
    /// Off for a share extension, which would delete or duplicate the drafts of the app.
    has_drafts: bool,
}

impl Core {
    pub fn new(database: &Path, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        Ok(Self::with_db(Db::open(database)?, secrets))
    }

    /// For a second process that only sends, such as a share extension. It knows the accounts of
    /// `database` and shares nothing else, or both would send what waits there.
    pub fn for_sharing(database: &Path, secrets: Arc<dyn SecretStore>) -> Result<Self> {
        let mut core = Self::with_db(Db::accounts_of(database)?, secrets);
        core.has_drafts = false;
        Ok(core)
    }

    fn with_db(db: Db, secrets: Arc<dyn SecretStore>) -> Self {
        let session = Arc::new(Session::new(db, secrets));
        Self {
            rt: Runtime::new().expect("the system can start threads"),
            accounts: Arc::new(Accounts::new(session.clone())),
            composers: Arc::new(Composers::new(session.clone())),
            session,
            connections: Arc::default(),
            images: None,
            last_input: presence::LastInput::new(None),
            suspended: watch::Sender::new(false),
            push_setup: watch::Sender::new(None),
            has_drafts: true,
        }
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    /// Runs on our runtime. Dropping the returned future cancels the work.
    async fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T>> + Send + 'static,
    ) -> Result<T> {
        let mut task = AbortOnDrop(self.rt.spawn(work));
        match (&mut task.0).await {
            Ok(result) => result,
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }
}

pub(crate) struct AbortOnDrop<T>(JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use super::*;
    use crate::session::tests::MemorySecrets;

    /// Call before anything that makes an API client: the documented `ZOOSLICK_DEV_CA` is
    /// relative to the repository, and tests start in the crate.
    pub fn enter_repository() {
        std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    }

    pub fn core_with(secrets: Arc<MemorySecrets>) -> Core {
        enter_repository();
        Core::with_db(Db::in_memory(), secrets)
    }

    /// Signs in to the server of `dev/zulip`.
    pub fn live_account(core: &Core, name: &str) -> i64 {
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            format!("{name}@zooslick.test"),
            "zooslick-dev-password".into(),
        );
        futures_executor::block_on(login).unwrap().id
    }

    fn core() -> Core {
        core_with(Default::default())
    }

    #[test]
    fn works_without_a_tokio_runtime() {
        // tokio's timer, like its network code, panics outside of a tokio runtime
        let sleep = async {
            tokio::time::sleep(Duration::from_millis(1)).await;
            Ok(5)
        };
        assert_eq!(futures_executor::block_on(core().run(sleep)).unwrap(), 5);

        let core = core();
        let login = core.server_settings("127.0.0.1:1".into());
        let e = futures_executor::block_on(login).unwrap_err();
        assert!(matches!(e, Error::Api(api::Error::Network(_))), "{e}");
    }

    #[test]
    fn dropping_the_future_stops_the_work() {
        let core = core();
        let alive = Arc::new(());
        let held = alive.clone();
        let work = core.run(async move {
            let _held = held;
            std::future::pending::<Result<()>>().await
        });
        futures_executor::block_on(async {
            let mut work = std::pin::pin!(work);
            // poll once, so that the task starts
            std::future::poll_fn(|cx| {
                assert!(work.as_mut().poll(cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            assert_eq!(Arc::strong_count(&alive), 2);
        });
        for _ in 0..1000 {
            if Arc::strong_count(&alive) == 1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("still running");
    }
}
