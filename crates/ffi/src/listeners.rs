use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use tokio::{runtime::Handle, sync::Notify, task::JoinHandle};
use zooslack_core::{ConnectionState, Notice};

use crate::{
    diffs::{
        AccountDiff, DraftDiff, MessageListDiff, RecentDiff, ReminderDiff, ScheduledDiff,
        SidebarDiff, ThreadsDiff,
    },
    types::{FfiComposerState, FfiTimelineUpdate},
};

/// Swift does not propagate `Task.cancel()` into Rust async calls. Passing a `CancelToken`
/// allows callers to abort an in-flight async call via `withTaskCancellationHandler`.
#[derive(uniffi::Object)]
pub struct CancelToken {
    cancelled: AtomicBool,
    notify: Notify,
}

#[uniffi::export]
impl CancelToken {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
        })
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl CancelToken {
    pub(crate) async fn cancelled(&self) {
        if self.cancelled.load(Ordering::SeqCst) {
            return;
        }
        let notified = self.notify.notified();
        if self.cancelled.load(Ordering::SeqCst) {
            return;
        }
        notified.await;
    }
}

/// Active listener subscription. Call `stop()` (not `close()`, which clashes with Kotlin's
/// `AutoCloseable`) or drop it when the screen closes.
#[derive(uniffi::Object)]
pub struct Subscription {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Subscription {
    pub(crate) fn spawn<F>(rt: &Handle, fut: F) -> Arc<Self>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let handle = rt.spawn(fut);
        Arc::new(Self {
            task: Mutex::new(Some(handle)),
        })
    }
}

#[uniffi::export]
impl Subscription {
    pub fn stop(&self) {
        if let Some(handle) = self.task.lock().unwrap_or_else(|e| e.into_inner()).take() {
            handle.abort();
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Foreign listener traits. Implementations must hop to their UI main thread themselves
/// (`DispatchQueue.main.async` on iOS, `Handler(Looper.getMainLooper()).post` on Android).
#[uniffi::export(with_foreign)]
pub trait ConnectionListener: Send + Sync {
    fn on_state(&self, state: ConnectionState);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait AccountsListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<AccountDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait SidebarListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<SidebarDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait TimelineListener: Send + Sync {
    fn on_update(&self, update: FfiTimelineUpdate);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait TypingListener: Send + Sync {
    fn on_typing(&self, names: Vec<String>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait ThreadsListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<ThreadsDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait MessageListListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<MessageListDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait RecentListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<RecentDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait ComposerListener: Send + Sync {
    fn on_state(&self, state: FfiComposerState);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait DraftsListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<DraftDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait ScheduledListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<ScheduledDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait RemindersListener: Send + Sync {
    fn on_diffs(&self, diffs: Vec<ReminderDiff>);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait ChangesListener: Send + Sync {
    fn on_change(&self);
    fn on_closed(&self);
}

#[uniffi::export(with_foreign)]
pub trait NoticesListener: Send + Sync {
    fn on_notice(&self, notice: Notice);
    fn on_closed(&self);
}
