//! What the server does for us later: scheduled messages and reminders.

use std::sync::Arc;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeDelta, TimeZone};
use zooslick_api::{Effect, ScheduledTo};

use super::{ListDiff, TimelineTarget, Title, diff::Listener, message::title};
use crate::{
    Core, Error, Result,
    content::{Block, parse},
    store::{Conversation, Store},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledRow {
    pub id: u64,
    pub target: TimelineTarget,
    pub place: Title,
    /// The markdown, to go on writing.
    pub text: String,
    pub content: Arc<Vec<Block>>,
    /// In seconds since 1970.
    pub deliver_at: i64,
    /// The server could not send it at that time.
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderRow {
    pub id: u64,
    pub message_id: u64,
    /// What the server will write: a link to the message and a quote of it.
    pub content: Arc<Vec<Block>>,
    pub deliver_at: i64,
    pub failed: bool,
}

/// A time that people often want.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TimeChoice {
    pub name: String,
    /// In seconds since 1970.
    pub at: i64,
}

type Updates<T> = async_channel::Receiver<Vec<ListDiff<T>>>;

impl Core {
    /// Messages that the server sends later, the next one first. The first update holds the
    /// first rows; it ends when the account is disconnected or connected again.
    pub fn scheduled_messages(&self, account_id: i64) -> Result<Updates<ScheduledRow>> {
        self.with_live(account_id, |live| {
            let (listener, updates) = Listener::new();
            live.planned.scheduled.push(listener);
            Ok(updates)
        })
    }

    /// Like [`Core::scheduled_messages`].
    pub fn reminders(&self, account_id: i64) -> Result<Updates<ReminderRow>> {
        self.with_live(account_id, |live| {
            let (listener, updates) = Listener::new();
            live.planned.reminders.push(listener);
            Ok(updates)
        })
    }

    /// Also for one that failed.
    pub async fn reschedule(&self, account_id: i64, id: u64, deliver_at: i64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let at = Some(deliver_at);
            Ok(client.edit_scheduled_message(id, None, None, at).await?)
        })
        .await
    }

    pub async fn delete_scheduled(&self, account_id: i64, id: u64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.delete_scheduled_message(id).await?) })
            .await
    }

    /// Zulip's Notification Bot writes us about the message at that time.
    pub async fn remind(&self, account_id: i64, message_id: u64, deliver_at: i64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let result = client.create_reminder(message_id, deliver_at, "").await;
            result.map(drop).map_err(maybe_done)
        })
        .await
    }

    pub async fn delete_reminder(&self, account_id: i64, id: u64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.delete_reminder(id).await?) })
            .await
    }

    /// Where a message is now.
    pub async fn find_message(&self, account_id: i64, message_id: u64) -> Result<TimelineTarget> {
        let client = self.client(account_id)?;
        let self_id = self.session.user_id(account_id)?;
        self.run(async move {
            let message = client.message(message_id).await?;
            let place = Conversation::of(&message, self_id).ok();
            place
                .and_then(TimelineTarget::of)
                .ok_or(Error::NoSuchMessage)
        })
        .await
    }
}

/// The same request again could do it twice, so only the person can decide.
pub(super) fn maybe_done(e: zooslick_api::Error) -> Error {
    match e.effect() {
        Effect::Unknown => Error::MaybeDone,
        _ => e.into(),
    }
}

/// Those who follow the lists.
#[derive(Default)]
pub(crate) struct Planned {
    scheduled: Vec<Listener<ScheduledRow>>,
    reminders: Vec<Listener<ReminderRow>>,
}

impl Planned {
    pub fn close(&mut self) {
        *self = Self::default();
    }

    // ponytail: parsed anew after every event while a list is open; these lists are short
    pub fn publish(&mut self, store: &Store, realm: &url::Url) {
        if !self.scheduled.is_empty() {
            let rows = scheduled(store, realm);
            self.scheduled
                .retain_mut(|list| list.publish(&rows, |row| row.id));
        }
        if !self.reminders.is_empty() {
            let rows = reminders(store, realm);
            self.reminders
                .retain_mut(|list| list.publish(&rows, |row| row.id));
        }
    }
}

fn scheduled(store: &Store, realm: &url::Url) -> Vec<ScheduledRow> {
    let rows = store.scheduled.values().map(|message| {
        let place = match &message.to {
            ScheduledTo::Channel(id) => {
                Conversation::topic(*id, message.topic.clone().unwrap_or_default())
            }
            ScheduledTo::Direct(ids) => Conversation::dm(ids.clone(), store.user_id),
        };
        let target = TimelineTarget::of(place).expect("not a new thread");
        ScheduledRow {
            id: message.scheduled_message_id,
            place: title(store, realm, &target),
            target,
            text: message.content.clone(),
            content: Arc::new(parse(&message.rendered_content, realm)),
            deliver_at: message.scheduled_delivery_timestamp,
            failed: message.failed,
        }
    });
    let mut rows: Vec<_> = rows.collect();
    // those that failed need a decision
    rows.sort_by_key(|row| (!row.failed, row.deliver_at, row.id));
    rows
}

fn reminders(store: &Store, realm: &url::Url) -> Vec<ReminderRow> {
    let rows = store.reminders.values().map(|reminder| ReminderRow {
        id: reminder.reminder_id,
        message_id: reminder.reminder_target_message_id,
        content: Arc::new(parse(&reminder.rendered_content, realm)),
        deliver_at: reminder.scheduled_delivery_timestamp,
        failed: reminder.failed,
    });
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|row| (!row.failed, row.deliver_at, row.id));
    rows
}

/// For a message to send later and for a reminder.
pub fn time_choices() -> Vec<TimeChoice> {
    choices(Local::now())
}

fn choices<Z: TimeZone>(now: DateTime<Z>) -> Vec<TimeChoice> {
    let choice = |name: &str, at: i64| TimeChoice {
        name: name.into(),
        at,
    };
    let (today, zone) = (now.date_naive(), now.timezone());
    let in_minutes = |minutes| (now.clone() + TimeDelta::minutes(minutes)).timestamp();
    let morning = |days: u64| {
        let day = today.checked_add_days(Days::new(days))?;
        at(&zone, day, 9, 0)
    };
    let to_monday = 7 - u64::from(today.weekday().num_days_from_monday());
    let mut out = vec![
        choice("In 20 minutes", in_minutes(20)),
        choice("In 1 hour", in_minutes(60)),
        choice("In 3 hours", in_minutes(180)),
    ];
    out.extend(morning(1).map(|at| choice("Tomorrow at 9:00 AM", at)));
    // on Sunday that is tomorrow
    let monday = morning(to_monday).filter(|_| to_monday > 1);
    out.extend(monday.map(|at| choice("Monday at 9:00 AM", at)));
    out
}

/// Tomorrow at 9:00, such as `2026-12-30T09:00`: where a person starts to choose another time.
pub fn next_morning() -> String {
    let day = Local::now().date_naive() + Days::new(1);
    day.format("%Y-%m-%dT09:00").to_string()
}

/// In seconds since 1970, for a time on the clock of this device. `None` if there is no such
/// time.
pub fn local_timestamp(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<i64> {
    let day = NaiveDate::from_ymd_opt(year, month, day)?;
    at(&Local, day, hour, minute)
}

/// When the clock is put forward, a time that it leaves out means as much later.
fn at(zone: &impl TimeZone, day: NaiveDate, hour: u32, minute: u32) -> Option<i64> {
    let time = day.and_hms_opt(hour, minute, 0)?;
    let exact = zone.from_local_datetime(&time).earliest();
    let exact = exact.map(|time| time.timestamp());
    exact.or_else(|| {
        let before = zone.from_local_datetime(&(time - TimeDelta::hours(3)));
        Some(before.earliest()?.timestamp() + 3 * 3600)
    })
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, MappedLocalTime, NaiveDateTime, Offset};
    use futures_executor::block_on;
    use serde_json::json;

    use super::*;
    use crate::{content::plain_text, store::tests::snapshot, tests::core_with};

    /// Like Berlin around 2026-03-29, when 2:00 became 3:00.
    #[derive(Clone, Copy, Debug)]
    struct Spring;

    /// 01:00 UTC on that day.
    const CHANGE: i64 = 1_774_746_000;

    fn hours(hours: i32) -> FixedOffset {
        FixedOffset::east_opt(hours * 3600).unwrap()
    }

    impl TimeZone for Spring {
        type Offset = FixedOffset;
        fn from_offset(_: &FixedOffset) -> Self {
            Self
        }
        fn offset_from_local_date(&self, _: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            unimplemented!()
        }
        fn offset_from_local_datetime(&self, t: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            match t.and_utc().timestamp() - CHANGE {
                ..3600 => MappedLocalTime::Single(hours(1)),
                7200.. => MappedLocalTime::Single(hours(2)),
                _ => MappedLocalTime::None,
            }
        }
        fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
            unimplemented!()
        }
        fn offset_from_utc_datetime(&self, t: &NaiveDateTime) -> FixedOffset {
            let is_summer = t.and_utc().timestamp() >= CHANGE;
            hours(if is_summer { 2 } else { 1 }).fix()
        }
    }

    #[test]
    fn times_follow_the_clock() {
        let day = |day| NaiveDate::from_ymd_opt(2026, 3, day).unwrap();
        let time = |d, hour| at(&Spring, day(d), hour, 30).unwrap();
        assert_eq!(time(29, 1), CHANGE - 1800);
        // there is no 2:30
        assert_eq!(time(29, 2), CHANGE + 1800);
        assert_eq!(time(29, 3), CHANGE + 1800);
        assert_eq!(local_timestamp(2026, 2, 30, 1, 0), None);

        // on Saturday evening; the night is an hour shorter
        let now = Spring.timestamp_opt(time(28, 20), 0).unwrap();
        let found = choices(now);
        let hours: Vec<_> = found
            .iter()
            .map(|choice| (&*choice.name, (choice.at - time(28, 20)) / 60))
            .collect();
        let expected = [
            ("In 20 minutes", 20),
            ("In 1 hour", 60),
            ("In 3 hours", 180),
            ("Tomorrow at 9:00 AM", 11 * 60 + 30),
            ("Monday at 9:00 AM", 35 * 60 + 30),
        ];
        assert_eq!(hours, expected);
        // on Sunday it is the same as tomorrow, and on Monday it is a week away
        let names = |d| choices(Spring.timestamp_opt(time(d, 20), 0).unwrap()).len();
        assert_eq!((names(29), names(30)), (4, 5));
        let monday = choices(Spring.timestamp_opt(time(30, 20), 0).unwrap());
        assert_eq!((monday[4].at - time(30, 20)) / 3600, 6 * 24 + 12);
    }

    #[test]
    fn lists_follow_events() {
        let core = core_with(Default::default());
        let sql =
            "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 517, '', 0)";
        core.session.db.lock().execute(sql, []).unwrap();
        let mut start = snapshot();
        start.scheduled_messages.clear();
        start.reminders.clear();
        let live = core.pretend(1, start);
        let messages = core.scheduled_messages(1).unwrap();
        let reminders = core.reminders(1).unwrap();
        assert_eq!(
            block_on(messages.recv()).unwrap(),
            [ListDiff::Reset(vec![])]
        );
        block_on(reminders.recv()).unwrap();

        let message = |id: u64, kind: &str, to: serde_json::Value, at: i64, failed: bool| {
            json!({"scheduled_message_id": id, "type": kind, "to": to, "topic": "Lunch",
                "content": "*a*", "rendered_content": "<p><em>a</em></p>",
                "scheduled_delivery_timestamp": at, "failed": failed})
        };
        let all = json!([
            message(1, "stream", json!(3), 100, false),
            message(2, "private", json!([8, 9]), 50, false),
            message(3, "private", json!([8]), 200, true),
        ]);
        live.lock()
            .event(json!({"id": 1, "type": "scheduled_messages", "op": "add",
            "scheduled_messages": all}));
        let Ok(diffs) = messages.try_recv() else {
            panic!("the list changed");
        };
        let mut rows = vec![];
        super::super::apply(&mut rows, diffs);
        let shown: Vec<_> = rows
            .iter()
            .map(|r| (r.id, &*r.place.name, r.failed))
            .collect();
        assert_eq!(
            shown,
            [(3, "Alice", true), (2, "Bob", false), (1, "general", false)]
        );
        assert_eq!(rows[2].place.topic.as_deref(), Some("Lunch"));
        assert_eq!(
            (&*rows[2].text, plain_text(&rows[2].content)),
            ("*a*", "a".into())
        );

        live.lock().event(
            json!({"id": 2, "type": "reminders", "op": "add", "reminders": [{
            "reminder_id": 7, "type": "private", "to": [8], "content": "x",
            "rendered_content": "<p>x</p>", "scheduled_delivery_timestamp": 5, "failed": false,
            "reminder_target_message_id": 42}]}),
        );
        assert!(reminders.try_recv().is_ok());
        live.lock()
            .event(json!({"id": 3, "type": "reminders", "op": "remove", "reminder_id": 7}));
        let gone = reminders.try_recv().unwrap();
        assert_eq!(gone, [ListDiff::Reset(vec![])]);
        core.disconnect(1);
        assert!(block_on(async {
            while messages.recv().await.is_ok() {}
            messages.is_closed()
        }));
    }

    /// Made here, changed by another client, and the other way round.
    #[test]
    fn live_later() {
        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core = core_with(Default::default());
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            "bob@zooslick.test".into(),
            "zooslick-dev-password".into(),
        );
        let bob = block_on(login).unwrap().id;
        let web = core.session.client(bob).unwrap().unwrap();
        let _states = core.connect(bob).unwrap();
        let start = std::time::Instant::now();
        while core.read_live(bob, |live| live.store.is_none()).unwrap() {
            assert!(start.elapsed().as_secs() < 20, "no snapshot");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
        let text = format!("later {now}");
        let tomorrow = (now / 1000) as i64 + 86400;
        let (messages, reminders) = (
            core.scheduled_messages(bob).unwrap(),
            core.reminders(bob).unwrap(),
        );
        let (mut planned, mut reminded) = (vec![], vec![]);
        let mut until = |what: &str, done: &dyn Fn(&[ScheduledRow], &[ReminderRow]) -> bool| {
            let start = std::time::Instant::now();
            loop {
                while let Ok(diffs) = messages.try_recv() {
                    super::super::apply(&mut planned, diffs);
                }
                while let Ok(diffs) = reminders.try_recv() {
                    super::super::apply(&mut reminded, diffs);
                }
                if done(&planned, &reminded) {
                    return (planned.clone(), reminded.clone());
                }
                assert!(start.elapsed().as_secs() < 20, "{what}");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };

        let target = TimelineTarget::Dm { user_ids: vec![] };
        let composer = core.composer(bob, target.clone()).unwrap();
        composer.edit(&text);
        // the server refuses the past, and nothing is lost
        assert!(block_on(composer.schedule(1)).is_err());
        assert_eq!(composer.text(), text);
        assert!(block_on(composer.schedule(tomorrow)).unwrap());
        assert_eq!(composer.text(), "");
        let find = |rows: &[ScheduledRow]| rows.iter().find(|r| r.text == text).cloned();
        let (rows, _) = until("scheduled", &|rows, _| find(rows).is_some());
        let row = find(&rows).unwrap();
        assert_eq!((&row.target, row.deliver_at), (&target, tomorrow));
        block_on(core.reschedule(bob, row.id, tomorrow + 60)).unwrap();
        until("new time", &|rows, _| {
            find(rows).is_some_and(|row| row.deliver_at == tomorrow + 60)
        });
        let (client, id) = (web.clone(), row.id);
        let delete = async move { Ok(client.delete_scheduled_message(id).await?) };
        block_on(core.run(delete)).unwrap();
        until("deleted elsewhere", &|rows, _| find(rows).is_none());

        let client = web.clone();
        let own = async move {
            let own = zooslick_api::Narrow::default();
            let newest = zooslick_api::Range {
                anchor: zooslick_api::Anchor::Newest,
                include_anchor: true,
                num_before: 1,
                num_after: 0,
            };
            Ok(client.messages(&own, &newest).await?.messages[0].id)
        };
        let message = block_on(core.run(own)).unwrap();
        block_on(core.remind(bob, message, tomorrow + 1)).unwrap();
        let ours = |rows: &[ReminderRow]| {
            let mut rows = rows.iter();
            rows.find(|r| r.deliver_at == tomorrow + 1).cloned()
        };
        let (_, rows) = until("reminder", &|_, rows| ours(rows).is_some());
        let row = ours(&rows).unwrap();
        assert_eq!(row.message_id, message);
        assert!(block_on(core.find_message(bob, message)).is_ok());
        block_on(core.delete_reminder(bob, row.id)).unwrap();
        until("no reminder", &|_, rows| ours(rows).is_none());
    }
}
