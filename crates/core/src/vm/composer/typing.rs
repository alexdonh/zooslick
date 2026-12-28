//! Tells others that we are typing.

use std::time::Duration;

use tokio::{
    sync::watch,
    time::{Instant, timeout_at},
};

/// The person changed the text for `target`.
#[derive(Clone, Debug)]
pub(super) struct Typed<T> {
    pub target: T,
    pub at: Instant,
    /// Say it again after this time.
    pub repeat: Duration,
    /// Nobody types for so long without a key.
    pub idle: Duration,
}

/// Reports what `last` says until its sender is gone, and always a stop in the end. One
/// request at a time, so that they arrive in order.
pub(super) async fn run<T, F>(
    mut last: watch::Receiver<Option<Typed<T>>>,
    send: impl Fn(T, bool) -> F,
) where
    T: Clone + PartialEq,
    F: Future<Output = ()>,
{
    /// What others see, since when, and until when without another key.
    struct Shown<T> {
        target: T,
        since: Instant,
        until: Instant,
    }
    let mut shown: Option<Shown<T>> = None;
    loop {
        let changed = match &shown {
            None => Some(last.changed().await),
            Some(shown) => timeout_at(shown.until, last.changed()).await.ok(),
        };
        let typed = match changed {
            Some(Ok(())) => last.borrow_and_update().clone(),
            None | Some(Err(_)) => None,
        };
        // a slow request can make it old
        let typed = typed.filter(|typed| typed.at + typed.idle > Instant::now());
        if let Some(old) = &shown
            && typed
                .as_ref()
                .is_none_or(|typed| typed.target != old.target)
        {
            let target = old.target.clone();
            shown = None;
            send(target, false).await;
        }
        if let Some(Typed {
            target,
            at,
            repeat,
            idle,
        }) = typed
        {
            let until = at + idle;
            match &mut shown {
                Some(shown) if shown.since + repeat > Instant::now() => shown.until = until,
                _ => {
                    shown = Some(Shown {
                        target: target.clone(),
                        since: Instant::now(),
                        until,
                    });
                    send(target, true).await;
                }
            }
        }
        if matches!(changed, Some(Err(_))) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::time::sleep;

    use super::*;

    type Log = Arc<Mutex<Vec<(u64, &'static str, bool)>>>;

    /// Notes each request with its second; each takes `slow`.
    fn start(slow: Duration) -> (watch::Sender<Option<Typed<&'static str>>>, Log) {
        let (sender, last) = watch::channel(None);
        let log = Log::default();
        let (start, writer) = (Instant::now(), log.clone());
        tokio::spawn(run(last, move |target, typing| {
            let second = start.elapsed().as_secs();
            writer.lock().unwrap().push((second, target, typing));
            sleep(slow)
        }));
        (sender, log)
    }

    fn typed(target: &'static str) -> Option<Typed<&'static str>> {
        Some(Typed {
            target,
            at: Instant::now(),
            repeat: Duration::from_secs(30),
            idle: Duration::from_secs(12),
        })
    }

    async fn seconds(n: u64) {
        sleep(Duration::from_secs(n)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn repeats_while_typing_and_stops_after_a_pause() {
        let (sender, log) = start(Duration::ZERO);
        for _ in 0..8 {
            sender.send_replace(typed("a"));
            seconds(5).await;
        }
        seconds(100).await;
        let expected = [(0, "a", true), (30, "a", true), (47, "a", false)];
        assert_eq!(*log.lock().unwrap(), expected);
        sender.send_replace(typed("a"));
        seconds(1).await;
        assert_eq!(log.lock().unwrap()[3], (140, "a", true));
    }

    #[tokio::test(start_paused = true)]
    async fn stops_when_sent_moved_or_closed() {
        let (sender, log) = start(Duration::ZERO);
        sender.send_replace(typed("a"));
        seconds(1).await;
        sender.send_replace(None);
        seconds(1).await;
        sender.send_replace(typed("a"));
        seconds(1).await;
        sender.send_replace(typed("b"));
        seconds(1).await;
        drop(sender);
        seconds(1).await;
        let expected = [
            (0, "a", true),
            (1, "a", false),
            (2, "a", true),
            (3, "a", false),
            (3, "b", true),
            (4, "b", false),
        ];
        assert_eq!(*log.lock().unwrap(), expected);
    }

    #[tokio::test(start_paused = true)]
    async fn slow_requests_stay_in_order() {
        let (sender, log) = start(Duration::from_secs(5));
        sender.send_replace(typed("a"));
        seconds(1).await;
        sender.send_replace(None);
        drop(sender);
        seconds(20).await;
        assert_eq!(*log.lock().unwrap(), [(0, "a", true), (5, "a", false)]);

        // over before anything was sent
        let (sender, log) = start(Duration::ZERO);
        sender.send_replace(typed("a"));
        sender.send_replace(None);
        seconds(20).await;
        assert!(log.lock().unwrap().is_empty());
    }
}
