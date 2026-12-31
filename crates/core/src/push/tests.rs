use std::sync::Mutex;

use zooslick_push_proto::RelayKey;

use super::*;
use crate::{db::Db, session::tests::MemorySecrets};

const NOW: u64 = 1_800_000_000;

struct Test {
    session: Arc<Session>,
    secrets: Arc<MemorySecrets>,
    relay: RelayKey,
    server: Fake,
    /// As the server reports them.
    devices: HashMap<u64, Device>,
    registrar: Registrar,
}

type Sent = (u64, Option<PushKeyFields>, Option<PushTokenFields>);

#[derive(Default)]
struct Fake {
    added: Mutex<u64>,
    sent: Mutex<Vec<Sent>>,
    /// The next answer.
    error: Mutex<Option<zooslick_api::Error>>,
}

impl Server for Fake {
    async fn add_device(&self) -> zooslick_api::Result<u64> {
        let mut added = self.added.lock().unwrap();
        *added += 1;
        Ok(*added)
    }

    async fn register(
        &self,
        device_id: u64,
        key: Option<PushKeyFields>,
        token: Option<PushTokenFields>,
    ) -> zooslick_api::Result<()> {
        self.sent.lock().unwrap().push((device_id, key, token));
        self.error.lock().unwrap().take().map_or(Ok(()), Err)
    }
}

impl Test {
    fn new() -> Self {
        let secrets = Arc::new(MemorySecrets::default());
        let session = Arc::new(Session::new(Db::in_memory(), secrets.clone()));
        session
            .db
            .lock()
            .execute_batch(
                "INSERT INTO accounts VALUES
                    (3, 'https://a.example/', '', '', 8, '', 517, '', 0),
                    (4, 'https://b.example/', '', '', 8, '', 517, '', 0);",
            )
            .unwrap();
        Self {
            registrar: Registrar::new(session.clone(), 3),
            session,
            secrets,
            relay: RelayKey::generate(),
            server: Fake::default(),
            devices: HashMap::new(),
        }
    }

    fn setup(&self, token: &str) -> PushSetup {
        PushSetup {
            relay_public_key: self.relay.public_base64(),
            token: token.into(),
            ios_app_id: None,
        }
    }

    /// What was sent, if anything.
    async fn update(&mut self, token: &str, now: u64) -> Option<Sent> {
        let setup = self.setup(token);
        let update = self
            .registrar
            .update(&self.server, &setup, &self.devices, now);
        let _ = update.await;
        self.server.sent.lock().unwrap().pop()
    }

    /// The events that follow when everything went well.
    fn accept(&mut self, sent: &Sent) {
        let device = self.devices.entry(sent.0).or_default();
        if let Some(key) = &sent.1 {
            device.push_key_id = Some(key.push_key_id.into());
        }
        if let Some(token) = &sent.2 {
            device.push_token_id = Some(token.token_id.clone());
            device.pending_push_token_id = None;
            device.push_registration_error_code = None;
        }
    }

    async fn registered() -> (Self, Sent) {
        let mut test = Self::new();
        let sent = test.update("one", NOW).await.unwrap();
        test.accept(&sent);
        (test, sent)
    }

    fn key_count(&self) -> i64 {
        let sql = "SELECT count(*) FROM push_key WHERE account_id = 3";
        let db = self.session.db.lock();
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }
}

fn refusal() -> zooslick_api::Error {
    zooslick_api::Error::Api {
        code: "PUSH_SERVICE_NOT_CONFIGURED".into(),
        msg: String::new(),
        status: 400,
    }
}

#[tokio::test]
async fn first_registration_sends_key_and_token() {
    let mut test = Test::new();
    let sent = test.update("one", NOW).await.unwrap();
    let (device_id, Some(key), Some(token)) = &sent else {
        panic!("something is missing");
    };
    assert_eq!(*device_id, 1);
    assert_eq!(token.token_kind, "fcm");
    assert_eq!(token.token_id, token_id("one"));
    let opened = test.relay.open(&token.encrypted_push_registration).unwrap();
    assert_eq!((&*opened.token, opened.timestamp), ("one", NOW));
    let stored = test.session.current_push_key(3, None, NOW as i64).unwrap();
    assert_eq!(
        (key.push_key_id, &key.push_key),
        (stored.0, &stored.1.to_base64())
    );

    // before and after the event
    assert!(test.update("one", NOW).await.is_none());
    test.accept(&sent);
    assert!(test.update("one", NOW).await.is_none());
    // and when the app starts again
    test.registrar = Registrar::new(test.session.clone(), 3);
    assert!(test.update("one", NOW).await.is_none());
    assert_eq!(*test.server.added.lock().unwrap(), 1);
}

#[tokio::test]
async fn iphones_name_their_app() {
    let mut test = Test::new();
    let setup = PushSetup {
        ios_app_id: Some("com.zooslick.app".into()),
        ..test.setup("aabb")
    };
    test.registrar
        .update(&test.server, &setup, &test.devices, NOW)
        .await
        .unwrap();
    let sent = test.server.sent.lock().unwrap().pop().unwrap();
    let token = sent.2.unwrap();
    assert_eq!(token.token_kind, "apns");
    let opened = test.relay.open(&token.encrypted_push_registration).unwrap();
    assert_eq!(opened.ios_app_id.as_deref(), Some("com.zooslick.app"));
}

#[tokio::test]
async fn a_changed_token_is_sent_alone() {
    let (mut test, _) = Test::registered().await;
    let (_, key, token) = test.update("two", NOW).await.unwrap();
    assert!(key.is_none());
    assert_eq!(token.unwrap().token_id, token_id("two"));
}

#[tokio::test]
async fn waits_while_the_server_registers_a_token() {
    let (mut test, _) = Test::registered().await;
    let device = test.devices.get_mut(&1).unwrap();
    device.pending_push_token_id = Some(token_id("two"));
    assert!(test.update("two", NOW).await.is_none());
    assert!(test.update("three", NOW).await.is_none());
    let device = test.devices.get_mut(&1).unwrap();
    device.push_token_id = device.pending_push_token_id.take();
    assert!(test.update("three", NOW).await.is_some());
}

#[tokio::test]
async fn a_new_key_every_month_takes_the_token_along() {
    let (mut test, first) = Test::registered().await;
    let first_id = first.1.as_ref().unwrap().push_key_id;
    let day = DAY as u64;
    assert!(test.update("one", NOW + 29 * day).await.is_none());

    let month = NOW + 30 * day;
    let second = test.update("one", month).await.unwrap();
    assert_ne!(second.1.as_ref().unwrap().push_key_id, first_id);
    assert!(second.2.is_some());
    test.accept(&second);
    assert!(test.update("one", month).await.is_none());

    // the old one can still open what comes late
    let name = secret::push_key(first_id);
    assert!(test.update("one", month + 29 * day).await.is_none());
    assert!(test.secrets.get(name.clone()).unwrap().is_some());
    let third = test.update("one", month + 30 * day).await.unwrap();
    assert!(test.secrets.get(name).unwrap().is_none());
    assert!(third.1.is_some());
    assert_eq!(test.key_count(), 2);
}

#[test]
fn keys_do_not_pile_up_when_the_server_never_takes_them() {
    let test = Test::new();
    for day in 0..400 {
        let now = NOW as i64 + day * DAY;
        test.session.current_push_key(3, None, now).unwrap();
    }
    assert!(test.key_count() <= 3, "{}", test.key_count());
}

#[tokio::test]
async fn a_lost_key_is_replaced() {
    let (mut test, sent) = Test::registered().await;
    let id = sent.1.unwrap().push_key_id;
    test.secrets.delete(secret::push_key(id)).unwrap();
    let (_, key, _) = test.update("one", NOW + 1).await.unwrap();
    assert_ne!(key.unwrap().push_key_id, id);
}

#[tokio::test]
async fn an_error_of_the_relay_does_not_loop() {
    let (mut test, _) = Test::registered().await;
    let device = test.devices.get_mut(&1).unwrap();
    device.push_registration_error_code = Some("INVALID_BOUNCER_PUBLIC_KEY".into());
    assert!(test.update("one", NOW).await.is_some());
    assert!(test.update("one", NOW).await.is_none());
    // an update of the app can bring another key of the relay
    test.relay = RelayKey::generate();
    let (_, key, token) = test.update("one", NOW).await.unwrap();
    assert!(key.is_none());
    let token = token.unwrap();
    assert_eq!(token.bouncer_public_key, test.relay.public_base64());
}

#[tokio::test]
async fn asks_again_only_after_errors_that_pass() {
    let mut test = Test::new();
    let bad_gateway = zooslick_api::Error::Malformed {
        status: 502,
        detail: String::new(),
    };
    *test.server.error.lock().unwrap() = Some(bad_gateway);
    assert!(test.update("one", NOW).await.is_some());
    *test.server.error.lock().unwrap() = Some(refusal());
    assert!(test.update("one", NOW).await.is_some());
    assert!(test.update("one", NOW).await.is_none());

    assert!(is_final(&refusal().into()));
    assert!(is_final(&zooslick_push_proto::Error::BadKey.into()));
    assert!(!is_final(&Error::Secret("locked".into())));
}

#[tokio::test]
async fn a_device_that_the_server_forgot_is_made_anew() {
    let (mut test, _) = Test::registered().await;
    test.registrar = Registrar::new(test.session.clone(), 3);
    for expected in [2, 3] {
        // the second time while the app runs
        test.devices.clear();
        let sent = test.update("one", NOW).await.unwrap();
        assert_eq!(sent.0, expected);
        assert!(sent.1.is_some() && sent.2.is_some());
        test.accept(&sent);
        assert!(test.update("one", NOW).await.is_none());
    }
}

#[tokio::test]
async fn an_expired_registration_is_made_again_later() {
    let (mut test, _) = Test::registered().await;
    let day = DAY as u64;
    assert!(test.update("two", NOW).await.is_some());
    let device = test.devices.get_mut(&1).unwrap();
    device.pending_push_token_id = Some(token_id("two"));
    device.push_registration_error_code = Some("REQUEST_EXPIRED".into());
    let (_, _, token) = test.update("two", NOW + day).await.unwrap();
    let sealed = token.unwrap().encrypted_push_registration;
    assert_eq!(test.relay.open(&sealed).unwrap().timestamp, NOW + day);
    assert!(test.update("two", NOW + day + 1).await.is_none());
}

#[test]
fn opens_notifications_with_the_account_of_the_key() {
    let test = Test::new();
    let (id, _) = test.session.current_push_key(4, None, NOW as i64).unwrap();
    let secrets = &*test.secrets;
    // made with the key of the test in `zooslick-push-proto`
    let mut secret = 4_i64.to_le_bytes().to_vec();
    secret.push(0x31);
    secret.extend(0..32);
    secrets.set(secret::push_key(id), secret).unwrap();
    let opened = open_push(secrets, id, PAYLOAD).unwrap();
    assert_eq!(opened.account_id, 4);
    assert!(matches!(opened.payload, Payload::Message(m) if m.message_id == 45));

    let missing = open_push(secrets, id.wrapping_add(1), PAYLOAD);
    assert!(matches!(missing, Err(Error::NoPushKey)));
    let damaged = open_push(secrets, id, "AAAA");
    assert!(matches!(damaged, Err(Error::Push(_))));
}

#[test]
fn signing_out_deletes_the_keys_of_that_account() {
    let core = crate::tests::core_with(Default::default());
    let session = &core.session;
    session
        .db
        .lock()
        .execute_batch(
            "INSERT INTO accounts VALUES
                (3, 'https://a.example/', '', '', 8, '', 517, '', 0),
                (4, 'https://b.example/', '', '', 8, '', 517, '', 0);",
        )
        .unwrap();
    let [ours, other] = [3, 4].map(|account| {
        session.set_push_device(account, 7).unwrap();
        session.current_push_key(account, None, 0).unwrap().0
    });
    core.remove_account(3).unwrap();
    let get = |id| session.secrets.get(secret::push_key(id)).unwrap();
    assert!(get(ours).is_none());
    assert!(get(other).is_some());
    assert_eq!(session.push_device(3).unwrap(), None);
    assert_eq!(session.push_device(4).unwrap(), Some(7));
}

#[test]
fn tells_the_state_from_events() {
    let core = crate::tests::core_with(Default::default());
    let db = core.session.db.lock();
    db.execute_batch(
        "INSERT INTO accounts VALUES (3, 'https://a.example/', '', '', 8, '', 517, '', 0);",
    )
    .unwrap();
    drop(db);
    let json = include_str!("../../../zulip-api/tests/fixtures/register_13.5.json");
    let live = core.pretend(3, serde_json::from_str(json).unwrap());
    assert_eq!(core.push_state(3).unwrap(), PushState::Off);

    core.session.set_push_device(3, 9001).unwrap();
    let event = |fields: serde_json::Value| {
        let mut event = serde_json::json!({ "id": 1, "type": "device", "device_id": 9001 });
        event
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        live.lock().event(event);
        core.push_state(3).unwrap()
    };
    let json = |text| serde_json::from_str(text).unwrap();
    assert_eq!(event(json(r#"{"op": "add"}"#)), PushState::Off);
    let pending = r#"{"op": "update", "push_key_id": 5, "pending_push_token_id": "AA=="}"#;
    assert_eq!(event(json(pending)), PushState::Off);
    let done = r#"{"op": "update", "push_token_id": "AA==", "pending_push_token_id": null}"#;
    assert_eq!(event(json(done)), PushState::On);
    let failed = r#"{"op": "update", "push_registration_error_code": "REQUEST_EXPIRED"}"#;
    let code = "REQUEST_EXPIRED".into();
    assert_eq!(event(json(failed)), PushState::Failed { code });
    let expired =
        r#"{"op": "update", "push_registration_error_code": null, "push_token_id": null}"#;
    assert_eq!(event(json(expired)), PushState::Off);
    assert_eq!(event(json(r#"{"op": "remove"}"#)), PushState::Off);
}

// The same as in `zooslick-push-proto`, made with PyNaCl.
const PAYLOAD: &str = "ZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXp7pHDxKWChbGBpQ53v4zYW13mb+qFb2KCM3KJK8BW+gykOhhiFh84qdchpLstk6qTtilXUOgtS9YmUZHxALDP/Bq7+2n188htlI8MTcL7B6js2+Ckfl1s65cz/Pd5g4YD2OuPkaMmaH13n6OxVJ4GXqY+5thKL+wDnN0pTq54x8FYMRvkksk8ffDPpfPyDY7lJzl9jeVqrPzNtAV9drr2/IBBOhEBKVR1p2yuLUkRVrIPyHkxNgri3RajA1xN1mMCVmcOacKaPRncgWRajZgNrLNkdogmq2A74RFiGQC9QN7IMQxhU6n3XeK0s5RNOpI7lftnskcOonmnoeYxlM49OrCp1pmVlmmTzONekzoMpz8dfmnI3HpVpKXmaivz4Vx40HQQ2cBaNw9QowJ1jpkwNpnsLNIyUDrPJhdmwkQDNQ9YKZwnyt+a92LQ3T9vkFxE7vMkHUcW4jxpWj17YxlOGTvqxrjSgAEJMSpkM13fEzjmCUjBSp4x9PzEVsOVAEg51ASAFrQqCOVT5YOsvKaTnmByUE5SgitSFounFQqpIiL4CwVG871rK4D4g1JJMSzHwi1VtcRZJxfmRiAO5ICUzb76NzQ==";
