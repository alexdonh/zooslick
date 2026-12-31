//! From one person to the phone of another, through a real Zulip server and the relay. Run
//! it with `dev/push/test.sh`, which changes the server in `dev/zulip` for it.

#[allow(dead_code)]
mod common;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use common::{Secrets, account, core_with};
use futures_executor::block_on;
use zooslick_core::{
    PushSetup, PushState, open_push,
    push_proto::{MessagePayload, Payload, Recipient},
    vm::TimelineTarget,
};

fn until<T>(what: &str, mut ask: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(answer) = ask() {
            return answer;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "no {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs dev/push/test.sh"]
fn live_push() {
    let env = |name| std::env::var(name).expect("run dev/push/test.sh");
    let secrets = Arc::new(Secrets::default());
    let core = core_with(secrets.clone()).expect("ZULIP_LIVE=1");
    // what the stand-in for Google was asked to deliver, one per line
    let delivered = env("ZOOSLICK_PUSH_DELIVERED");
    let token = format!("token-{}", std::process::id());
    let opened = || -> Vec<Payload> {
        let lines = std::fs::read_to_string(&delivered).unwrap_or_default();
        lines
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .filter(|message| message["token"] == *token)
            .map(|message| {
                let id = message["data"]["push_key_id"].as_str().unwrap();
                let data = message["data"]["encrypted_data"].as_str().unwrap();
                open_push(&*secrets, id.parse().unwrap(), data)
                    .unwrap()
                    .payload
            })
            .collect()
    };

    let (erin, bob) = (account(&core, "erin"), account(&core, "bob"));
    core.set_push_setup(Some(PushSetup {
        relay_public_key: env("ZOOSLICK_RELAY_KEY"),
        token: token.clone(),
        ios_app_id: None,
    }));
    until("registration", || match core.push_state(erin).unwrap() {
        PushState::On => Some(()),
        PushState::Off => None,
        PushState::Failed { code } => panic!("{code}"),
    });

    block_on(core.send_test_push(erin)).unwrap();
    until("test", || {
        let is_test = |payload: &Payload| matches!(payload, Payload::Test(_));
        opened().iter().any(is_test).then_some(())
    });

    let me = |account| until("account", || core.me(account).ok()).id;
    let (erin_id, bob_id) = (me(erin), me(bob));
    let text = format!("psst {token}");
    let to_erin = TimelineTarget::Dm {
        user_ids: vec![erin_id],
    };
    core.send_message(bob, to_erin, text.clone()).unwrap();
    let message: MessagePayload = until("message", || {
        opened().into_iter().find_map(|payload| match payload {
            Payload::Message(message) if message.content == text => Some(message),
            _ => None,
        })
    });
    assert_eq!((message.user_id, message.sender_id), (erin_id, bob_id));
    let mut both = vec![erin_id, bob_id];
    both.sort();
    let recipient_user_ids = both;
    assert_eq!(message.recipient, Recipient::Direct { recipient_user_ids });

    let from_bob = TimelineTarget::Dm {
        user_ids: vec![bob_id],
    };
    block_on(core.mark_read(erin, Some(from_bob))).unwrap();
    until("removal", || {
        let is_ours = |payload: &Payload| matches!(payload, Payload::Remove(r) if r.message_ids.contains(&message.message_id));
        opened().iter().any(is_ours).then_some(())
    });

    // takes the devices off the server again
    for account in [erin, bob] {
        core.remove_account(account).unwrap();
    }
    std::thread::sleep(Duration::from_secs(2));
}
