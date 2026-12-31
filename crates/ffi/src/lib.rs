//! UniFFI bindings exposing `zooslick-core` to Swift (iOS) and Kotlin (Android).
#![allow(unsafe_code)]

uniffi::setup_scaffolding!();

pub mod diffs;
pub mod handles;
pub mod listeners;
pub mod types;

use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll as TaskPoll},
};

use zooslick_core::{
    Account, CallProvider, Core, CreatedCall, Error, GifPage, GifProvider, PushNotice, PushSetup,
    PushState, SecretStore,
    content::{self, Block},
    gif_markdown,
    vm::{
        self, CHANNEL_COLORS, ChannelItem, ChannelLevel, CodePlayground, Completion, DraftId,
        EmojiSection, FileFilter, FilePage, Format, GroupRow, InviteRow, MessageScope, MoveScope,
        MyFiles, PersonRow, Poll, PollOption, Profile, ReportOption, STATUS_CHOICES, SearchFilter,
        SearchFilterKind, Section, ServerBoolSetting, SidebarFilter, SnippetRow, SwitcherRow,
        ThreadLevel, ThreadScope, ThreadState, TimeChoice, TimelineStart, TimelineTarget, Title,
        TodoList, UnreadOverview, UploadError, VersionRow, format_bytes, format_poll, format_todo,
        global_time, html_to_markdown, link_over_selection, local_timestamp, next_morning,
        time_choices, timezones, toggle_format,
    },
};

use crate::{
    handles::{FfiComposer, FfiMessageList, FfiRecentList, FfiThreadList, FfiTimeline},
    listeners::{
        AccountsListener, CancelToken, ChangesListener, ComposerListener, ConnectionListener,
        DraftsListener, MessageListListener, NoticesListener, RecentListener, RemindersListener,
        ScheduledListener, SidebarListener, Subscription, ThreadsListener, TimelineListener,
        TypingListener,
    },
    types::{
        FfiAccountSettings, FfiAppLink, FfiChannelDetails, FfiColorOption, FfiEdit,
        FfiInviteCapabilities, FfiInviteRole, FfiOpening, FfiPushState, FfiReactionRow,
        FfiSearchPage, FfiSearchQuery, FfiServerSettings, FfiTodoDraft,
    },
};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{message}")]
    Core { message: String },
    #[error("operation cancelled")]
    Cancelled,
    #[error("internal error: {message}")]
    Internal { message: String },
}

pub type FfiResult<T> = std::result::Result<T, FfiError>;

impl From<Error> for FfiError {
    fn from(e: Error) -> Self {
        Self::Core {
            message: e.message(),
        }
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for FfiError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Internal { message: e.reason }
    }
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unexpected panic".into()
    }
}

pub(crate) fn catch_sync<T>(f: impl FnOnce() -> FfiResult<T>) -> FfiResult<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(res) => res,
        Err(payload) => Err(FfiError::Internal {
            message: panic_message(payload),
        }),
    }
}

struct CatchUnwind<F>(F);

impl<F: Future> Future for CatchUnwind<F> {
    type Output = std::result::Result<F::Output, Box<dyn Any + Send>>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> TaskPoll<Self::Output> {
        let inner = unsafe { self.map_unchecked_mut(|s| &mut s.0) };
        match catch_unwind(AssertUnwindSafe(|| inner.poll(cx))) {
            Ok(TaskPoll::Pending) => TaskPoll::Pending,
            Ok(TaskPoll::Ready(val)) => TaskPoll::Ready(Ok(val)),
            Err(payload) => TaskPoll::Ready(Err(payload)),
        }
    }
}

pub(crate) async fn catch_async<T>(fut: impl Future<Output = FfiResult<T>>) -> FfiResult<T> {
    match CatchUnwind(fut).await {
        Ok(res) => res,
        Err(payload) => Err(FfiError::Internal {
            message: panic_message(payload),
        }),
    }
}

pub(crate) async fn catch_cancellable<T>(
    cancel: Option<Arc<CancelToken>>,
    fut: impl Future<Output = FfiResult<T>>,
) -> FfiResult<T> {
    let Some(token) = cancel else {
        return catch_async(fut).await;
    };
    tokio::select! {
        biased;
        () = token.cancelled() => Err(FfiError::Cancelled),
        res = catch_async(fut) => res,
    }
}

/// Platform key storage supplied by iOS (Keychain with app group) or Android (Keystore).
#[uniffi::export(with_foreign)]
pub trait SecretStoreCallback: Send + Sync {
    fn get(&self, key: String) -> FfiResult<Option<Vec<u8>>>;
    fn set(&self, key: String, value: Vec<u8>) -> FfiResult<()>;
    fn delete(&self, key: String) -> FfiResult<()>;
}

struct SecretBridge(Arc<dyn SecretStoreCallback>);

impl SecretStore for SecretBridge {
    fn get(&self, key: String) -> zooslick_core::Result<Option<Vec<u8>>> {
        self.0.get(key).map_err(|e| Error::Secret(e.to_string()))
    }

    fn set(&self, key: String, value: Vec<u8>) -> zooslick_core::Result<()> {
        self.0
            .set(key, value)
            .map_err(|e| Error::Secret(e.to_string()))
    }

    fn delete(&self, key: String) -> zooslick_core::Result<()> {
        self.0.delete(key).map_err(|e| Error::Secret(e.to_string()))
    }
}

/// Opens a notification without a [`ZooslickCore`], so in an extension too.
#[uniffi::export]
pub fn open_push_notice(
    secrets: Arc<dyn SecretStoreCallback>,
    push_key_id: u32,
    encrypted_data: String,
) -> FfiResult<PushNotice> {
    catch_sync(|| {
        let secrets = SecretBridge(secrets);
        Ok(zooslick_core::open_push_notice(
            &secrets,
            push_key_id,
            &encrypted_data,
        )?)
    })
}

/// Shared Zooslick core exposed to Swift and Kotlin.
#[derive(uniffi::Object)]
pub struct ZooslickCore {
    core: Arc<Core>,
}

#[uniffi::export]
impl ZooslickCore {
    #[uniffi::constructor]
    pub fn new(
        database_path: String,
        image_cache_dir: Option<String>,
        secrets: Arc<dyn SecretStoreCallback>,
    ) -> FfiResult<Arc<Self>> {
        catch_sync(|| {
            let mut core = Core::new(Path::new(&database_path), Arc::new(SecretBridge(secrets)))?;
            if let Some(dir) = image_cache_dir {
                core = core.with_image_cache(PathBuf::from(dir));
            }
            Ok(Arc::new(Self {
                core: Arc::new(core),
            }))
        })
    }

    /// For a share extension: knows the accounts of the app, but not what waits there.
    #[uniffi::constructor]
    pub fn for_sharing(
        database_path: String,
        secrets: Arc<dyn SecretStoreCallback>,
    ) -> FfiResult<Arc<Self>> {
        catch_sync(|| {
            let secrets = Arc::new(SecretBridge(secrets));
            let core = Core::for_sharing(Path::new(&database_path), secrets)?;
            Ok(Arc::new(Self {
                core: Arc::new(core),
            }))
        })
    }

    // --- Auth & accounts ---

    pub async fn server_settings(
        &self,
        address: String,
        cancel: Option<Arc<CancelToken>>,
    ) -> FfiResult<FfiServerSettings> {
        let core = self.core.clone();
        catch_cancellable(cancel, async move {
            Ok(core.server_settings(address).await?.into())
        })
        .await
    }

    pub async fn login_password(
        &self,
        address: String,
        username: String,
        password: String,
        cancel: Option<Arc<CancelToken>>,
    ) -> FfiResult<Account> {
        let core = self.core.clone();
        catch_cancellable(cancel, async move {
            Ok(core.login_password(address, username, password).await?)
        })
        .await
    }

    pub async fn start_browser_login(
        &self,
        address: String,
        login_url: String,
        cancel: Option<Arc<CancelToken>>,
    ) -> FfiResult<String> {
        let core = self.core.clone();
        catch_cancellable(cancel, async move {
            Ok(core.start_browser_login(address, login_url).await?.into())
        })
        .await
    }

    pub fn finish_browser_login(&self, link: String) -> FfiResult<Account> {
        catch_sync(|| Ok(self.core.finish_browser_login(&link)?))
    }

    pub fn accounts(&self) -> FfiResult<Vec<Account>> {
        catch_sync(|| Ok(self.core.accounts()?))
    }

    pub fn remove_account(&self, account_id: i64) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.remove_account(account_id)?))
    }

    pub fn subscribe_accounts(
        &self,
        listener: Arc<dyn AccountsListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.account_rows()?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(diffs) = rx.recv().await {
                        listener.on_diffs(diffs.into_iter().map(Into::into).collect());
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    // --- Connection & lifecycle ---

    pub fn connect(
        &self,
        account_id: i64,
        listener: Arc<dyn ConnectionListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.connect(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(state) = rx.recv().await {
                        listener.on_state(state);
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub fn disconnect(&self, account_id: i64) {
        let _ = catch_sync(|| {
            self.core.disconnect(account_id);
            Ok(())
        });
    }

    pub fn wake(&self) {
        let _ = catch_sync(|| {
            self.core.wake();
            Ok(())
        });
    }

    pub fn set_suspended(&self, suspended: bool) {
        let _ = catch_sync(|| {
            self.core.set_suspended(suspended);
            Ok(())
        });
    }

    /// Until nothing is on its way any more. Says why the last message was not sent.
    pub async fn finish_sending(&self, account_id: i64) -> FfiResult<Option<String>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.finish_sending(account_id).await?) }).await
    }

    pub fn person_is_here(&self) {
        let _ = catch_sync(|| {
            self.core.person_is_here();
            Ok(())
        });
    }

    pub fn subscribe_changes(
        &self,
        account_id: i64,
        listener: Arc<dyn ChangesListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.changes(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while rx.recv().await.is_ok() {
                        listener.on_change();
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub fn subscribe_notices(
        &self,
        listener: Arc<dyn NoticesListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.notices();
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(notice) = rx.recv().await {
                        listener.on_notice(notice);
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub fn pause_notifications(&self, until: Option<i64>) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.pause_notifications(until)?))
    }

    pub fn notifications_paused(&self) -> FfiResult<Option<i64>> {
        catch_sync(|| Ok(self.core.notifications_paused()?))
    }

    pub async fn place_of(&self, account_id: i64, message_id: u64) -> FfiResult<TimelineTarget> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.place_of(account_id, message_id).await?) }).await
    }

    /// Answers a message from its notification. Says why the answer was not sent.
    pub async fn reply(
        &self,
        account_id: i64,
        message_id: u64,
        text: String,
    ) -> FfiResult<Option<String>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.reply(account_id, message_id, text).await?) }).await
    }

    /// Those of the messages whose notifications can go.
    pub fn no_longer_unread(&self, account_id: i64, message_ids: Vec<u64>) -> FfiResult<Vec<u64>> {
        catch_sync(|| Ok(self.core.no_longer_unread(account_id, message_ids)?))
    }

    pub fn set_push_setup(&self, setup: Option<PushSetup>) {
        let _ = catch_sync(|| {
            self.core.set_push_setup(setup);
            Ok(())
        });
    }

    /// Whether the account's server sends notifications to this device, in words.
    pub fn push_state(&self, account_id: i64) -> FfiResult<FfiPushState> {
        catch_sync(|| {
            let state = self.core.push_state(account_id)?;
            Ok(FfiPushState {
                is_on: state == PushState::On,
                message: state.message().into(),
            })
        })
    }

    pub async fn send_test_push(&self, account_id: i64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.send_test_push(account_id).await?) }).await
    }

    // --- Device & account settings storage ---

    pub fn setting(&self, key: String) -> FfiResult<Option<String>> {
        catch_sync(|| Ok(self.core.setting(&key)?))
    }

    pub fn set_setting(&self, key: String, value: String) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.set_setting(&key, &value)?))
    }

    pub fn account_setting(&self, account_id: i64, key: String) -> FfiResult<Option<String>> {
        catch_sync(|| Ok(self.core.account_setting(account_id, &key)?))
    }

    pub fn set_account_setting(
        &self,
        account_id: i64,
        key: String,
        value: String,
    ) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.set_account_setting(account_id, &key, &value)?))
    }

    // --- Sidebar & switcher & unreads ---

    pub fn subscribe_sidebar(
        &self,
        account_id: i64,
        listener: Arc<dyn SidebarListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.sidebar(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(diffs) = rx.recv().await {
                        listener.on_diffs(diffs.into_iter().map(Into::into).collect());
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    /// Only the direct messages, whatever the filter of the sidebar hides.
    pub fn subscribe_direct_messages(
        &self,
        account_id: i64,
        listener: Arc<dyn SidebarListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.direct_messages(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(diffs) = rx.recv().await {
                        listener.on_diffs(diffs.into_iter().map(Into::into).collect());
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub fn set_sidebar_filter(&self, account_id: i64, filter: SidebarFilter) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.set_sidebar_filter(account_id, filter)?))
    }

    pub fn collapse_section(
        &self,
        account_id: i64,
        section: Section,
        is_collapsed: bool,
    ) -> FfiResult<()> {
        catch_sync(|| {
            Ok(self
                .core
                .collapse_section(account_id, &section, is_collapsed)?)
        })
    }

    pub fn find_places(&self, account_id: i64, query: String) -> FfiResult<Vec<SwitcherRow>> {
        catch_sync(|| Ok(self.core.find_places(account_id, &query)?))
    }

    pub fn unreads(&self, account_id: i64) -> FfiResult<UnreadOverview> {
        catch_sync(|| Ok(self.core.unreads(account_id)?))
    }

    pub fn open_recent_conversations(
        &self,
        account_id: i64,
        listener: Arc<dyn RecentListener>,
    ) -> FfiResult<Arc<FfiRecentList>> {
        catch_sync(|| {
            let list = self.core.recent_conversations(account_id)?;
            Ok(FfiRecentList::new(
                &self.core.runtime_handle(),
                list,
                listener,
            ))
        })
    }

    /// All direct messages with what was written last.
    pub fn open_recent_dms(
        &self,
        account_id: i64,
        listener: Arc<dyn RecentListener>,
    ) -> FfiResult<Arc<FfiRecentList>> {
        catch_sync(|| {
            let list = self.core.recent_dms(account_id)?;
            Ok(FfiRecentList::new(
                &self.core.runtime_handle(),
                list,
                listener,
            ))
        })
    }

    // --- Timelines, threads, message lists, composer ---

    pub fn open_timeline(
        &self,
        account_id: i64,
        target: TimelineTarget,
        start: TimelineStart,
        listener: Arc<dyn TimelineListener>,
        typing: Option<Arc<dyn TypingListener>>,
    ) -> FfiResult<Arc<FfiTimeline>> {
        catch_sync(|| {
            let timeline = self.core.timeline(account_id, target, start)?;
            Ok(FfiTimeline::new(
                self.core.runtime_handle(),
                timeline,
                listener,
                typing,
            ))
        })
    }

    pub fn open_composer(
        &self,
        account_id: i64,
        target: TimelineTarget,
        listener: Arc<dyn ComposerListener>,
    ) -> FfiResult<Arc<FfiComposer>> {
        catch_sync(|| {
            let composer = self.core.composer(account_id, target)?;
            Ok(FfiComposer::new(
                &self.core.runtime_handle(),
                composer,
                listener,
            ))
        })
    }

    pub fn open_threads(
        &self,
        account_id: i64,
        scope: ThreadScope,
        listener: Arc<dyn ThreadsListener>,
    ) -> FfiResult<Arc<FfiThreadList>> {
        catch_sync(|| {
            let list = self.core.threads(account_id, scope)?;
            Ok(FfiThreadList::new(
                &self.core.runtime_handle(),
                list,
                listener,
            ))
        })
    }

    pub fn open_message_list(
        &self,
        account_id: i64,
        scope: MessageScope,
        listener: Arc<dyn MessageListListener>,
    ) -> FfiResult<Arc<FfiMessageList>> {
        catch_sync(|| {
            let list = self.core.message_list(account_id, scope)?;
            Ok(FfiMessageList::new(
                &self.core.runtime_handle(),
                list,
                listener,
            ))
        })
    }

    // --- Outbox & message actions ---

    pub fn send_message(
        &self,
        account_id: i64,
        target: TimelineTarget,
        text: String,
    ) -> FfiResult<i64> {
        catch_sync(|| Ok(self.core.send_message(account_id, target, text)?))
    }

    pub fn resend_message(&self, account_id: i64, local_id: i64) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.resend_message(account_id, local_id)?))
    }

    pub fn send_in_channel(&self, account_id: i64, local_id: i64) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.send_in_channel(account_id, local_id)?))
    }

    pub fn discard_message(&self, account_id: i64, local_id: i64) -> FfiResult<Option<String>> {
        catch_sync(|| Ok(self.core.discard_message(account_id, local_id)?))
    }

    pub fn title(&self, account_id: i64, target: TimelineTarget) -> FfiResult<Title> {
        catch_sync(|| Ok(self.core.title(account_id, &target)?))
    }

    pub async fn toggle_reaction(
        &self,
        account_id: i64,
        message_id: u64,
        reaction: FfiReactionRow,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .toggle_reaction(account_id, message_id, reaction.into())
                .await?)
        })
        .await
    }

    pub async fn add_reaction(
        &self,
        account_id: i64,
        message_id: u64,
        name: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.add_reaction(account_id, message_id, name).await?) }).await
    }

    pub async fn message_source(&self, account_id: i64, message_id: u64) -> FfiResult<String> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.message_source(account_id, message_id).await?) }).await
    }

    pub async fn edit_message(
        &self,
        account_id: i64,
        message_id: u64,
        text: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.edit_message(account_id, message_id, text).await?) }).await
    }

    pub async fn delete_message(&self, account_id: i64, message_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.delete_message(account_id, message_id).await?) }).await
    }

    pub async fn star_message(
        &self,
        account_id: i64,
        message_id: u64,
        star: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.star_message(account_id, message_id, star).await?) }).await
    }

    pub async fn collapse_message(
        &self,
        account_id: i64,
        message_id: u64,
        collapse: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .collapse_message(account_id, message_id, collapse)
                .await?)
        })
        .await
    }

    pub async fn hide_previews(
        &self,
        account_id: i64,
        message_id: u64,
        hide: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.hide_previews(account_id, message_id, hide).await?) })
            .await
    }

    pub async fn move_message(
        &self,
        account_id: i64,
        message_id: u64,
        channel_id: u64,
        topic: String,
        scope: MoveScope,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .move_message(account_id, message_id, channel_id, topic, scope)
                .await?)
        })
        .await
    }

    pub async fn thread_names(&self, account_id: i64, channel_id: u64) -> FfiResult<Vec<String>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.thread_names(account_id, channel_id).await?) }).await
    }

    pub fn report_options(&self, account_id: i64) -> FfiResult<Vec<ReportOption>> {
        catch_sync(|| Ok(self.core.report_options(account_id)?))
    }

    pub async fn report_message(
        &self,
        account_id: i64,
        message_id: u64,
        reason: String,
        text: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .report_message(account_id, message_id, reason, text)
                .await?)
        })
        .await
    }

    pub async fn mark_unread_from(
        &self,
        account_id: i64,
        target: TimelineTarget,
        message_id: u64,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .mark_unread_from(account_id, target, message_id)
                .await?)
        })
        .await
    }

    pub fn code_playgrounds(
        &self,
        account_id: i64,
        language: String,
        code: String,
    ) -> FfiResult<Vec<CodePlayground>> {
        catch_sync(|| Ok(self.core.code_playgrounds(account_id, &language, &code)?))
    }

    pub fn can_summarize_topics(&self, account_id: i64) -> FfiResult<bool> {
        catch_sync(|| Ok(self.core.can_summarize_topics(account_id)?))
    }

    pub async fn summarize_thread(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
    ) -> FfiResult<Vec<Block>> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .summarize_thread(account_id, channel_id, &topic)
                .await?)
        })
        .await
    }

    pub async fn mark_read(
        &self,
        account_id: i64,
        target: Option<TimelineTarget>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.mark_read(account_id, target).await?) }).await
    }

    pub async fn mark_topic_read(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.mark_topic_read(account_id, channel_id, topic).await?) })
            .await
    }

    pub async fn mark_dms_read(&self, account_id: i64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.mark_dms_read(account_id).await?) }).await
    }

    pub async fn open_link(&self, account_id: i64, url: String) -> FfiResult<FfiOpening> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.open_link(account_id, url).await?.into()) }).await
    }

    /// For a link that the system gave to the app. `None` if it leads nowhere.
    pub async fn open_app_link(&self, link: String) -> FfiResult<Option<FfiAppLink>> {
        let core = self.core.clone();
        catch_async(async move {
            let found = core.open_app_link(link).await?;
            Ok(found.map(|(account_id, opening)| FfiAppLink {
                account_id,
                opening: opening.into(),
            }))
        })
        .await
    }

    pub fn conversation_link(&self, account_id: i64, target: TimelineTarget) -> FfiResult<String> {
        catch_sync(|| Ok(self.core.conversation_link(account_id, &target)?))
    }

    pub fn message_link(
        &self,
        account_id: i64,
        target: TimelineTarget,
        message_id: u64,
    ) -> FfiResult<String> {
        catch_sync(|| Ok(self.core.message_link(account_id, &target, message_id)?))
    }

    pub async fn readers(&self, account_id: i64, message_id: u64) -> FfiResult<Vec<PersonRow>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.readers(account_id, message_id).await?) }).await
    }

    pub async fn message_versions(
        &self,
        account_id: i64,
        message_id: u64,
    ) -> FfiResult<Vec<VersionRow>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.message_versions(account_id, message_id).await?) }).await
    }

    // --- Thread actions ---

    pub fn thread_state(
        &self,
        account_id: i64,
        target: TimelineTarget,
    ) -> FfiResult<Option<ThreadState>> {
        catch_sync(|| Ok(self.core.thread_state(account_id, &target)?))
    }

    pub async fn set_thread_level(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        level: ThreadLevel,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .set_thread_level(account_id, channel_id, topic, level)
                .await?)
        })
        .await
    }

    pub async fn resolve_thread(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        resolved: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .resolve_thread(account_id, channel_id, topic, resolved)
                .await?)
        })
        .await
    }

    pub async fn rename_thread(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
        new_name: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .rename_thread(account_id, channel_id, topic, new_name)
                .await?)
        })
        .await
    }

    // --- Polls & to-do lists ---

    pub async fn vote(
        &self,
        account_id: i64,
        message_id: u64,
        option: PollOption,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.vote(account_id, message_id, option).await?) }).await
    }

    pub async fn add_poll_option(
        &self,
        account_id: i64,
        message_id: u64,
        poll: Poll,
        option: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .add_poll_option(account_id, message_id, &poll, &option)
                .await?)
        })
        .await
    }

    pub async fn change_poll_question(
        &self,
        account_id: i64,
        message_id: u64,
        question: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .change_poll_question(account_id, message_id, &question)
                .await?)
        })
        .await
    }

    pub async fn toggle_todo(
        &self,
        account_id: i64,
        message_id: u64,
        task_key: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.toggle_todo(account_id, message_id, task_key).await?) })
            .await
    }

    pub async fn add_todo_task(
        &self,
        account_id: i64,
        message_id: u64,
        todo: TodoList,
        task: String,
        desc: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .add_todo_task(account_id, message_id, &todo, &task, &desc)
                .await?)
        })
        .await
    }

    pub async fn change_todo_title(
        &self,
        account_id: i64,
        message_id: u64,
        title: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .change_todo_title(account_id, message_id, &title)
                .await?)
        })
        .await
    }

    // --- Search ---

    pub async fn search(
        &self,
        account_id: i64,
        query: FfiSearchQuery,
        before: Option<u64>,
        cancel: Option<Arc<CancelToken>>,
    ) -> FfiResult<FfiSearchPage> {
        let core = self.core.clone();
        catch_cancellable(cancel, async move {
            Ok(core.search(account_id, &query.into(), before).await?.into())
        })
        .await
    }

    pub fn recent_searches(&self, account_id: i64) -> FfiResult<Vec<String>> {
        catch_sync(|| Ok(self.core.recent_searches(account_id)?))
    }

    pub fn forget_searches(&self, account_id: i64) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.forget_searches(account_id)?))
    }

    pub fn with_search_filter(
        &self,
        account_id: i64,
        text: String,
        filter: SearchFilter,
    ) -> FfiResult<String> {
        catch_sync(|| Ok(self.core.with_search_filter(account_id, &text, &filter)?))
    }

    // --- Drafts, scheduled messages, reminders ---

    pub fn subscribe_drafts(
        &self,
        account_id: i64,
        listener: Arc<dyn DraftsListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.drafts(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(diffs) = rx.recv().await {
                        listener.on_diffs(diffs.into_iter().map(Into::into).collect());
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub fn delete_draft(&self, account_id: i64, id: DraftId) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.delete_draft(account_id, &id)?))
    }

    pub fn subscribe_scheduled(
        &self,
        account_id: i64,
        listener: Arc<dyn ScheduledListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.scheduled_messages(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(diffs) = rx.recv().await {
                        listener.on_diffs(diffs.into_iter().map(Into::into).collect());
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub async fn reschedule(&self, account_id: i64, id: u64, deliver_at: i64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.reschedule(account_id, id, deliver_at).await?) }).await
    }

    pub async fn delete_scheduled(&self, account_id: i64, id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.delete_scheduled(account_id, id).await?) }).await
    }

    pub fn subscribe_reminders(
        &self,
        account_id: i64,
        listener: Arc<dyn RemindersListener>,
    ) -> FfiResult<Arc<Subscription>> {
        catch_sync(|| {
            let rx = self.core.reminders(account_id)?;
            Ok(Subscription::spawn(
                &self.core.runtime_handle(),
                async move {
                    while let Ok(diffs) = rx.recv().await {
                        listener.on_diffs(diffs.into_iter().map(Into::into).collect());
                    }
                    listener.on_closed();
                },
            ))
        })
    }

    pub async fn remind(&self, account_id: i64, message_id: u64, deliver_at: i64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.remind(account_id, message_id, deliver_at).await?) }).await
    }

    pub async fn delete_reminder(&self, account_id: i64, id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.delete_reminder(account_id, id).await?) }).await
    }

    pub async fn find_message(
        &self,
        account_id: i64,
        message_id: u64,
    ) -> FfiResult<TimelineTarget> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.find_message(account_id, message_id).await?) }).await
    }

    // --- Channels ---

    pub fn find_channels(&self, account_id: i64, query: String) -> FfiResult<Vec<ChannelItem>> {
        catch_sync(|| Ok(self.core.find_channels(account_id, &query)?))
    }

    pub fn channel_details(
        &self,
        account_id: i64,
        channel_id: u64,
    ) -> FfiResult<FfiChannelDetails> {
        catch_sync(|| Ok(self.core.channel_details(account_id, channel_id)?.into()))
    }

    pub fn cannot_create_channel(
        &self,
        account_id: i64,
        is_private: bool,
    ) -> FfiResult<Option<String>> {
        catch_sync(|| Ok(self.core.cannot_create_channel(account_id, is_private)?))
    }

    pub async fn create_channel(
        &self,
        account_id: i64,
        name: String,
        description: String,
        is_private: bool,
    ) -> FfiResult<u64> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .create_channel(account_id, &name, &description, is_private)
                .await?)
        })
        .await
    }

    pub async fn edit_channel(
        &self,
        account_id: i64,
        channel_id: u64,
        name: String,
        description: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .edit_channel(account_id, channel_id, &name, &description)
                .await?)
        })
        .await
    }

    pub async fn set_channel_private(
        &self,
        account_id: i64,
        channel_id: u64,
        is_private: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .set_channel_private(account_id, channel_id, is_private)
                .await?)
        })
        .await
    }

    pub async fn archive_channel(&self, account_id: i64, channel_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.archive_channel(account_id, channel_id).await?) }).await
    }

    pub async fn join_channel(&self, account_id: i64, channel_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.join_channel(account_id, channel_id).await?) }).await
    }

    pub async fn leave_channel(&self, account_id: i64, channel_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.leave_channel(account_id, channel_id).await?) }).await
    }

    pub async fn add_members(
        &self,
        account_id: i64,
        channel_id: u64,
        user_ids: Vec<u64>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.add_members(account_id, channel_id, user_ids).await?) })
            .await
    }

    pub async fn remove_members(
        &self,
        account_id: i64,
        channel_id: u64,
        user_ids: Vec<u64>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .remove_members(account_id, channel_id, user_ids)
                .await?)
        })
        .await
    }

    pub async fn star_channel(
        &self,
        account_id: i64,
        channel_id: u64,
        star: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.star_channel(account_id, channel_id, star).await?) }).await
    }

    pub async fn set_channel_muted(
        &self,
        account_id: i64,
        channel_id: u64,
        muted: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .set_channel_muted(account_id, channel_id, muted)
                .await?)
        })
        .await
    }

    pub async fn set_channel_color(
        &self,
        account_id: i64,
        channel_id: u64,
        color: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .set_channel_color(account_id, channel_id, color)
                .await?)
        })
        .await
    }

    pub async fn set_channel_level(
        &self,
        account_id: i64,
        channel_id: u64,
        level: ChannelLevel,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .set_channel_level(account_id, channel_id, level)
                .await?)
        })
        .await
    }

    // --- People, groups & invites ---

    pub fn profile(&self, account_id: i64, user_id: u64) -> FfiResult<Profile> {
        catch_sync(|| Ok(self.core.profile(account_id, user_id)?))
    }

    pub fn me(&self, account_id: i64) -> FfiResult<PersonRow> {
        catch_sync(|| Ok(self.core.me(account_id)?))
    }

    pub fn people_among(
        &self,
        account_id: i64,
        ids: Vec<u64>,
        query: String,
    ) -> FfiResult<Vec<PersonRow>> {
        catch_sync(|| Ok(self.core.people_among(account_id, &ids, &query)?))
    }

    pub fn people_beside(
        &self,
        account_id: i64,
        except: Vec<u64>,
        query: String,
    ) -> FfiResult<Vec<PersonRow>> {
        catch_sync(|| Ok(self.core.people_beside(account_id, &except, &query)?))
    }

    pub fn find_groups(&self, account_id: i64, query: String) -> FfiResult<Vec<GroupRow>> {
        catch_sync(|| Ok(self.core.find_groups(account_id, &query)?))
    }

    pub fn dm_with(&self, account_id: i64, user_ids: Vec<u64>) -> FfiResult<TimelineTarget> {
        catch_sync(|| Ok(self.core.dm_with(account_id, user_ids)?))
    }

    pub async fn set_status(
        &self,
        account_id: i64,
        text: String,
        emoji: Option<String>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.set_status(account_id, &text, emoji).await?) }).await
    }

    pub async fn set_invisible(&self, account_id: i64, is_invisible: bool) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.set_invisible(account_id, is_invisible).await?) }).await
    }

    pub async fn mute_person(&self, account_id: i64, user_id: u64, mute: bool) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.mute_person(account_id, user_id, mute).await?) }).await
    }

    pub fn can_create_group(&self, account_id: i64) -> FfiResult<bool> {
        catch_sync(|| Ok(self.core.can_create_group(account_id)?))
    }

    pub async fn create_group(
        &self,
        account_id: i64,
        name: String,
        description: String,
        members: Vec<u64>,
    ) -> FfiResult<u64> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .create_group(account_id, &name, &description, members)
                .await?)
        })
        .await
    }

    pub async fn edit_group(
        &self,
        account_id: i64,
        group_id: u64,
        name: String,
        description: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .edit_group(account_id, group_id, &name, &description)
                .await?)
        })
        .await
    }

    pub async fn join_group(&self, account_id: i64, group_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.join_group(account_id, group_id).await?) }).await
    }

    pub async fn leave_group(&self, account_id: i64, group_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.leave_group(account_id, group_id).await?) }).await
    }

    pub async fn add_group_members(
        &self,
        account_id: i64,
        group_id: u64,
        user_ids: Vec<u64>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .add_group_members(account_id, group_id, user_ids)
                .await?)
        })
        .await
    }

    pub async fn remove_group_members(
        &self,
        account_id: i64,
        group_id: u64,
        user_ids: Vec<u64>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .remove_group_members(account_id, group_id, user_ids)
                .await?)
        })
        .await
    }

    pub async fn deactivate_group(&self, account_id: i64, group_id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.deactivate_group(account_id, group_id).await?) }).await
    }

    pub fn invite_capabilities(&self, account_id: i64) -> FfiResult<FfiInviteCapabilities> {
        catch_sync(|| Ok(self.core.invite_capabilities(account_id)?.into()))
    }

    pub async fn invites(&self, account_id: i64) -> FfiResult<Vec<InviteRow>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.invites(account_id).await?) }).await
    }

    pub async fn invite_by_email(
        &self,
        account_id: i64,
        emails: String,
        role: FfiInviteRole,
        expires_in_minutes: Option<u64>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .invite_by_email(account_id, &emails, role.into(), Some(expires_in_minutes))
                .await?)
        })
        .await
    }

    pub async fn create_invite_link(
        &self,
        account_id: i64,
        role: FfiInviteRole,
        expires_in_minutes: Option<u64>,
    ) -> FfiResult<String> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .create_invite_link(account_id, role.into(), Some(expires_in_minutes))
                .await?)
        })
        .await
    }

    pub async fn revoke_invite(
        &self,
        account_id: i64,
        id: u64,
        is_multiuse: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.revoke_invite(account_id, id, is_multiuse).await?) }).await
    }

    pub fn organization_settings_url(&self, account_id: i64) -> FfiResult<String> {
        catch_sync(|| Ok(self.core.organization_settings_url(account_id)?))
    }

    // --- Emoji, GIFs, calls, snippets, files, images ---

    pub fn emoji_sections(&self, account_id: i64) -> FfiResult<Vec<EmojiSection>> {
        catch_sync(|| Ok(self.core.emoji_sections(account_id)?))
    }

    pub fn frequent_emoji(&self, account_id: i64, limit: u32) -> FfiResult<Vec<Completion>> {
        catch_sync(|| Ok(self.core.frequent_emoji(account_id, limit)?))
    }

    pub fn find_emoji(
        &self,
        account_id: i64,
        query: String,
        limit: u32,
    ) -> FfiResult<Vec<Completion>> {
        catch_sync(|| Ok(self.core.find_emoji(account_id, &query, limit)?))
    }

    pub fn can_add_emoji(&self, account_id: i64) -> FfiResult<bool> {
        catch_sync(|| Ok(self.core.can_add_emoji(account_id)?))
    }

    pub async fn add_emoji(
        &self,
        account_id: i64,
        name: String,
        picture: Vec<u8>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.add_emoji(account_id, &name, picture).await?) }).await
    }

    pub async fn remove_emoji(&self, account_id: i64, name: String) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.remove_emoji(account_id, name).await?) }).await
    }

    pub fn gif_providers(&self, account_id: i64) -> FfiResult<Vec<GifProvider>> {
        catch_sync(|| Ok(self.core.gif_providers(account_id)?))
    }

    pub async fn search_gifs(
        &self,
        account_id: i64,
        provider: GifProvider,
        query: String,
        cursor: Option<String>,
    ) -> FfiResult<GifPage> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .search_gifs(account_id, provider, query, cursor)
                .await?)
        })
        .await
    }

    /// Markdown for the composer. `selection` is what the person selected, if not all.
    pub async fn quote(
        &self,
        account_id: i64,
        message_id: u64,
        selection: Option<String>,
    ) -> FfiResult<String> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.quote(account_id, message_id, selection).await?) }).await
    }

    /// The comment can be empty.
    pub async fn forward(
        &self,
        account_id: i64,
        message_id: u64,
        selection: Option<String>,
        comment: String,
        to: TimelineTarget,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .forward(account_id, message_id, selection, &comment, to)
                .await?)
        })
        .await
    }

    /// The first message since then, or the very first one without a time.
    pub async fn message_at(
        &self,
        account_id: i64,
        target: TimelineTarget,
        time: Option<i64>,
    ) -> FfiResult<Option<u64>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.message_at(account_id, &target, time).await?) }).await
    }

    pub async fn channel_members(&self, account_id: i64, channel_id: u64) -> FfiResult<Vec<u64>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.channel_members(account_id, channel_id).await?) }).await
    }

    /// Fails with the reason if a channel cannot have this name.
    pub fn check_channel_name(
        &self,
        account_id: i64,
        channel_id: Option<u64>,
        name: String,
    ) -> FfiResult<()> {
        catch_sync(|| {
            Ok(self
                .core
                .check_channel_name(account_id, channel_id, &name)?)
        })
    }

    /// Fails with the reason if a group cannot have this name.
    pub fn check_group_name(
        &self,
        account_id: i64,
        group_id: Option<u64>,
        name: String,
    ) -> FfiResult<()> {
        catch_sync(|| Ok(self.core.check_group_name(account_id, group_id, &name)?))
    }

    /// The name as Zulip writes it.
    pub fn check_emoji_name(&self, account_id: i64, name: String) -> FfiResult<String> {
        catch_sync(|| Ok(self.core.check_emoji_name(account_id, &name)?))
    }

    pub fn can_remove_emoji(&self, account_id: i64, name: String) -> FfiResult<bool> {
        catch_sync(|| Ok(self.core.can_remove_emoji(account_id, &name)?))
    }

    /// For the order of emoji in pickers. Reactions count by themselves.
    pub fn emoji_picked(&self, account_id: i64, name: String) -> FfiResult<()> {
        catch_sync(|| {
            self.core.emoji_picked(account_id, &name);
            Ok(())
        })
    }

    pub async fn create_call(&self, account_id: i64, room_name: String) -> FfiResult<CreatedCall> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.create_call(account_id, room_name).await?) }).await
    }

    pub fn saved_snippets(&self, account_id: i64) -> FfiResult<Vec<SnippetRow>> {
        catch_sync(|| Ok(self.core.saved_snippets(account_id)?))
    }

    pub async fn create_saved_snippet(
        &self,
        account_id: i64,
        title: String,
        content: String,
    ) -> FfiResult<u64> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .create_saved_snippet(account_id, &title, &content)
                .await?)
        })
        .await
    }

    pub async fn edit_saved_snippet(
        &self,
        account_id: i64,
        id: u64,
        title: String,
        content: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .edit_saved_snippet(account_id, id, &title, &content)
                .await?)
        })
        .await
    }

    pub async fn delete_saved_snippet(&self, account_id: i64, id: u64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.delete_saved_snippet(account_id, id).await?) }).await
    }

    pub async fn conversation_files(
        &self,
        account_id: i64,
        target: TimelineTarget,
        filter: FileFilter,
        before: Option<u64>,
    ) -> FfiResult<FilePage> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .conversation_files(account_id, target, filter, before)
                .await?)
        })
        .await
    }

    pub async fn my_files(&self, account_id: i64) -> FfiResult<MyFiles> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.my_files(account_id).await?) }).await
    }

    pub async fn delete_file(
        &self,
        account_id: i64,
        attachment_id: u64,
        upload_path: Option<String>,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .delete_file(account_id, attachment_id, upload_path)
                .await?)
        })
        .await
    }

    pub async fn image(&self, account_id: i64, url: String) -> FfiResult<Vec<u8>> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.image(account_id, url).await?) }).await
    }

    // --- Account settings ---

    pub fn account_settings(&self, account_id: i64) -> FfiResult<FfiAccountSettings> {
        catch_sync(|| Ok(self.core.account_settings(account_id)?.into()))
    }

    pub async fn set_full_name(&self, account_id: i64, full_name: String) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.set_full_name(account_id, full_name).await?) }).await
    }

    pub async fn upload_avatar(
        &self,
        account_id: i64,
        filename: String,
        data: Vec<u8>,
    ) -> FfiResult<String> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.upload_avatar(account_id, filename, data).await?) }).await
    }

    pub async fn delete_avatar(&self, account_id: i64) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.delete_avatar(account_id).await?) }).await
    }

    pub async fn change_password(
        &self,
        account_id: i64,
        old_password: String,
        new_password: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .change_password(account_id, old_password, new_password)
                .await?)
        })
        .await
    }

    pub async fn set_timezone(&self, account_id: i64, timezone: String) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.set_timezone(account_id, timezone).await?) }).await
    }

    pub async fn set_profile_field(
        &self,
        account_id: i64,
        field_id: u64,
        value: String,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.set_profile_field(account_id, field_id, value).await?) })
            .await
    }

    pub async fn add_alert_word(&self, account_id: i64, word: String) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.add_alert_word(account_id, word).await?) }).await
    }

    pub async fn remove_alert_word(&self, account_id: i64, word: String) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move { Ok(core.remove_alert_word(account_id, word).await?) }).await
    }

    pub async fn set_server_bool_setting(
        &self,
        account_id: i64,
        setting: ServerBoolSetting,
        value: bool,
    ) -> FfiResult<()> {
        let core = self.core.clone();
        catch_async(async move {
            Ok(core
                .set_server_bool_setting(account_id, setting, value)
                .await?)
        })
        .await
    }
}

// --- Pure helper functions exported to Swift and Kotlin ---

#[uniffi::export]
pub fn format_poll_markdown(question: String, options: Vec<String>) -> Option<String> {
    format_poll(&question, &options)
}

#[uniffi::export]
pub fn format_todo_markdown(title: String, tasks: Vec<FfiTodoDraft>) -> Option<String> {
    let pairs: Vec<_> = tasks.into_iter().map(|t| (t.task, t.desc)).collect();
    format_todo(&title, &pairs)
}

#[uniffi::export]
pub fn toggle_format_edit(text: String, start: u32, end: u32, format: Format) -> FfiEdit {
    toggle_format(&text, start as usize, end as usize, format).into()
}

#[uniffi::export]
pub fn link_over_selection_edit(
    text: String,
    start: u32,
    end: u32,
    pasted: String,
) -> Option<FfiEdit> {
    link_over_selection(&text, start as usize, end as usize, &pasted).map(Into::into)
}

#[uniffi::export]
pub fn html_to_markdown_text(html: String) -> Option<String> {
    html_to_markdown(&html)
}

#[uniffi::export]
pub fn global_time_markdown(timestamp: i64) -> String {
    global_time(timestamp)
}

#[uniffi::export]
pub fn gif_markdown_text(url: String) -> String {
    gif_markdown(&url)
}

/// Why an upload failed.
#[uniffi::export]
pub fn upload_error_text(error: UploadError) -> String {
    error.message()
}

#[uniffi::export]
pub fn call_provider_name(provider: CallProvider) -> String {
    provider.name().to_owned()
}

#[uniffi::export]
pub fn gif_provider_name(provider: GifProvider) -> String {
    provider.name().to_owned()
}

/// A status that people often use.
#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiStatusChoice {
    pub text: String,
    /// Its name.
    pub emoji: String,
}

#[uniffi::export]
pub fn status_choices() -> Vec<FfiStatusChoice> {
    let choices = STATUS_CHOICES.iter();
    choices
        .map(|(text, emoji)| FfiStatusChoice {
            text: (*text).to_owned(),
            emoji: (*emoji).to_owned(),
        })
        .collect()
}

/// Says where searches go.
#[uniffi::export]
pub fn gif_provider_notice(provider: GifProvider) -> String {
    provider.privacy_notice().to_owned()
}

#[uniffi::export]
pub fn format_bytes_text(bytes: u64) -> String {
    format_bytes(bytes)
}

#[uniffi::export]
pub fn time_choices_list() -> Vec<TimeChoice> {
    time_choices()
}

#[uniffi::export]
pub fn next_morning_text() -> String {
    next_morning()
}

#[uniffi::export]
pub fn local_timestamp_seconds(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> Option<i64> {
    local_timestamp(year, month, day, hour, minute)
}

#[uniffi::export]
pub fn local_time_text(seconds: i64) -> String {
    content::local_time(seconds)
}

#[uniffi::export]
pub fn local_clock_text(seconds: i64) -> String {
    content::local_clock(seconds)
}

#[uniffi::export]
pub fn local_day_text(seconds: i64) -> String {
    content::local_day(seconds)
}

#[uniffi::export]
pub fn channel_colors() -> Vec<FfiColorOption> {
    CHANNEL_COLORS
        .iter()
        .map(|(hex, name)| FfiColorOption {
            hex: (*hex).to_owned(),
            name: (*name).to_owned(),
        })
        .collect()
}

/// `color` as it is seen well on `background`, for the symbols of channels.
#[uniffi::export]
pub fn legible_color(color: String, background: String) -> String {
    vm::legible_color(&color, &background)
}

#[uniffi::export]
pub fn search_filters(text: String) -> Vec<SearchFilterKind> {
    vm::search_filters(&text)
}

#[uniffi::export]
pub fn without_search_filter(text: String, kind: SearchFilterKind) -> String {
    vm::without_search_filter(&text, kind)
}

#[uniffi::export]
pub fn iana_timezones(query: String) -> Vec<String> {
    timezones(&query)
}

/// The text of a message without its formats, for screen readers and selections.
#[uniffi::export]
pub fn plain_text_of(blocks: Vec<Block>) -> String {
    content::plain_text(&blocks)
}

/// What to show when an image is opened.
#[uniffi::export]
pub fn image_full_url(image: content::Image) -> String {
    image.full_url().to_owned()
}

/// The images to swipe through when one of a message is opened.
#[uniffi::export]
pub fn album_of(blocks: Vec<Block>, image: content::Image) -> content::Album {
    content::Album::new(&blocks, &image)
}

/// Parses Zulip message HTML into content blocks. Useful for gallery previews and unit tests.
#[uniffi::export]
pub fn parse_content_html(html: String, realm_url: String) -> FfiResult<Vec<Block>> {
    catch_sync(|| {
        let realm = url::Url::parse(&realm_url).map_err(|_| Error::InvalidAddress)?;
        Ok(content::parse(&html, &realm))
    })
}

/// Proves that a Rust panic turns into `FfiError::Internal`, never crashing the foreign app.
#[uniffi::export]
pub fn trigger_ffi_panic(reason: String) -> FfiResult<()> {
    catch_sync(|| -> FfiResult<()> {
        panic!("{reason}");
    })
}

/// Android JNI entrypoint to initialize `rustls-platform-verifier` before any HTTPS request.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_zooslick_app_ZooslickApp_initTlsVerifier<'local>(
    mut env: jni::EnvUnowned<'local>,
    _class: jni::objects::JClass<'local>,
    context: jni::objects::JObject<'local>,
) {
    let _ = env
        .with_env(|env| rustls_platform_verifier::android::init_with_env(env, context))
        .into_outcome();
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::diffs::SidebarDiff;
    use zooslick_core::vm::{ListDiff, SidebarRow};

    #[test]
    fn panic_becomes_error_not_crash() {
        let err = trigger_ffi_panic("boom".into()).unwrap_err();
        assert!(matches!(err, FfiError::Internal { message } if message == "boom"));
    }

    #[test]
    fn async_panic_becomes_error_not_crash() {
        let err = futures_executor::block_on(catch_async(async {
            if true {
                panic!("async boom");
            }
            Ok::<(), FfiError>(())
        }))
        .unwrap_err();
        assert!(matches!(err, FfiError::Internal { message } if message == "async boom"));
    }

    #[test]
    fn cancel_token_aborts_cancellable_call() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let token = CancelToken::new();
            let token_clone = token.clone();
            let task = tokio::spawn(async move {
                catch_cancellable(Some(token_clone), async {
                    std::future::pending::<FfiResult<()>>().await
                })
                .await
            });
            tokio::task::yield_now().await;
            token.cancel();
            let res = task.await.unwrap();
            assert!(matches!(res, Err(FfiError::Cancelled)));
        });
    }

    #[test]
    fn subscription_stop_ends_listener_task() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();
        let (tx, rx) = async_channel::unbounded::<u32>();
        let sub = Subscription::spawn(rt.handle(), async move {
            while rx.recv().await.is_ok() {
                hits_clone.fetch_add(1, Ordering::SeqCst);
            }
        });
        tx.try_send(1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        sub.stop();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let _ = tx.try_send(2);
        std::thread::sleep(std::time::Duration::from_millis(10));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn diff_conversion_preserves_variants() {
        let d: SidebarDiff = ListDiff::Reset(vec![SidebarRow::Feed, SidebarRow::Later]).into();
        assert_eq!(
            d,
            SidebarDiff::Reset {
                items: vec![SidebarRow::Feed, SidebarRow::Later]
            }
        );
        let d: SidebarDiff = ListDiff::<SidebarRow>::Remove { index: 1, count: 2 }.into();
        assert_eq!(d, SidebarDiff::Remove { index: 1, count: 2 });
    }
}
