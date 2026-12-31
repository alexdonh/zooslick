use std::{cell::Cell, time::Duration};

use futures_executor::block_on;
use serde_json::{Value, json};
use zooslick_api::{
    Destination, Effect, Emoji, Event, FlagOp, MoveMessage, NewMessage, PropagateMode,
};

use super::*;
use crate::{
    session::Session,
    store::{
        ThreadRoots,
        cache::{Cache, save_snapshot, saved_store},
        outbox::tests::{echo, session},
        tests::snapshot,
    },
    tests::{core_with, live_account},
    vm::diff::tests::{apply, random},
};

const ME: u64 = 8;
const BOB: u64 = 9;
const CAROL: u64 = 10;
const GENERAL: u64 = 3;
const SANDBOX: u64 = 2;
const DAY: i64 = 86_400;

fn topic(channel_id: u64, topic: &str) -> TimelineTarget {
    let topic = topic.to_owned();
    TimelineTarget::Topic { channel_id, topic }
}

fn dm(user_ids: &[u64]) -> TimelineTarget {
    let user_ids = user_ids.to_vec();
    TimelineTarget::Dm { user_ids }
}

fn event(mut json: Value) -> EventData {
    json["id"] = 0.into();
    Event::from_json(json).unwrap().data
}

fn realm() -> Url {
    "https://zulip.example/".parse().unwrap()
}

/// The messages as the server has them, and what it told us about.
#[derive(Default)]
struct Server {
    messages: Vec<Message>,
    events: Vec<EventData>,
}

impl Server {
    fn message(id: u64, to: &TimelineTarget, sender: u64, timestamp: i64) -> Message {
        let mut json = json!({
            "id": id, "type": "private", "sender_id": sender, "sender_full_name": "Old name",
            "avatar_url": null, "content": format!("<p>{id}</p>"), "timestamp": timestamp,
            "subject": "", "reactions": [], "submessages": [],
            "flags": if sender == ME { vec!["read"] } else { vec![] },
        });
        match to {
            TimelineTarget::Topic { channel_id, topic } => {
                json["type"] = "stream".into();
                json["stream_id"] = (*channel_id).into();
                json["subject"] = topic.as_str().into();
                json["display_recipient"] = "general".into();
            }
            TimelineTarget::NewThread { .. } => unreachable!("no message is there"),
            TimelineTarget::Dm { user_ids } => {
                let all = user_ids.iter().chain([&ME]);
                let all = all.map(|id| json!({"id": id, "full_name": "Someone"}));
                json["display_recipient"] = all.collect();
            }
        }
        serde_json::from_value(json).unwrap()
    }

    fn send(&mut self, id: u64, to: &TimelineTarget, sender: u64, timestamp: i64) {
        let message = Self::message(id, to, sender, timestamp);
        self.messages.push(message.clone());
        self.events.push(EventData::Message {
            flags: message.flags.clone(),
            message: Message {
                flags: vec![],
                ..message
            },
            local_message_id: None,
        });
    }

    fn update(&mut self, at: usize) -> EventData {
        let message = &self.messages[at];
        event(json!({
            "type": "update_message", "user_id": BOB, "rendering_only": false,
            "message_id": message.id, "message_ids": [message.id], "flags": message.flags,
            "edit_timestamp": 5, "stream_id": message.stream_id,
        }))
    }

    fn edit(&mut self, at: usize, text: &str, by_server: bool) {
        let mut event = self.update(at);
        let html = format!("<p>{text}</p>");
        let message = &mut self.messages[at];
        message.content = html.clone();
        if !by_server {
            message.last_edit_timestamp = Some(5);
        }
        if let EventData::UpdateMessage {
            content,
            rendered_content,
            rendering_only,
            ..
        } = &mut event
        {
            *content = Some(text.into());
            *rendered_content = Some(html);
            *rendering_only = by_server;
        }
        self.events.push(event);
    }

    fn move_to(&mut self, at: usize, channel: u64, topic: &str, mode: &str) {
        let mut event = self.update(at);
        let first = &self.messages[at];
        let (id, from) = (first.id, first.subject.clone());
        let old_channel = first.stream_id.unwrap();
        if (old_channel, &*from) == (channel, topic) {
            return;
        }
        let place = Conversation::topic(old_channel, &from);
        let mut moved = vec![];
        for message in &mut self.messages {
            let chosen = match mode {
                "change_one" => message.id == id,
                "change_later" => message.id >= id,
                _ => true,
            };
            if chosen && Conversation::of(message, ME).unwrap() == place {
                moved.push(message.id);
                message.stream_id = Some(channel);
                message.subject = topic.into();
            }
        }
        if let EventData::UpdateMessage {
            message_ids,
            new_stream_id,
            orig_subject,
            subject,
            propagate_mode,
            ..
        } = &mut event
        {
            *message_ids = moved;
            *new_stream_id = (channel != old_channel).then_some(channel);
            *orig_subject = Some(from.clone());
            *subject = (topic != from).then(|| topic.into());
            *propagate_mode = Some(mode.into());
        }
        self.events.push(event);
    }

    fn delete(&mut self, at: usize) {
        let message = self.messages.remove(at);
        self.events.push(EventData::DeleteMessage {
            message_ids: vec![message.id],
            stream_id: message.stream_id,
            topic: message.stream_id.is_some().then_some(message.subject),
        });
    }

    fn flag(&mut self, at: usize, flag: &str) {
        let message = &mut self.messages[at];
        let on = !message.flags.iter().any(|f| f == flag);
        let mut json = json!({"type": "update_message_flags", "flag": flag,
            "messages": [message.id], "op": if on { "add" } else { "remove" }, "all": false});
        if on {
            message.flags.push(flag.into());
        } else {
            message.flags.retain(|f| f != flag);
            let mut details = json!({"type": "stream", "stream_id": message.stream_id,
                "topic": message.subject});
            if let Conversation::Dm(user_ids) = Conversation::of(message, ME).unwrap() {
                details = json!({"type": "private", "user_ids": user_ids});
            }
            json["message_details"] = json!({ message.id.to_string(): details });
        }
        self.events.push(event(json));
    }

    fn read_all(&mut self) {
        for message in &mut self.messages {
            if !message.flags.iter().any(|f| f == "read") {
                message.flags.push("read".into());
            }
        }
        self.events.push(EventData::FlagsAdded {
            flag: "read".into(),
            messages: vec![],
            all: true,
        });
    }

    fn react(&mut self, at: usize, user: u64, code: &str) {
        let message = &mut self.messages[at];
        let reaction = Reaction {
            user_id: user,
            emoji_name: "name".into(),
            emoji_code: code.into(),
            reaction_type: ReactionType::UnicodeEmoji,
        };
        let message_id = message.id;
        let on = !message.reactions.contains(&reaction);
        self.events.push(if on {
            message.reactions.push(reaction.clone());
            EventData::ReactionAdded {
                message_id,
                reaction,
            }
        } else {
            message.reactions.retain(|r| *r != reaction);
            EventData::ReactionRemoved {
                message_id,
                reaction,
            }
        });
    }

    /// Without a topic all of the channel.
    fn place(&self, place: &Conversation) -> impl Iterator<Item = &Message> {
        let here = move |m: &&Message| match place {
            Conversation::Topic(channel, topic) if topic.name.is_empty() => {
                m.stream_id == Some(*channel)
            }
            _ => Conversation::of(m, ME).unwrap() == *place,
        };
        self.messages.iter().filter(here)
    }

    /// The answers to what [`find_roots`] asks.
    fn roots(&self, channel: u64, topics: Vec<TopicKey>) -> Vec<(TopicKey, u64)> {
        let first = |topic: TopicKey| {
            let place = Conversation::Topic(channel, topic.clone());
            let id = self.place(&place).next()?.id;
            Some((topic, id))
        };
        topics.into_iter().filter_map(first).collect()
    }

    /// Like `zerver/lib/narrow.py`.
    fn page(&self, place: &Conversation, range: &Range) -> MessagePage {
        let all: Vec<_> = self.place(place).collect();
        let unread = all.iter().find(|m| !m.flags.iter().any(|f| f == "read"));
        let anchor = match range.anchor {
            Anchor::Id(id) => id,
            Anchor::Oldest => 0,
            Anchor::Newest => u64::MAX,
            Anchor::FirstUnread => unread.map_or(u64::MAX, |m| m.id),
            Anchor::Date(_) => unreachable!("only for searching"),
        };
        let before: Vec<_> = all.iter().filter(|m| m.id < anchor).collect();
        let after: Vec<_> = all.iter().filter(|m| m.id > anchor).collect();
        let (num_before, num_after) = (range.num_before as usize, range.num_after as usize);
        let exact = all
            .iter()
            .filter(|m| m.id == anchor && range.include_anchor);
        let first = before.len().saturating_sub(num_before);
        let messages = before[first..].iter().copied().chain(exact);
        let messages = messages.chain(after.iter().copied().take(num_after));
        MessagePage {
            messages: messages.map(|m| (*m).clone()).collect(),
            anchor,
            found_anchor: true,
            found_oldest: before.len() < num_before,
            found_newest: anchor == u64::MAX || after.len() < num_after,
            history_limited: false,
        }
    }
}

/// An open timeline and the list that an app would show.
struct App {
    store: Store,
    outbox: Outbox,
    session: Arc<Session>,
    cache: Cache,
    state: TimelineState,
    updates: async_channel::Receiver<TimelineUpdate>,
    rows: Vec<Row>,
    last: Vec<ListDiff<Row>>,
}

impl App {
    fn new(target: TimelineTarget, start: TimelineStart) -> Self {
        let (sender, updates) = async_channel::unbounded();
        let mut state = TimelineState::new(realm(), target, start, sender);
        state.day = |timestamp| (timestamp / DAY) as i32;
        let session = session();
        let mut app = Self {
            store: Store::new(snapshot()),
            outbox: Outbox::load(session.clone(), 1).unwrap(),
            cache: Cache::new(session.clone(), 1),
            session,
            state,
            updates,
            rows: vec![],
            last: vec![],
        };
        app.state.start(None);
        app.new_generation();
        app.show();
        app
    }

    fn new_generation(&mut self) {
        let next = self.cache.generation.map(|generation| generation + 1);
        // the same each time, and slow
        let generation = next.or_else(|| save_snapshot(&self.session, 1, &snapshot()));
        self.cache.begin(generation, &self.store);
        assert!(self.cache.generation.is_some());
    }

    fn connect_again(&mut self) {
        self.outbox.new_queue();
        let old = std::mem::replace(&mut self.store, Store::new(snapshot()));
        self.store.thread_roots = old.thread_roots.doubted();
        self.state.reload();
        self.new_generation();
        self.show();
    }

    /// The answer to a request, as [`super::load`] handles it.
    fn done(&mut self, part: Part, page: Option<Page>) {
        let is_ok = page.is_some();
        self.state.finish(part, page, &mut self.store);
        if is_ok && self.state.loaded && self.state.all == Idle {
            let messages = self.state.items.iter().map(|item| &item.message);
            let place = self.state.place(&self.store);
            let (oldest, newest) = (self.state.found_oldest, self.state.found_newest);
            self.cache
                .save(&place, messages, oldest, newest, &self.store);
        }
        self.show();
    }

    /// Closes the timeline and opens it again without a connection.
    fn reopen_offline(&mut self) {
        let saved = saved_store(&self.session, 1).unwrap();
        self.store.thread_roots = saved.thread_roots;
        let (sender, updates) = async_channel::unbounded();
        let target = self.state.target.clone();
        let mut state = TimelineState::new(realm(), target, TimelineStart::Newest, sender);
        state.day = self.state.day;
        let place = state.place(&self.store);
        let messages = saved_messages(&self.session, 1, &place, 0).into_iter();
        let items = messages.map(|m| Item::new(m, &realm(), ME, &[])).collect();
        state.show_saved(items, &mut self.store);
        state.oldest = state.items.first().map(|item| item.message.id);
        (self.state, self.updates, self.rows) = (state, updates, vec![]);
    }

    /// The saved messages are those of the server, as far as they go back.
    fn check_saved_messages(&mut self, server: &Server) {
        assert!(self.cache.generation.is_some(), "writing failed");
        self.reopen_offline();
        let place = self.state.place(&self.store);
        let wanted = server
            .place(&place)
            .filter(|m| Some(m.id) >= self.state.oldest);
        let shown = self.state.items.iter().map(|item| &item.message);
        if self.state.oldest.is_some() {
            assert_eq!(shown.collect::<Vec<_>>(), wanted.collect::<Vec<_>>());
        }
    }

    /// And so are the rows, once the first messages of threads were asked for.
    fn check_saved(&mut self, server: &Server) {
        self.check_saved_messages(server);
        let messages = |rows: Vec<Row>| {
            let is_message = |row: &Row| matches!(row, Row::Message(_));
            rows.into_iter().filter(is_message).collect::<Vec<_>>()
        };
        let shown = messages(rows(&self.state, &self.store, &self.outbox));
        // `truth` stops where the state does, so it must reach the end by itself
        self.state.found_newest = true;
        let mut wanted = messages(truth(self, server));
        self.state.found_newest = false;
        for row in &mut wanted {
            if let Row::Message(MessageRow {
                thread: Some(thread),
                ..
            }) = row
            {
                (thread.is_exact, thread.last_reply) = (false, None);
            }
        }
        let place = self.state.place(&self.store);
        let is_empty = server.place(&place).next().is_none();
        assert_eq!(self.state.items.is_empty(), is_empty);
        assert_eq!(shown, wanted);
    }

    fn show(&mut self) {
        self.state.publish(&self.store, &self.outbox);
        while let Ok(update) = self.updates.try_recv() {
            assert_eq!(update.target, self.state.target);
            self.last = update.diffs.clone();
            apply(&mut self.rows, update.diffs);
        }
        // names from a new snapshot show when the messages have come again
        if self.state.all == Idle {
            assert_eq!(self.rows, rows(&self.state, &self.store, &self.outbox));
        }
    }

    fn receive(&mut self, server: &mut Server, count: usize) {
        for event in server.events.drain(..count) {
            self.outbox.event(&event);
            self.store.apply(event.clone()).unwrap();
            self.state.apply(&event, &mut self.store);
            self.cache.event(&event, &self.store);
            self.show();
        }
    }

    /// Takes all events, then all pages that are wanted.
    fn settle(&mut self, server: &mut Server) {
        self.receive(server, server.events.len());
        while let Some(load) = self.state.next_load(&self.store) {
            let page = server.page(&self.state.place(&self.store), &load.range);
            let mut page = load.parse(page, &realm());
            self.look_up(server, &load, &mut page);
            self.done(load.part, Some(page));
        }
    }

    fn look_up(&self, server: &Server, load: &Load, page: &mut Page) {
        if let Some(channel) = load.channel {
            let topics = self
                .state
                .unknown_roots(Some((load.part, page)), &self.store);
            page.roots = server.roots(channel, topics);
        }
    }

    fn finish(&mut self, load: &Load, page: Option<MessagePage>) {
        let page = page.map(|page| load.parse(page, &realm()));
        self.done(load.part, page);
    }

    /// One character per row, or the message's number; `+` marks a header.
    fn shown(&self) -> String {
        let shown = self.rows.iter().map(|row| match row {
            Row::Loading => "...".into(),
            Row::LoadOlder { failed: true, .. } | Row::LoadNewer { failed: true, .. } => {
                "failed".into()
            }
            Row::LoadOlder { paused: true, .. } | Row::LoadNewer { paused: true, .. } => {
                "paused".into()
            }
            Row::LoadOlder { .. } | Row::LoadNewer { .. } => "more".into(),
            Row::DateSeparator { .. } => "day".into(),
            Row::UnreadMarker => "new".into(),
            Row::Outbox(m) => format!("{}{}", if m.show_header { "+" } else { "" }, m.text),
            Row::Message(m) => format!("{}{}", if m.show_header { "+" } else { "" }, m.id),
        });
        shown.collect::<Vec<String>>().join(" ")
    }

    fn row(&self, id: u64) -> &MessageRow {
        let row = self.rows.iter().find_map(|row| match row {
            Row::Message(m) if m.id == id => Some(m),
            _ => None,
        });
        row.unwrap()
    }
}

fn rows(state: &TimelineState, store: &Store, outbox: &Outbox) -> Vec<Row> {
    let there = |m: &&Unsent| !matches!(m.step, Step::Sent(id) if state.find(id).is_ok());
    let place = state.place(store);
    let unsent: Vec<_> = outbox.at(&place, ME).filter(there).collect();
    let entries = state.entries(store, &unsent);
    entries
        .iter()
        .map(|e| state.row(e, store, &unsent))
        .collect()
}

/// What a timeline over the same range shows when it is made from the server's messages.
fn truth(app: &mut App, server: &Server) -> Vec<Row> {
    let mut roots = ThreadRoots::default();
    for message in server.messages.iter().rev() {
        if let Conversation::Topic(channel, topic) = Conversation::of(message, ME).unwrap() {
            roots.set(channel, topic, message.id);
        }
    }
    let known = std::mem::replace(&mut app.store.thread_roots, roots);
    let old = &app.state;
    let (sender, _) = async_channel::unbounded();
    let mut state = TimelineState::new(realm(), old.target.clone(), TimelineStart::Newest, sender);
    (state.day, state.all, state.loaded) = (old.day, Idle, true);
    (state.found_oldest, state.found_newest) = (old.found_oldest, old.found_newest);
    (state.oldest, state.first_unread) = (old.oldest, old.first_unread);
    (state.thin_older, state.thin_newer) = (old.thin_older, old.thin_newer);
    for message in server.place(&old.place(&app.store)) {
        let after_start = old.found_oldest || Some(message.id) >= old.oldest;
        let before_end = old.found_newest || Some(message.id) <= old.newest;
        if after_start && before_end {
            state.insert(Item::new(message.clone(), &realm(), ME, &[]));
        }
    }
    let rows = rows(&state, &app.store, &app.outbox);
    app.store.thread_roots = known;
    rows
}

type Answer = Result<u64, Effect>;

/// Events and pages come in any order that a real connection allows.
#[test]
fn random_changes_end_as_the_server_has_it() {
    random_changes(0x9E37_79B9_7F4A_7C15);
}

// the same with other numbers, so that they run side by side

#[test]
fn random_changes_end_as_the_server_has_it_2() {
    random_changes(0xBF58_476D_1CE4_E5B9);
}

#[test]
fn random_changes_end_as_the_server_has_it_3() {
    random_changes(0x94D0_49BB_1331_11EB);
}

fn random_changes(seed: u64) {
    let mut below = random(seed);
    let targets = [
        topic(GENERAL, "aaa"),
        topic(GENERAL, "AAA"),
        topic(GENERAL, "bbb"),
        topic(SANDBOX, "aaa"),
        dm(&[BOB]),
        dm(&[BOB, CAROL]),
        dm(&[]),
        topic(GENERAL, ""),
    ];
    let (mut pages, mut reloads) = (0, 0);
    for round in 0..200 {
        let mut server = Server::default();
        let (last_id, time) = (Cell::new(100), Cell::new(0));
        let target = targets[[0, 0, 4, 6, 7, 7, 7][below(7)]].clone();
        let send = |server: &mut Server, below: &mut dyn FnMut(usize) -> usize| {
            let id = last_id.get() + 1 + below(3) as u64;
            last_id.set(id);
            time.set(time.get() + [20, 200, 400, DAY][below(4)]);
            let to = if below(3) > usize::from(target.channel().is_some()) {
                &target
            } else {
                &targets[below(8)]
            };
            server.send(id, to, [ME, BOB, BOB, CAROL][below(4)], time.get());
        };
        for _ in 0..below(40) {
            send(&mut server, &mut below);
        }
        // from before the snapshot
        server.events.clear();
        for at in 0..below(server.messages.len() + 1) {
            if server.messages[at].sender_id != ME {
                server.messages[at].flags.push("read".into());
            }
        }
        let start = match below(3) {
            0 => TimelineStart::FirstUnread,
            1 => TimelineStart::Newest,
            _ => TimelineStart::Message(100 + below(60) as u64),
        };
        let mut app = App::new(target.clone(), start);
        // our own messages: the one on its way, and the answer once the server has made it
        let has_keys = below(2) == 0;
        let (mut queue, mut texts) = (0, 0);
        let mut sending: Option<(Unsent, String, Option<Answer>)> = None;
        let mut by_key = std::collections::HashMap::new();
        let mut written = vec![];
        // the request, its place, the answer once the server has made it, and if it is complete
        let mut running: Option<(Load, Conversation, Option<Page>, bool)> = None;
        for _ in 0..150 {
            let count = server.messages.len();
            match below(25) {
                0..=2 => send(&mut server, &mut below),
                3..=9 if count > 0 => {
                    let at = below(count);
                    match below(8) {
                        0 => server.edit(at, &below(99).to_string(), below(3) == 0),
                        1 => server.delete(at),
                        2 | 3 => server.flag(at, ["read", "starred", "mentioned"][below(3)]),
                        4 => server.react(
                            at,
                            [ME, BOB, CAROL][below(3)],
                            ["2764", "1f44d"][below(2)],
                        ),
                        5 | 6 if server.messages[at].stream_id.is_some() => {
                            let channel = [GENERAL, GENERAL, SANDBOX][below(3)];
                            let topic = ["aaa", "AAA", "bbb", "ccc", ""][below(5)];
                            let mode = ["change_one", "change_later", "change_all"][below(3)];
                            server.move_to(at, channel, topic, mode);
                        }
                        _ => {
                            server
                                .events
                                .push(event(json!({"type": "realm_user", "op": "update",
                            "person": {"user_id": BOB, "full_name": format!("Bob {}", below(9))}})))
                        }
                    }
                }
                10 => {
                    server
                        .events
                        .push(event(json!({"type": "muted_users", "muted_users":
                    if below(2) == 0 { json!([]) } else { json!([{"id": BOB, "timestamp": 1}]) }})))
                }
                19 if below(3) == 0 => server.read_all(),
                11..=13 => {
                    let count = below(server.events.len() + 1);
                    app.receive(&mut server, count);
                }
                14 => {
                    app.state.want(below(2) == 0);
                    app.show();
                }
                15 | 16 => match &mut running {
                    None => {
                        let place = app.state.place(&app.store);
                        let load = app.state.next_load(&app.store);
                        running = load.map(|load| (load, place, None, false));
                    }
                    Some((load, place, page @ None, _)) => {
                        *page = Some(load.parse(server.page(place, &load.range), &realm()));
                    }
                    // the first messages of threads come later
                    Some((load, _, Some(page), is_complete @ false)) => {
                        app.look_up(&server, load, page);
                        *is_complete = true;
                    }
                    Some(_) => {}
                },
                17 | 18 => {
                    if let Some((load, _, page, _)) = running.take_if(|r| r.3) {
                        pages += 1;
                        let page = page.filter(|_| below(8) > 0);
                        app.done(load.part, page);
                    }
                }
                20 => {
                    texts += 1;
                    let text = format!("text {texts}");
                    app.outbox
                        .add(target.clone(), text, false, 0, |_| Ok(()))
                        .unwrap();
                    app.show();
                }
                21..=24 => match &mut sending {
                    None => {
                        let queue = queue.to_string();
                        let next = app.outbox.next(has_keys, &queue, 1);
                        sending = next.map(|message| (message, queue, None));
                        app.show();
                    }
                    Some((message, sent_on, answer @ None)) => {
                        *answer = Some(match below(5) {
                            0 => Err(Effect::None { retry_after: None }),
                            1 if !message.key().is_some_and(|k| by_key.contains_key(&k)) => {
                                Err(Effect::Refused)
                            }
                            lost => {
                                let new = last_id.get() + 1;
                                let key = message.key().unwrap_or_else(|| new.to_string());
                                let id = *by_key.entry(key).or_insert(new);
                                if id == new {
                                    last_id.set(new);
                                    written.push(message.text.clone());
                                    server.send(id, &message.target, ME, time.get());
                                    let event = server.events.pop().unwrap();
                                    let EventData::Message { message: m, .. } = &event else {
                                        unreachable!();
                                    };
                                    let same_queue = *sent_on == queue.to_string();
                                    let echo = echo(m, message.local_id);
                                    server.events.push(if same_queue { echo } else { event });
                                }
                                if lost == 2 {
                                    Err(Effect::Unknown)
                                } else {
                                    Ok(id)
                                }
                            }
                        });
                    }
                    Some(_) => {
                        let (message, _, answer) = sending.take().unwrap();
                        let answer = answer.unwrap().map_err(|e| (e, "no".into()));
                        let id = message.local_id;
                        let _ = app.outbox.answered(id, answer, &queue.to_string(), true);
                        app.show();
                    }
                },
                19 if below(6) == 0 => {
                    // the queue expired
                    queue += 1;
                    reloads += 1;
                    server.events.clear();
                    app.connect_again();
                }
                _ => {}
            }
        }
        if let Some((load, place, page, is_complete)) = running {
            let mut page = page.unwrap_or_else(|| {
                let page = server.page(&place, &load.range);
                load.parse(page, &realm())
            });
            if !is_complete {
                app.look_up(&server, &load, &mut page);
            }
            app.done(load.part, Some(page));
        }
        if let Some((message, _, answer)) = sending {
            let answer = answer.unwrap_or(Err(Effect::Refused));
            let answer = answer.map_err(|e| (e, "no".into()));
            let queue = queue.to_string();
            let _ = app.outbox.answered(message.local_id, answer, &queue, true);
            app.show();
        }
        app.state.retry();
        app.settle(&mut server);
        // send the rest, so that only what the person has to decide remains
        while let Some(message) = app.outbox.next(has_keys, "last", 1) {
            let new = last_id.get() + 1;
            let known = message.key().and_then(|key| by_key.get(&key).copied());
            if known.is_none() {
                last_id.set(new);
                written.push(message.text.clone());
                server.send(new, &message.target, ME, time.get());
                if let Some(EventData::Message {
                    local_message_id, ..
                }) = server.events.last_mut()
                {
                    *local_message_id = Some(message.local_id.to_string());
                }
            }
            let answer = Ok(known.unwrap_or(new));
            let _ = app.outbox.answered(message.local_id, answer, "last", true);
            app.show();
        }
        app.settle(&mut server);
        assert!(!app.outbox.is_sending(), "round {round}");
        // nothing twice
        let count = written.len();
        written.sort();
        written.dedup();
        assert_eq!(count, written.len(), "round {round}");
        assert!(app.state.loaded && app.state.all == Idle);
        assert!(
            truth(&mut app, &server) == app.rows,
            "round {round}: {}",
            app.shown()
        );
        // to both ends
        while !(app.state.found_oldest && app.state.found_newest) {
            app.state.want(true);
            app.state.want(false);
            app.settle(&mut server);
        }
        assert!(
            truth(&mut app, &server) == app.rows,
            "round {round}: {}",
            app.shown()
        );
        app.check_saved(&server);
    }
    assert!(pages > 333 && reloads > 33, "{pages} {reloads}");
}

/// One that any person could make.
fn change(server: &mut Server, last_id: &mut u64, below: &mut impl FnMut(usize) -> usize) {
    let count = server.messages.len();
    let at = below(count.max(1));
    let name = ["aaa", "AAA", "bbb", "ccc", ""][below(5)];
    match below(8) {
        _ if count < 5 => {}
        0 => return server.edit(at, &below(99).to_string(), below(3) == 0),
        1 => return server.delete(at),
        2 => return server.flag(at, ["read", "starred", "mentioned"][below(3)]),
        3 => return server.react(at, [ME, BOB, CAROL][below(3)], "2764"),
        4 | 5 if server.messages[at].stream_id.is_some() => {
            let mode = ["change_one", "change_later", "change_all"][below(3)];
            let channel = [GENERAL, GENERAL, SANDBOX][below(3)];
            return server.move_to(at, channel, name, mode);
        }
        _ => {}
    }
    *last_id += 1;
    let to = [topic(GENERAL, name), topic(SANDBOX, name), dm(&[BOB])];
    server.send(
        *last_id,
        &to[[0, 0, 0, 1, 2][below(5)]],
        [ME, BOB, CAROL][below(3)],
        *last_id as i64,
    );
}

#[test]
fn a_hundred_changes_while_offline_are_all_seen() {
    let mut below = random(0x2545_F491_4F6C_DD1D);
    let targets = [topic(GENERAL, ""), topic(GENERAL, "aaa"), dm(&[BOB])];
    for round in 0..150 {
        let (mut server, mut last_id) = (Server::default(), 100);
        for _ in 0..60 {
            change(&mut server, &mut last_id, &mut below);
        }
        server.events.clear();
        let target = targets[round % 3].clone();
        let mut app = App::new(target.clone(), TimelineStart::Newest);
        app.settle(&mut server);
        // some are seen, with the timeline open
        for _ in 0..20 {
            change(&mut server, &mut last_id, &mut below);
        }
        app.settle(&mut server);
        // and some closed
        for _ in 0..below(20) {
            change(&mut server, &mut last_id, &mut below);
        }
        for event in server.events.drain(..) {
            app.store.apply(event.clone()).unwrap();
            app.cache.event(&event, &app.store);
        }
        app.state.target = target.clone();
        // where a thread starts is only a guess if its first message changed meanwhile
        app.check_saved_messages(&server);

        for _ in 0..100 {
            change(&mut server, &mut last_id, &mut below);
        }
        server.events.clear();
        app.state.all = Wanted;
        app.connect_again();
        app.settle(&mut server);
        assert!(app.state.loaded && !app.state.is_outdated());
        assert!(truth(&mut app, &server) == app.rows, "round {round}");
        app.check_saved(&server);
    }
}

#[test]
fn saved_messages_make_place_for_those_of_the_server() {
    let (mut server, mut app) = channel(&["old", "", "", "", "", "old", ""]);
    app.reopen_offline();
    app.show();
    assert!(app.state.is_outdated());
    // the first message of the thread is known, so its reply is not taken for one
    assert_eq!(app.shown(), "... day +3 4 5 7");
    app.outbox
        .add(topic(GENERAL, ""), "mine".into(), false, 0, |_| Ok(()))
        .unwrap();
    app.show();
    assert_eq!(app.shown(), "... day +3 4 5 7 +mine");

    // not there any more while we were away
    server.delete(4);
    server.events.clear();
    let load = app.state.next_load(&app.store).unwrap();
    app.finish(&load, None);
    assert_eq!(app.shown(), "failed day +3 4 5 7 +mine");
    app.state.retry();
    app.settle(&mut server);
    assert!(!app.state.is_outdated());
    assert_eq!(app.shown(), "more day +2 3 4 7 +mine");

    // a link to a message that is not saved
    let (sender, _updates) = async_channel::unbounded();
    let start = TimelineStart::Message(99);
    let mut state = TimelineState::new(realm(), topic(GENERAL, ""), start, sender);
    let items = std::mem::take(&mut app.state.items);
    state.show_saved(items, &mut app.store);
    assert!(state.items.is_empty());
}

#[test]
fn separators_headers_and_pages() {
    let here = topic(GENERAL, "aaa");
    let mut server = Server::default();
    for (id, sender, time) in [
        (1, BOB, 0),
        (2, BOB, 300),
        (3, BOB, 601),
        (4, ME, 602),
        (5, ME, DAY - 1),
        (6, ME, DAY),
        (7, BOB, DAY + 1),
        (8, BOB, DAY + 2),
        (9, BOB, DAY + 3),
    ] {
        server.send(id, &here, sender, time);
    }
    server.messages[2].flags.push("read".into());
    server.messages[6].flags.push("read".into());
    let mut app = App::new(here.clone(), TimelineStart::Newest);
    assert_eq!(app.shown(), "...");
    app.settle(&mut server);
    // the first unread one is not there yet
    assert_eq!(app.shown(), "more day +5 day +6 +7 8 9");

    app.state.want(true);
    app.show();
    assert_eq!(app.shown(), "... day +5 day +6 +7 8 9");
    app.settle(&mut server);
    assert_eq!(app.shown(), "day new +1 2 +3 +4 +5 day +6 +7 8 9");
    // the messages that were there stay; only the first two rows go
    let touched = app.last.iter().any(|d| {
        matches!(d, ListDiff::Reset(_)) || matches!(d, ListDiff::Remove { count, .. } if *count > 2)
    });
    assert!(!touched, "{:?}", app.last);

    // reading does not move the marker, deleting the message does not lose it
    server.flag(0, "read");
    app.settle(&mut server);
    assert_eq!(app.shown(), "day new +1 2 +3 +4 +5 day +6 +7 8 9");
    server.delete(0);
    app.settle(&mut server);
    assert_eq!(app.shown(), "day new +2 +3 +4 +5 day +6 +7 8 9");
    // marking as unread moves it
    server.flag(5, "read");
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +2 +3 +4 +5 day +6 new +7 8 9");

    // `/me` stands alone
    let mut me = Server::message(10, &here, BOB, DAY + 4);
    me.is_me_message = true;
    let flags = vec![];
    server.events.push(EventData::Message {
        message: me,
        flags,
        local_message_id: None,
    });
    server.send(11, &here, BOB, DAY + 5);
    app.settle(&mut server);
    assert!(app.shown().ends_with("8 9 +10 +11"));
}

#[test]
fn opens_at_the_first_unread_message() {
    let here = dm(&[]);
    let mut server = Server::default();
    for id in 1..=20 {
        server.send(id, &here, ME, id as i64);
    }
    server.flag(9, "read");
    let mut app = App::new(here, TimelineStart::FirstUnread);
    app.settle(&mut server);
    assert_eq!(
        app.shown(),
        "more day +5 6 7 8 9 new +10 11 12 13 14 15 more"
    );
    // not next to what is loaded, so it waits
    server.send(21, &dm(&[]), ME, 21);
    app.settle(&mut server);
    assert!(app.shown().ends_with("15 more"));
    app.state.want(false);
    app.settle(&mut server);
    app.state.want(false);
    app.settle(&mut server);
    assert!(app.shown().ends_with("20 21"), "{}", app.shown());
}

#[test]
fn follows_a_topic() {
    let here = topic(GENERAL, "aaa");
    let mut server = Server::default();
    let mut app = App::new(here.clone(), TimelineStart::FirstUnread);
    app.settle(&mut server);
    assert_eq!(app.shown(), "");
    server.send(1, &here, BOB, 0);
    server.send(2, &here, BOB, 1);
    server.send(3, &here, ME, 2);
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +1 2 +3");

    server.move_to(1, GENERAL, "new", "change_one");
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +1 +3");
    server.move_to(0, GENERAL, "Aaa", "change_all");
    app.settle(&mut server);
    assert_eq!(app.state.target, topic(GENERAL, "Aaa"));
    server.move_to(0, GENERAL, "✔ Aaa", "change_all");
    app.receive(&mut server, 1);
    // stays visible until the new page is there
    assert_eq!(app.shown(), "day +1 +3");
    app.settle(&mut server);
    assert_eq!(app.state.target, topic(GENERAL, "✔ Aaa"));
    assert_eq!(app.shown(), "day +1 +3");
    // back again, from elsewhere
    server.move_to(1, GENERAL, "✔ aaa", "change_one");
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +1 2 +3");

    // renamed while it opens
    let mut app = App::new(topic(GENERAL, "✔ aaa"), TimelineStart::FirstUnread);
    let load = app.state.next_load(&app.store).unwrap();
    server.move_to(0, SANDBOX, "x", "change_all");
    app.receive(&mut server, 1);
    app.finish(
        &load,
        Some(server.page(&Conversation::topic(GENERAL, "✔ aaa"), &load.range)),
    );
    assert_eq!(app.shown(), "...");
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +1 2 +3");
}

#[test]
fn failures_can_be_tried_again() {
    let here = dm(&[BOB]);
    let mut server = Server::default();
    let mut app = App::new(here.clone(), TimelineStart::Newest);
    let load = app.state.next_load(&app.store).unwrap();
    app.finish(&load, None);
    assert_eq!(app.shown(), "failed");
    assert!(app.state.next_load(&app.store).is_none());
    for id in 1..=9 {
        server.send(id, &here, BOB, 0);
    }
    app.state.want(true);
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +5 6 7 8 9");

    app.state.want(true);
    let load = app.state.next_load(&app.store).unwrap();
    app.finish(&load, None);
    assert_eq!(app.shown(), "failed day +5 6 7 8 9");
    app.state.retry();
    app.settle(&mut server);
    assert_eq!(app.shown(), "day new +1 2 3 4 5 6 7 8 9");
}

/// What is shown may have a gap before the newest messages, so the end must say so.
#[test]
fn failed_reload_shows_at_the_end() {
    let here = dm(&[BOB]);
    let mut server = Server::default();
    server.send(1, &here, ME, 0);
    let mut app = App::new(here, TimelineStart::Newest);
    app.settle(&mut server);
    app.state.reload();
    let load = app.state.next_load(&app.store).unwrap();
    app.finish(&load, None);
    assert_eq!(app.shown(), "day +1 failed");
    app.state.want(false);
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +1");
}

#[test]
fn message_rows() {
    let here = dm(&[BOB]);
    let mut server = Server::default();
    server.send(1, &here, BOB, 0);
    server.send(2, &here, 999, 0);
    for (user, code) in [(CAROL, "1f44d"), (ME, "2764-fe0f"), (ME, "1f44d")] {
        server.react(0, user, code);
    }
    server.edit(0, "word", false);
    server.flag(0, "stream_wildcard_mentioned");
    server.flag(0, "starred");
    let mut app = App::new(here, TimelineStart::Newest);
    app.settle(&mut server);
    let row = app.row(1);
    assert_eq!(row.sender_name, "Bob");
    assert!(row.avatar_url.starts_with("https://"), "{}", row.avatar_url);
    assert!(row.edited && row.starred && row.mentions_us && row.unread && !row.sender_muted);
    let shown: Vec<_> = row
        .reactions
        .iter()
        .map(|r| (&r.emoji, &*r.user_ids, r.mine))
        .collect();
    assert_eq!(
        shown,
        [
            (&Some("👍".into()), &[CAROL, ME][..], true),
            (&Some("❤️".into()), &[ME][..], true),
        ]
    );
    assert!(!row.collapsed && !row.hides_previews);
    // we cannot see this person
    let row = app.row(2);
    assert_eq!(row.sender_name, "Old name");
    assert_eq!(row.avatar_url, "https://zulip.example/avatar/999");
}

#[test]
fn hides_what_we_do_not_want() {
    let here = dm(&[BOB]);
    let mut server = Server::default();
    server.send(1, &here, BOB, 0);
    server.send(2, &here, BOB, 0);
    server.messages[0].content = r#"<p>see</p><div class="message_embed">
        <a class="message_embed_image" href="https://a.example/" style="background-image: url(&quot;/x&quot;)"></a>
        <div class="data-container"><div class="message_embed_title"><a href="https://a.example/">T</a></div></div></div>"#
        .into();
    server.events.clear();
    let mut app = App::new(here, TimelineStart::Newest);
    app.settle(&mut server);
    assert_eq!(app.row(1).content.len(), 2, "{:?}", app.row(1).content);
    server.flag(0, "hide_link_previews");
    // there is nothing to hide here
    server.flag(1, "hide_link_previews");
    server.flag(1, "collapsed");
    app.receive(&mut server, 3);
    let row = app.row(1);
    assert_eq!(row.content.len(), 1);
    assert!(row.hides_previews && !row.collapsed);
    let row = app.row(2);
    assert_eq!(row.content.len(), 1);
    assert!(!row.hides_previews && row.collapsed);
}

/// 8 March 2026 has only 23 hours in New York.
#[test]
fn days_follow_the_clock_change() {
    const ZONE: &str = "America/New_York";
    if std::env::var("TZ").as_deref() != Ok(ZONE) {
        // the time zone is read from the environment, which a test cannot change for itself
        let name = "vm::timeline::tests::days_follow_the_clock_change";
        let this = std::env::current_exe().unwrap();
        let mut again = std::process::Command::new(this);
        let status = again.args(["--exact", name]).env("TZ", ZONE).status();
        assert!(status.unwrap().success());
        return;
    }
    let (start, end) = (1772946000, 1773028800);
    assert_eq!(local_day(start - 1) + 1, local_day(start));
    assert_eq!(local_day(start), local_day(end - 1));
    assert_eq!(local_day(end - 1) + 1, local_day(end));
}

#[test]
fn shows_who_types_here() {
    let mut app = App::new(dm(&[BOB, CAROL]), TimelineStart::Newest);
    let mut types = |sender: u64, op: &str, all: &[u64]| {
        let all: Vec<_> = all.iter().map(|id| json!({"user_id": id})).collect();
        let event = event(json!({
            "type": "typing", "op": op, "message_type": "direct",
            "sender": {"user_id": sender}, "recipients": all,
        }));
        app.state.apply(&event, &mut app.store);
        let typing = app.state.typing.iter();
        typing.map(|(id, _)| *id).collect::<Vec<_>>()
    };
    let here = [ME, BOB, CAROL];
    assert_eq!(types(BOB, "start", &here), [BOB]);
    assert_eq!(types(BOB, "start", &here), [BOB]);
    assert_eq!(types(ME, "start", &here), [BOB]);
    assert_eq!(types(CAROL, "start", &[ME, CAROL]), [BOB], "elsewhere");
    assert_eq!(types(CAROL, "start", &here), [BOB, CAROL]);
    assert_eq!(types(BOB, "stop", &[ME, BOB]), [BOB, CAROL], "elsewhere");
    assert_eq!(types(BOB, "stop", &here), [CAROL]);
    let sent = Server::message(9000, &dm(&[BOB, CAROL]), CAROL, 5);
    let sent = EventData::Message {
        message: sent,
        flags: vec![],
        local_message_id: None,
    };
    app.state.apply(&sent, &mut app.store);
    assert!(app.state.typing.is_empty(), "sending ends it");
}

/// A channel with these messages, by topic, numbered from 1.
fn channel(topics: &[&str]) -> (Server, App) {
    let mut server = Server::default();
    for (id, name) in (1..).zip(topics) {
        server.send(id, &topic(GENERAL, name), BOB, 0);
    }
    server.events.clear();
    // also those of the snapshot
    server.read_all();
    let mut app = App::new(topic(GENERAL, ""), TimelineStart::Newest);
    app.settle(&mut server);
    (server, app)
}

fn replies(app: &App, id: u64) -> u32 {
    app.row(id).thread.as_ref().unwrap().replies
}

#[test]
fn channel_with_pages_of_only_replies() {
    // goes on by itself until there is something
    let (_, app) = channel(&["", "aaa", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a"]);
    assert_eq!(app.shown(), "more day +3");
    assert_eq!(replies(&app, 3), 9);

    // but not for ever
    let mut topics = vec!["a"; 60];
    topics[0] = "";
    let (mut server, mut app) = channel(&topics);
    assert_eq!(app.shown(), "paused");
    assert_eq!(app.state.items.len(), 5 * PAGE as usize);
    app.state.want(true);
    app.settle(&mut server);
    assert_eq!(app.shown(), "paused");
    app.state.want(true);
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +1 +2");
    assert_eq!(replies(&app, 2), 58);
}

#[test]
fn channel_with_older_threads() {
    let (mut server, mut app) = channel(&["old", "older", "", "", "", "old", "", "x"]);
    assert_eq!(app.shown(), "more day +4 5 7 +8");
    // neither the reply on the page nor a new one is where the thread starts
    let old = [topic(GENERAL, "old"), topic(GENERAL, "OLDER")];
    server.send(9, &old[0], CAROL, 7);
    server.send(10, &old[1], CAROL, 8);
    app.receive(&mut server, 2);
    assert_eq!(app.shown(), "more day +4 5 7 +8");
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +4 5 7 +8");
    app.state.want(true);
    app.settle(&mut server);
    assert_eq!(app.shown(), "day +1 +2 +3 4 5 7 +8");
    let thread = app.row(1).thread.as_ref().unwrap();
    assert_eq!((&*thread.topic, thread.replies), ("old", 2));
    assert_eq!((thread.last_reply, thread.is_exact), (Some(7), true));
    let people: Vec<_> = thread.people.iter().map(|p| p.user_id).collect();
    assert_eq!(people, [BOB, CAROL]);
    assert_eq!(thread.unread, 1);
}

#[test]
fn channel_with_a_new_thread() {
    let (mut server, mut app) = channel(&["", "", "", "", "", "", ""]);
    assert_eq!(app.shown(), "more day +3 4 5 6 7");
    server.send(8, &topic(GENERAL, "new"), BOB, 0);
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +3 4 5 6 7 +8");
    server.send(9, &topic(GENERAL, "NEW"), BOB, 0);
    server.send(10, &topic(GENERAL, ""), BOB, 0);
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +3 4 5 6 7 +8 +10");
    assert_eq!(replies(&app, 8), 1);
}

#[test]
fn channel_whose_thread_loses_its_first_message() {
    let (mut server, mut app) = channel(&["", "", "", "", "a", "a", "a", ""]);
    assert_eq!(app.shown(), "more day +4 +5 +8");
    // to a thread of its own
    server.move_to(4, GENERAL, "b", "change_one");
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +4 +5 +6 +8");
    assert_eq!((replies(&app, 5), replies(&app, 6)), (0, 1));
    server.delete(5);
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +4 +5 +7 +8");
    // a main message gets a thread, and another one goes in before it
    server.move_to(3, GENERAL, "a", "change_one");
    app.receive(&mut server, 1);
    assert_eq!(app.shown(), "more day +4 +5 +8");
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +4 +5 +8");
    server.move_to(4, SANDBOX, "a", "change_all");
    app.settle(&mut server);
    assert_eq!(app.shown(), "more day +4 +8");
}

#[test]
fn needs_a_connection() {
    let core = core_with(Default::default());
    let timeline = core.timeline(1, dm(&[]), TimelineStart::Newest);
    assert!(matches!(timeline, Err(crate::Error::NotConnected)));
}

/// Follows `timeline` until `done`.
fn wait(timeline: &Timeline, rows: &mut Vec<Row>, done: impl Fn(&[Row]) -> bool) {
    let updates = timeline.updates();
    let start = std::time::Instant::now();
    while !done(rows) {
        assert!(start.elapsed() < Duration::from_secs(20), "{rows:#?}");
        match updates.try_recv() {
            Ok(update) => apply(rows, update.diffs),
            Err(e) => {
                assert!(!e.is_closed(), "{rows:#?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn ids(rows: &[Row]) -> Vec<u64> {
    let ids = rows.iter().filter_map(|row| match row {
        Row::Message(m) => Some(m.id),
        _ => None,
    });
    ids.collect()
}

/// Bob reads what Alice writes.
#[test]
fn live_timeline_follows_the_server() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let alice = core.session.client(live_account(&core, "alice")).unwrap();
    let alice = alice.unwrap();
    let bob = live_account(&core, "bob");
    let client = core.session.client(bob).unwrap().unwrap();
    let store = block_on(core.run(async move {
        let snapshot = client.register().await?;
        client.delete_queue(&snapshot.queue_id).await?;
        Ok(Store::new(snapshot))
    }));
    let store = store.unwrap();
    let mut channels = store.channels.by_id.values();
    let general = channels.find(|c| c.name == "general").unwrap().stream_id;
    let mut users = store.users.by_id.values();
    let alice_id = users.find(|u| u.full_name == "Alice").unwrap().user_id;

    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let name = format!("Timeline {now}");
    let in_topic = topic(general, &name);
    let in_dm = dm(&[alice_id]);
    let send = |target: &TimelineTarget, text: String| {
        let (client, target) = (alice.clone(), target.clone());
        let bob_id = store.user_id;
        let sent = core.run(async move {
            let bob = [bob_id];
            let to = match &target {
                TimelineTarget::Topic { channel_id, topic } => Destination::Channel {
                    stream_id: *channel_id,
                    topic,
                },
                _ => Destination::Direct(&bob),
            };
            let key = uuid(&text);
            let message = NewMessage {
                to,
                content: &text,
                queue_id: "",
                local_id: "",
                idempotency_key: &key,
            };
            Ok(client.send_message(message).await?.id)
        });
        block_on(sent).unwrap()
    };
    let mut sent: Vec<_> = (0..12)
        .map(|i| send(&in_topic, format!("{now} {i}")))
        .collect();

    let _states = core.connect(bob).unwrap();
    // before there is a snapshot
    let timeline = core.timeline(bob, in_topic.clone(), TimelineStart::Message(sent[6]));
    let timeline = timeline.unwrap();
    let mut rows = vec![];
    wait(&timeline, &mut rows, |rows| ids(rows) == sent[1..12]);
    assert!(matches!(rows[0], Row::LoadOlder { failed: false, .. }));
    timeline.load_older();
    wait(&timeline, &mut rows, |rows| ids(rows) == sent);
    // exactly as many after it as asked for, so there may be more
    timeline.load_newer();
    wait(&timeline, &mut rows, |rows| {
        !matches!(rows.last(), Some(Row::LoadNewer { .. } | Row::Loading))
    });
    assert!(matches!(
        rows[..2],
        [Row::DateSeparator { .. }, Row::UnreadMarker]
    ));

    let direct = core.timeline(bob, in_dm.clone(), TimelineStart::Newest);
    let direct = direct.unwrap();
    let mut direct_rows = vec![];
    wait(&direct, &mut direct_rows, |rows| {
        !matches!(rows, [] | [Row::Loading])
    });
    let hello = send(&in_dm, format!("{now} hello"));
    wait(&direct, &mut direct_rows, |rows| {
        ids(rows).last() == Some(&hello)
    });

    sent.push(send(&in_topic, format!("{now} last")));
    let (first, second, last) = (sent[0], sent[1], sent[12]);
    let (client, name) = (alice.clone(), format!("Renamed {now}"));
    let new_name = name.clone();
    let changes = core.run(async move {
        client.edit_message(last, "changed").await?;
        let emoji = Emoji {
            name: "heart",
            code: "2764",
            reaction_type: ReactionType::UnicodeEmoji,
        };
        client.add_reaction(second, emoji).await?;
        client
            .update_flags(&[second], FlagOp::Add, "starred")
            .await?;
        client.delete_message(first).await?;
        let to = MoveMessage {
            topic: Some(&name),
            stream_id: None,
            propagate_mode: PropagateMode::ChangeAll,
            notify_old_thread: false,
            notify_new_thread: false,
        };
        client.move_message(last, to).await?;
        Ok(())
    });
    block_on(changes).unwrap();
    sent.push(send(&topic(general, &new_name), format!("{now} after")));
    let after = *sent.last().unwrap();
    wait(&timeline, &mut rows, |rows| {
        ids(rows).last() == Some(&after) && !matches!(rows[0], Row::Loading)
    });
    let message = |id| {
        let found = rows.iter().find_map(|row| match row {
            Row::Message(m) if m.id == id => Some(m),
            _ => None,
        });
        found.unwrap()
    };
    assert!(message(last).edited);
    // Alice's star is not Bob's
    assert!(!message(sent[9]).starred);

    // the same as opened anew
    let again = core.timeline(bob, topic(general, &new_name), TimelineStart::Newest);
    let again = again.unwrap();
    let mut fresh = vec![];
    wait(&again, &mut fresh, |rows| ids(rows).last() == Some(&after));
    for (timeline, rows) in [(&timeline, &mut rows), (&again, &mut fresh)] {
        for _ in 0..3 {
            if matches!(rows[0], Row::LoadOlder { .. }) {
                timeline.load_older();
                let count = ids(rows).len();
                wait(timeline, rows, |rows| {
                    ids(rows).len() > count
                        || !matches!(rows[0], Row::LoadOlder { .. } | Row::Loading)
                });
            }
        }
    }
    assert_eq!(ids(&rows), sent[1..]);
    // the marker is where the first unread message was when each was opened
    let marked = rows.iter().position(|row| *row == Row::UnreadMarker);
    assert_eq!(marked, Some(1));
    assert_eq!(rows, fresh);
    let Row::Message(reacted) = &rows[2] else {
        panic!("{rows:#?}");
    };
    assert_eq!(reacted.reactions[0].user_ids, [alice_id]);

    core.disconnect(bob);
    let updates = timeline.updates();
    while block_on(updates.recv()).is_ok() {}
    let delete = core.run(async move {
        for id in sent[1..].iter().chain([&hello]) {
            alice.delete_message(*id).await?;
        }
        Ok(())
    });
    block_on(delete).unwrap();
}

/// Different for each text, as version 4 wants it.
fn uuid(text: &str) -> String {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    hasher.write(text.as_bytes());
    let n = hasher.finish();
    format!("{:08x}-0000-4000-8000-{:012x}", n >> 32, n & 0xFFFF_FFFF)
}
