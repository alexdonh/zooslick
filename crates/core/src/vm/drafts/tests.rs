use std::collections::{BTreeMap, VecDeque};

use futures_executor::block_on;

use super::*;
use crate::{
    db::Db,
    store::tests::snapshot,
    tests::core_with,
    vm::diff::{apply, tests::random},
};

const ME: u64 = 8;
const GENERAL: u64 = 3;

fn topic(name: &str) -> TimelineTarget {
    TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: name.into(),
    }
}

fn text(text: &str) -> Draft {
    Draft {
        text: text.into(),
        files: vec![],
    }
}

fn on_server(id: u64, name: &str, content: &str) -> Theirs {
    Theirs {
        id: Some(id),
        kind: DraftType::Channel,
        to: vec![GENERAL],
        topic: name.into(),
        content: content.into(),
        timestamp: Some(id as f64),
    }
}

#[derive(Clone)]
enum Change {
    Set(Theirs),
    Remove(u64),
}

struct Device {
    db: Db,
    store: Store,
    sync: DraftSync,
    events: VecDeque<Change>,
}

impl Device {
    fn new() -> Self {
        let db = Db::in_memory();
        let sql =
            "INSERT INTO accounts VALUES (1, 'https://a.example/', '', '', 8, '', 517, '', 0)";
        db.lock().execute(sql, []).unwrap();
        let mut start = snapshot();
        start.drafts.clear();
        start.user_settings.enable_drafts_synchronization = true;
        Self {
            db,
            store: Store::new(start),
            sync: DraftSync::default(),
            events: VecDeque::new(),
        }
    }

    fn write(&self, name: &str, content: &str, time: i64) {
        drafts::save(&self.db.lock(), 1, ME, &topic(name), &text(content), time).unwrap();
    }

    fn reconcile(&mut self) {
        let db = self.db.lock();
        self.sync.reconcile(&db, 1, &self.store).unwrap();
        self.sync.saved = drafts::all(&db, 1).unwrap();
        self.sync.deleted = drafts::deleted(&db, 1).unwrap();
    }

    fn event(&mut self) -> bool {
        match self.events.pop_front() {
            Some(Change::Set(draft)) => {
                self.store.drafts.insert(draft.id.unwrap(), draft);
            }
            Some(Change::Remove(id)) => {
                self.store.drafts.remove(&id);
            }
            None => return false,
        }
        self.reconcile();
        true
    }

    fn next(&mut self) -> Option<Push> {
        self.read();
        let push = self.sync.next(&self.store)?;
        if let Push::Edit(id, text) = &push {
            self.sync.pushes(*id, text);
        }
        Some(push)
    }

    fn read(&mut self) {
        let db = self.db.lock();
        self.sync.saved = drafts::all(&db, 1).unwrap();
        self.sync.deleted = drafts::deleted(&db, 1).unwrap();
    }

    fn answered(&mut self, push: Push, answer: std::result::Result<Option<u64>, Error>) -> bool {
        let db = self.db.lock();
        let result = self.sync.answered(&db, 1, &self.store, push, answer);
        result.unwrap()
    }

    /// Topic and text of every row, whether it is here or only on the server.
    fn shown(&mut self) -> Vec<String> {
        self.read();
        let realm = "https://a.example/".parse().unwrap();
        let rows = self.sync.rows(&self.store, &realm).into_iter().map(|row| {
            let Some(TimelineTarget::Topic { topic, .. }) = row.target else {
                panic!("all are in topics");
            };
            format!("{topic}: {}", row.text)
        });
        let mut rows: Vec<_> = rows.collect();
        assert_eq!(rows.len() as u32, self.sync.count(&self.store));
        rows.sort();
        rows
    }
}

#[derive(Default)]
struct Server {
    drafts: BTreeMap<u64, Theirs>,
    last: u64,
}

fn missing() -> Error {
    Error::Api {
        code: "BAD_REQUEST".into(),
        msg: String::new(),
        status: 404,
    }
}

fn lost() -> Error {
    Error::Malformed {
        status: 502,
        detail: String::new(),
    }
}

impl Server {
    fn get(
        &mut self,
        push: &Push,
        devices: &mut [Device],
    ) -> std::result::Result<Option<u64>, Error> {
        let is_there = |id| self.drafts.contains_key(id);
        if matches!(push, Push::Edit(id, _) if !is_there(id)) {
            return Err(missing());
        }
        let mut draft = |id: u64, text: &Text| {
            let name = text.key.rsplit(':').next().unwrap();
            let draft = on_server(id, name, &text.body);
            self.drafts.insert(id, draft.clone());
            for device in &mut *devices {
                device.events.push_back(Change::Set(draft.clone()));
            }
        };
        match push {
            Push::Create(text) => {
                self.last += 1;
                draft(self.last, text);
                Ok(Some(self.last))
            }
            Push::Edit(id, text) => {
                draft(*id, text);
                Ok(None)
            }
            Push::Delete(id) => {
                self.drafts.remove(id).ok_or_else(missing)?;
                for device in devices {
                    device.events.push_back(Change::Remove(*id));
                }
                Ok(None)
            }
        }
    }
}

/// Lets everything happen that is due.
fn settle(server: &mut Server, devices: &mut [Device]) {
    for _ in 0..1000 {
        let mut is_quiet = true;
        for i in 0..devices.len() {
            while devices[i].event() {
                is_quiet = false;
            }
            if let Some(push) = devices[i].next() {
                is_quiet = false;
                let answer = server.get(&push, devices);
                devices[i].answered(push, answer);
            }
        }
        if is_quiet {
            return;
        }
    }
    panic!("the devices never agree");
}

#[test]
fn a_draft_goes_from_one_device_to_the_other() {
    let mut server = Server::default();
    let mut both = [Device::new(), Device::new()];
    both[0].write("Lunch", "one", 1);
    settle(&mut server, &mut both);
    assert_eq!(both[1].shown(), ["lunch: one"]);
    // the other goes on with the same draft
    both[1].write("lunch", "two", 2);
    settle(&mut server, &mut both);
    assert_eq!(both[0].shown(), ["lunch: two"]);
    assert_eq!(server.drafts.len(), 1);

    // renamed by an event that both get
    for device in &both {
        let db = device.db.lock();
        drafts::rename(&db, 1, "topic:3:lunch", &topic("Dinner")).unwrap();
    }
    settle(&mut server, &mut both);
    for device in &mut both {
        assert_eq!(device.shown().len(), 1);
    }
    assert_eq!(server.drafts.len(), 1);

    // sent
    both[1].write("Dinner", "", 3);
    settle(&mut server, &mut both);
    assert!(both[0].shown().is_empty() && server.drafts.is_empty());
}

#[test]
fn what_two_devices_write_offline_is_kept() {
    let mut server = Server::default();
    let mut both = [Device::new(), Device::new()];
    both[0].write("a", "start", 1);
    settle(&mut server, &mut both);
    both[0].write("a", "from the first", 2);
    both[1].write("a", "from the second", 3);
    settle(&mut server, &mut both);
    for device in &mut both {
        assert_eq!(device.shown(), ["a: from the first", "a: from the second"]);
    }
    // sent on one, written on the other
    both[0].write("b", "start", 4);
    settle(&mut server, &mut both);
    both[0].write("b", "", 5);
    both[1].write("b", "more", 6);
    settle(&mut server, &mut both);
    assert!(both[0].shown().contains(&"b: more".to_owned()));
}

#[test]
fn changes_since_the_last_run_are_not_a_conflict() {
    let mut device = Device::new();
    let mut server = Server::default();
    device.write("a", "start", 1);
    settle(&mut server, std::slice::from_mut(&mut device));
    // the app ends and starts again
    device.sync = DraftSync::default();
    device.write("a", "start and more", 2);
    device.reconcile();
    assert_eq!(device.shown(), ["a: start and more"]);
    assert!(matches!(device.next(), Some(Push::Edit(1, _))));

    // an event about something else while the text is newer than the server's
    device.store.drafts.insert(9, on_server(9, "b", "other"));
    device.reconcile();
    assert_eq!(device.shown(), ["a: start and more", "b: other"]);
}

#[test]
fn a_draft_sent_while_it_is_on_its_way_does_not_return() {
    let mut device = Device::new();
    let mut server = Server::default();
    device.write("a", "text", 1);
    let push = device.next().unwrap();
    let answer = server.get(&push, std::slice::from_mut(&mut device));
    device.write("a", "", 2);
    device.answered(push, answer);
    assert!(device.shown().is_empty());
    settle(&mut server, std::slice::from_mut(&mut device));
    assert!(device.shown().is_empty() && server.drafts.is_empty());
    assert!(drafts::deleted(&device.db.lock(), 1).unwrap().is_empty());
}

#[test]
fn no_draft_is_lost_when_the_server_keeps_none() {
    let mut device = Device::new();
    let mut server = Server::default();
    device.write("a", "text", 1);
    settle(&mut server, std::slice::from_mut(&mut device));
    device.store.settings.enable_drafts_synchronization = false;
    device.store.drafts.clear();
    device.reconcile();
    assert_eq!(device.shown(), ["a: text"]);
    assert_eq!(device.next(), None);
    // on again
    device.store.settings.enable_drafts_synchronization = true;
    device.reconcile();
    assert!(matches!(device.next(), Some(Push::Create(_))));
}

#[test]
fn drafts_without_a_place_of_their_own() {
    let mut device = Device::new();
    for id in [1, 2] {
        device
            .store
            .drafts
            .insert(id, on_server(id, "a", &format!("n{id}")));
    }
    let mut none = on_server(3, "", "nobody");
    (none.kind, none.to) = (DraftType::None, vec![]);
    device.store.drafts.insert(3, none);
    device.reconcile();
    device.read();
    let realm = "https://a.example/".parse().unwrap();
    let rows = device.sync.rows(&device.store, &realm);
    let rows: Vec<_> = rows
        .iter()
        .map(|r| (&r.id, r.target.is_some(), &*r.text))
        .collect();
    let here = DraftId::Here("topic:3:a".into());
    // the newest gets the place
    let expected = [
        (&DraftId::Server(3), false, "nobody"),
        (&here, true, "n2"),
        (&DraftId::Server(1), true, "n1"),
    ];
    assert_eq!(rows, expected);
    // a thread that does not exist yet stays here
    let new = TimelineTarget::NewThread {
        channel_id: GENERAL,
        message_id: 5,
        name: String::new(),
    };
    drafts::save(&device.db.lock(), 1, ME, &new, &text("x"), 9).unwrap();
    assert_eq!(device.next(), None);
}

#[test]
fn an_answer_can_come_before_the_event() {
    let mut device = Device::new();
    let mut server = Server::default();
    device.write("a", "old", 1);
    settle(&mut server, std::slice::from_mut(&mut device));
    device.write("a", "new", 2);
    let push = device.next().unwrap();
    let answer = server.get(&push, std::slice::from_mut(&mut device));
    device.answered(push, answer);
    // about something else
    device.reconcile();
    assert_eq!(device.shown(), ["a: new"]);
    settle(&mut server, std::slice::from_mut(&mut device));
    assert_eq!(device.shown(), ["a: new"]);
}

/// Whatever happens in whatever order, all agree in the end.
#[test]
fn devices_agree_after_anything() {
    for seed in 1..=300 {
        let mut random = random(seed);
        let mut server = Server::default();
        let mut devices = [Device::new(), Device::new()];
        let mut waiting: Vec<(usize, Push, std::result::Result<Option<u64>, Error>)> = vec![];
        let mut last = [String::new(), String::new()];
        for step in 0..60 {
            let i = random(2);
            match random(7) {
                0 | 1 => {
                    let name = ["a", "b"][random(2)];
                    let content = match random(4) {
                        0 => String::new(),
                        _ => format!("{seed} {i} {step}"),
                    };
                    devices[i].write(name, &content, step);
                    last[i] = format!("{name}: {content}");
                }
                2 | 3 => {
                    devices[i].event();
                }
                4 if !waiting.iter().any(|(j, ..)| *j == i) => {
                    if let Some(push) = devices[i].next() {
                        let answer = server.get(&push, &mut devices);
                        waiting.push((i, push, answer));
                    }
                }
                5 => {
                    if let Some(at) = waiting.iter().position(|(j, ..)| *j == i) {
                        let (_, push, answer) = waiting.remove(at);
                        let answer = if random(4) == 0 { Err(lost()) } else { answer };
                        devices[i].answered(push, answer);
                    }
                }
                // the app starts again, and the answer never comes
                6 if random(4) == 0 => {
                    waiting.retain(|(j, ..)| *j != i);
                    devices[i].sync = DraftSync::default();
                    devices[i].events.clear();
                    devices[i].store.drafts = server.drafts.clone();
                    devices[i].reconcile();
                }
                _ => {}
            }
        }
        for (i, push, answer) in waiting {
            devices[i].answered(push, answer);
        }
        settle(&mut server, &mut devices);
        let expected: Vec<_> = {
            let drafts = server.drafts.values();
            let mut all: Vec<_> = drafts
                .map(|d| format!("{}: {}", d.topic, d.content))
                .collect();
            all.sort();
            all
        };
        for device in &mut devices {
            assert_eq!(device.shown(), expected, "seed {seed}");
        }
        // what is written last with nothing after it is there
        for i in [0, 1] {
            let name = ["a", "b"][i];
            devices[i].write(name, "the end", 100);
            settle(&mut server, &mut devices);
            let shown = devices[1 - i].shown();
            assert!(shown.contains(&format!("{name}: the end")), "seed {seed}");
        }
    }
}

/// Another client writes, and an open composer shows it; and the other way round.
#[test]
fn live_drafts_follow_other_clients() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        "erin@zooslack.test".into(),
        "zooslack-dev-password".into(),
    );
    let erin = block_on(login).unwrap().id;
    let web = core.session.client(erin).unwrap().unwrap();
    let _states = core.connect(erin).unwrap();
    let until = |what: &str, done: &mut dyn FnMut() -> bool| {
        let start = std::time::Instant::now();
        while !done() {
            assert!(start.elapsed().as_secs() < 20, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    until("snapshot", &mut || {
        core.read_live(erin, |live| live.store.is_some()).unwrap()
    });
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let target = topic(&format!("Drafts {now}"));
    let TimelineTarget::Topic { topic: name, .. } = &target else {
        unreachable!()
    };
    let updates = core.drafts(erin).unwrap();
    let mut rows = vec![];
    let mut shown = || {
        while let Ok(diffs) = updates.try_recv() {
            apply(&mut rows, diffs);
        }
        let ours = |row: &&DraftRow| row.target.as_ref() == Some(&target);
        let texts = rows
            .iter()
            .filter(ours)
            .map(|row: &DraftRow| row.text.clone());
        texts.collect::<Vec<_>>()
    };
    let on_server = || {
        let web = web.clone();
        let all = block_on(core.run(async move { Ok(web.drafts().await?) })).unwrap();
        let ours = all.into_iter().filter(|draft| draft.topic == *name);
        ours.collect::<Vec<_>>()
    };

    let composer = core.composer(erin, target.clone()).unwrap();
    let mut draft = self::on_server(0, name, "elsewhere");
    draft.id = None;
    let (client, new) = (web.clone(), draft.clone());
    let id = block_on(core.run(async move { Ok(client.create_draft(&new).await?) })).unwrap();
    until("the draft", &mut || shown() == ["elsewhere"]);
    until("the text field", &mut || composer.text() == "elsewhere");

    composer.edit("elsewhere, then here");
    until("the server", &mut || {
        let all = on_server();
        all.len() == 1 && all[0].id == Some(id) && all[0].content == "elsewhere, then here"
    });
    draft.content = "elsewhere again".into();
    let client = web.clone();
    block_on(core.run(async move { Ok(client.edit_draft(id, &draft).await?) })).unwrap();
    until("the edit", &mut || composer.text() == "elsewhere again");
    assert_eq!(shown(), ["elsewhere again"]);

    let client = web.clone();
    block_on(core.run(async move { Ok(client.delete_draft(id).await?) })).unwrap();
    until("the end", &mut || {
        composer.text().is_empty() && shown().is_empty()
    });

    composer.edit("made here");
    until("a new one", &mut || on_server().len() == 1);
    let key = key(&target.place(0));
    core.delete_draft(erin, &DraftId::Here(key)).unwrap();
    assert_eq!(composer.text(), "");
    until("nothing on the server", &mut || on_server().is_empty());
    assert!(shown().is_empty());
}
