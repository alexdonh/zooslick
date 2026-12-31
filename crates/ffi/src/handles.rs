use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use tokio::runtime::Handle;
use zooslick_core::{
    content::Block,
    vm::{Allowed, Composer, MessageList, RecentList, ThreadList, Timeline, TimelineTarget},
};

use crate::{
    FfiError, FfiResult, catch_async, catch_sync,
    listeners::{
        ComposerListener, MessageListListener, RecentListener, Subscription, ThreadsListener,
        TimelineListener, TypingListener,
    },
    types::{FfiCompletions, FfiMoveOptions},
};

/// Live timeline handle. Call `stop()` when leaving the screen.
#[derive(uniffi::Object)]
pub struct FfiTimeline {
    rt: Handle,
    inner: Mutex<Option<Timeline>>,
    update_sub: Mutex<Option<Arc<Subscription>>>,
    typing_sub: Mutex<Option<Arc<Subscription>>>,
}

impl FfiTimeline {
    pub(crate) fn new(
        rt: Handle,
        timeline: Timeline,
        listener: Arc<dyn TimelineListener>,
        typing: Option<Arc<dyn TypingListener>>,
    ) -> Arc<Self> {
        let updates_rx = timeline.updates();
        let update_sub = Subscription::spawn(&rt, async move {
            while let Ok(update) = updates_rx.recv().await {
                listener.on_update(update.into());
            }
            listener.on_closed();
        });
        let typing_sub = typing.map(|typing_listener| {
            let typing_rx = timeline.typing();
            Subscription::spawn(&rt, async move {
                while let Ok(names) = typing_rx.recv().await {
                    typing_listener.on_typing(names);
                }
                typing_listener.on_closed();
            })
        });
        Arc::new(Self {
            rt,
            inner: Mutex::new(Some(timeline)),
            update_sub: Mutex::new(Some(update_sub)),
            typing_sub: Mutex::new(typing_sub),
        })
    }

    fn with_inner<T>(&self, f: impl FnOnce(&Timeline) -> T) -> FfiResult<T> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let timeline = guard.as_ref().ok_or_else(|| FfiError::Core {
            message: "Timeline was stopped.".into(),
        })?;
        Ok(f(timeline))
    }
}

#[uniffi::export]
impl FfiTimeline {
    pub fn load_older(&self) {
        let _ = catch_sync(|| self.with_inner(Timeline::load_older));
    }

    pub fn load_newer(&self) {
        let _ = catch_sync(|| self.with_inner(Timeline::load_newer));
    }

    pub fn go_to(&self, message_id: u64) {
        let _ = catch_sync(|| self.with_inner(|t| t.go_to(message_id)));
    }

    pub fn go_to_newest(&self) {
        let _ = catch_sync(|| self.with_inner(Timeline::go_to_newest));
    }

    pub fn seen(&self, message_ids: Vec<u64>) {
        let _ = catch_sync(|| self.with_inner(|t| t.seen(message_ids)));
    }

    pub fn allowed(&self, message_id: u64) -> Allowed {
        catch_sync(|| self.with_inner(|t| t.allowed(message_id))).unwrap_or_default()
    }

    pub fn move_options(&self, message_id: u64) -> Option<FfiMoveOptions> {
        catch_sync(|| self.with_inner(|t| t.move_options(message_id).map(Into::into)))
            .ok()
            .flatten()
    }

    pub fn thread_target(&self, message_id: u64) -> Option<TimelineTarget> {
        catch_sync(|| self.with_inner(|t| t.thread(message_id)))
            .ok()
            .flatten()
    }

    pub fn new_thread_name(&self) -> Option<String> {
        catch_sync(|| self.with_inner(Timeline::new_thread_name))
            .ok()
            .flatten()
    }

    pub fn stop(&self) {
        if let Some(sub) = self
            .update_sub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            sub.stop();
        }
        if let Some(sub) = self
            .typing_sub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            sub.stop();
        }
        let _ = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

impl Drop for FfiTimeline {
    fn drop(&mut self) {
        let _ = &self.rt;
        self.stop();
    }
}

/// Live composer handle for one conversation. Call `stop()` when leaving the screen.
#[derive(uniffi::Object)]
pub struct FfiComposer {
    inner: Mutex<Option<Composer>>,
    sub: Mutex<Option<Arc<Subscription>>>,
}

impl FfiComposer {
    pub(crate) fn new(
        rt: &Handle,
        composer: Composer,
        listener: Arc<dyn ComposerListener>,
    ) -> Arc<Self> {
        let rx = composer.updates();
        let sub = Subscription::spawn(rt, async move {
            while let Ok(state) = rx.recv().await {
                listener.on_state(state.into());
            }
            listener.on_closed();
        });
        Arc::new(Self {
            inner: Mutex::new(Some(composer)),
            sub: Mutex::new(Some(sub)),
        })
    }

    fn with_inner<T>(&self, f: impl FnOnce(&Composer) -> T) -> FfiResult<T> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let composer = guard.as_ref().ok_or_else(|| FfiError::Core {
            message: "Composer was stopped.".into(),
        })?;
        Ok(f(composer))
    }
}

#[uniffi::export]
impl FfiComposer {
    pub fn text(&self) -> FfiResult<String> {
        catch_sync(|| self.with_inner(Composer::text))
    }

    pub fn edit(&self, text: String) -> FfiResult<()> {
        catch_sync(|| self.with_inner(|c| c.edit(&text)))
    }

    pub fn save(&self) -> FfiResult<()> {
        catch_sync(|| self.with_inner(Composer::save))
    }

    pub fn complete(&self, text: String, cursor: u32) -> FfiResult<Option<FfiCompletions>> {
        catch_sync(|| self.with_inner(|c| c.complete(&text, cursor as usize).map(Into::into)))
    }

    pub fn set_thread_name(&self, wanted: String) -> FfiResult<()> {
        catch_sync(|| self.with_inner(|c| c.set_thread_name(&wanted)))
    }

    pub fn send(&self, also_in_channel: bool) -> FfiResult<bool> {
        catch_sync(|| self.with_inner(|c| c.send(also_in_channel).map_err(FfiError::from))?)
    }

    pub fn send_text(&self, text: String, also_in_channel: bool) -> FfiResult<bool> {
        catch_sync(|| {
            self.with_inner(|c| c.send_text(&text, also_in_channel).map_err(FfiError::from))?
        })
    }

    pub async fn preview(&self) -> FfiResult<Vec<Block>> {
        let fut = catch_sync(|| self.with_inner(Composer::preview))?;
        catch_async(async move { fut.await.map_err(FfiError::from) }).await
    }

    pub async fn schedule(&self, deliver_at: i64) -> FfiResult<bool> {
        let fut = catch_sync(|| self.with_inner(|c| c.schedule(deliver_at)))?;
        catch_async(async move { fut.await.map_err(FfiError::from) }).await
    }

    pub fn attach(&self, name: String, data: Vec<u8>) -> FfiResult<()> {
        catch_sync(|| self.with_inner(|c| c.attach(&name, data)))
    }

    pub fn attach_file(&self, path: String) -> FfiResult<()> {
        catch_sync(|| self.with_inner(|c| c.attach_file(Path::new(&path))))
    }

    pub fn remove_attachment(&self, id: u64) -> FfiResult<()> {
        catch_sync(|| self.with_inner(|c| c.remove_attachment(id)))
    }

    pub fn stop(&self) {
        if let Some(sub) = self.sub.lock().unwrap_or_else(|e| e.into_inner()).take() {
            sub.stop();
        }
        let _ = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

impl Drop for FfiComposer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Live threads list handle.
#[derive(uniffi::Object)]
pub struct FfiThreadList {
    inner: Mutex<Option<ThreadList>>,
    sub: Mutex<Option<Arc<Subscription>>>,
}

impl FfiThreadList {
    pub(crate) fn new(
        rt: &Handle,
        list: ThreadList,
        listener: Arc<dyn ThreadsListener>,
    ) -> Arc<Self> {
        let rx = list.updates();
        let sub = Subscription::spawn(rt, async move {
            while let Ok(diffs) = rx.recv().await {
                listener.on_diffs(diffs.into_iter().map(Into::into).collect());
            }
            listener.on_closed();
        });
        Arc::new(Self {
            inner: Mutex::new(Some(list)),
            sub: Mutex::new(Some(sub)),
        })
    }
}

#[uniffi::export]
impl FfiThreadList {
    pub fn load_more(&self) {
        let _ = catch_sync(|| {
            if let Some(list) = self
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                list.load_more();
            }
            Ok(())
        });
    }

    pub fn stop(&self) {
        if let Some(sub) = self.sub.lock().unwrap_or_else(|e| e.into_inner()).take() {
            sub.stop();
        }
        let _ = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

impl Drop for FfiThreadList {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Live message list handle (Activity Mentions/Reactions, Later Saved, All messages, Sent, Sender).
#[derive(uniffi::Object)]
pub struct FfiMessageList {
    inner: Mutex<Option<MessageList>>,
    sub: Mutex<Option<Arc<Subscription>>>,
}

impl FfiMessageList {
    pub(crate) fn new(
        rt: &Handle,
        list: MessageList,
        listener: Arc<dyn MessageListListener>,
    ) -> Arc<Self> {
        let rx = list.updates();
        let sub = Subscription::spawn(rt, async move {
            while let Ok(diffs) = rx.recv().await {
                listener.on_diffs(diffs.into_iter().map(Into::into).collect());
            }
            listener.on_closed();
        });
        Arc::new(Self {
            inner: Mutex::new(Some(list)),
            sub: Mutex::new(Some(sub)),
        })
    }
}

#[uniffi::export]
impl FfiMessageList {
    pub fn load_more(&self) {
        let _ = catch_sync(|| {
            if let Some(list) = self
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                list.load_more();
            }
            Ok(())
        });
    }

    pub fn stop(&self) {
        if let Some(sub) = self.sub.lock().unwrap_or_else(|e| e.into_inner()).take() {
            sub.stop();
        }
        let _ = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

impl Drop for FfiMessageList {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Live recent conversations handle.
#[derive(uniffi::Object)]
pub struct FfiRecentList {
    inner: Mutex<Option<RecentList>>,
    sub: Mutex<Option<Arc<Subscription>>>,
}

impl FfiRecentList {
    pub(crate) fn new(
        rt: &Handle,
        list: RecentList,
        listener: Arc<dyn RecentListener>,
    ) -> Arc<Self> {
        let rx = list.updates();
        let sub = Subscription::spawn(rt, async move {
            while let Ok(diffs) = rx.recv().await {
                listener.on_diffs(diffs.into_iter().map(Into::into).collect());
            }
            listener.on_closed();
        });
        Arc::new(Self {
            inner: Mutex::new(Some(list)),
            sub: Mutex::new(Some(sub)),
        })
    }
}

#[uniffi::export]
impl FfiRecentList {
    pub fn load_more(&self) {
        let _ = catch_sync(|| {
            if let Some(list) = self
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                list.load_more();
            }
            Ok(())
        });
    }

    pub fn stop(&self) {
        if let Some(sub) = self.sub.lock().unwrap_or_else(|e| e.into_inner()).take() {
            sub.stop();
        }
        let _ = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

impl Drop for FfiRecentList {
    fn drop(&mut self) {
        self.stop();
    }
}
