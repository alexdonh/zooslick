use serde_json::{Value, json};

use super::*;

// Made with PyNaCl and keys that are used nowhere else:
// SecretBox(bytes(range(32))).encrypt(json, nonce=bytes(range(100, 124)))
const PAYLOAD: &str = "ZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXp7pHDxKWChbGBpQ53v4zYW13mb+qFb2KCM3KJK8BW+gykOhhiFh84qdchpLstk6qTtilXUOgtS9YmUZHxALDP/Bq7+2n188htlI8MTcL7B6js2+Ckfl1s65cz/Pd5g4YD2OuPkaMmaH13n6OxVJ4GXqY+5thKL+wDnN0pTq54x8FYMRvkksk8ffDPpfPyDY7lJzl9jeVqrPzNtAV9drr2/IBBOhEBKVR1p2yuLUkRVrIPyHkxNgri3RajA1xN1mMCVmcOacKaPRncgWRajZgNrLNkdogmq2A74RFiGQC9QN7IMQxhU6n3XeK0s5RNOpI7lftnskcOonmnoeYxlM49OrCp1pmVlmmTzONekzoMpz8dfmnI3HpVpKXmaivz4Vx40HQQ2cBaNw9QowJ1jpkwNpnsLNIyUDrPJhdmwkQDNQ9YKZwnyt+a92LQ3T9vkFxE7vMkHUcW4jxpWj17YxlOGTvqxrjSgAEJMSpkM13fEzjmCUjBSp4x9PzEVsOVAEg51ASAFrQqCOVT5YOsvKaTnmByUE5SgitSFounFQqpIiL4CwVG871rK4D4g1JJMSzHwi1VtcRZJxfmRiAO5ICUzb76NzQ==";
// SealedBox(PrivateKey(bytes(range(1, 33))).public_key).encrypt(json)
const RELAY_SECRET: &str = "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA=";
const RELAY_PUBLIC: &str = "B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9/AsrhtHHw=";
const SEALED: &str = "rSmzaCs5w4WGaX2dgwSILF1reYHeGq9jcoGQNd848h9FtbDQUNeiqASF4PGB9ed71/KOUweAzmtmwPNVbJjnUyAbItBWZJzLiDT7ZHdZ4ep3dgdLSpS8/UeBu2ZrOVpD2B6L+VtHplYbHItB4x6/X0ICWr+eV2KzlmdnZudTfnMQRBmTsgdbyDcBjx72Ho/+KXehD82T";

fn key() -> PushKey {
    let bytes: Vec<u8> = [0x31].into_iter().chain(0..32).collect();
    PushKey::from_bytes(&bytes).unwrap()
}

fn ios() -> Registration {
    Registration {
        token_kind: TokenKind::Apns,
        token: "aabbccdd".into(),
        timestamp: 1754385395,
        ios_app_id: Some("com.zooslick.app".into()),
    }
}

#[test]
fn opens_a_payload_from_pynacl() {
    let Payload::Message(message) = key().decrypt(PAYLOAD).unwrap() else {
        panic!("not a message");
    };
    assert_eq!(message.message_id, 45);
    assert_eq!(message.content, "@test_user_group");
    assert_eq!(
        message.mentioned_user_group_name.as_deref(),
        Some("test_user_group")
    );
    assert_eq!(
        message.recipient,
        Recipient::Channel {
            channel_id: 10,
            channel_name: Some("Denmark".into()),
            topic: "test".into(),
        }
    );
}

#[test]
fn refuses_damaged_payloads() {
    assert_eq!(
        PushKey::generate().decrypt(PAYLOAD),
        Err(Error::Decrypt),
        "another key"
    );
    for data in ["", "?", "AAAA", &PAYLOAD[..32], &PAYLOAD[..60]] {
        assert_eq!(key().decrypt(data), Err(Error::Decrypt), "{data}");
    }
}

#[test]
fn checks_push_keys() {
    let made = PushKey::generate();
    assert_eq!(PushKey::from_bytes(made.as_bytes()).unwrap(), made);
    assert_ne!(PushKey::generate(), made);
    assert_eq!(PushKey::from_bytes(&[0x31; 32]), Err(Error::BadKey));
    assert_eq!(PushKey::from_bytes(&[0x32; 33]), Err(Error::BadKey));
}

#[test]
fn token_id_is_the_start_of_the_hash() {
    assert_eq!(token_id("aabbccdd"), "LFvKLH5uQnM=");
}

#[test]
fn opens_a_sealed_box_from_pynacl() {
    let key = RelayKey::from_base64(RELAY_SECRET).unwrap();
    assert_eq!(key.public_base64(), RELAY_PUBLIC);
    assert_eq!(key.open(SEALED).unwrap(), ios());
    assert_eq!(RelayKey::generate().open(SEALED), Err(Error::Decrypt));
    assert_eq!(key.open("AAAA"), Err(Error::Decrypt));
}

#[test]
fn relay_takes_only_valid_registrations() {
    let relay = RelayKey::generate();
    let open = |change: &dyn Fn(&mut Registration)| {
        let mut registration = ios();
        change(&mut registration);
        relay.open(&registration.seal(&relay.public_base64()).unwrap())
    };
    let fcm = |r: &mut Registration| {
        r.token_kind = TokenKind::Fcm;
        r.token = "a:token_-".into();
        r.ios_app_id = None;
    };
    assert_eq!(open(&|_| ()).unwrap(), ios());
    assert!(open(&fcm).is_ok());

    let refused: [&dyn Fn(&mut Registration); 8] = [
        &|r| r.token.clear(),
        &|r| r.token = "ab".repeat(2049),
        &|r| r.token = "../aabb0".into(),
        &|r| r.token = "abc".into(),
        &|r| r.ios_app_id = None,
        &|r| r.ios_app_id = Some("a\r\nb".into()),
        &|r| r.ios_app_id = Some(String::new()),
        &|r| r.token_kind = TokenKind::Fcm,
    ];
    for (i, change) in refused.iter().enumerate() {
        assert_eq!(open(change), Err(Error::Malformed), "{i}");
    }
}

#[test]
fn hides_secrets_in_debug_output() {
    assert_eq!(format!("{:?}", key()), "PushKey(..)");
    assert_eq!(format!("{:?}", ios()), "Registration(Apns, ..)");
    let relay = RelayKey::from_base64(RELAY_SECRET).unwrap();
    assert!(!format!("{relay:?}").contains(RELAY_SECRET));
}

fn parse(json: Value) -> serde_json::Result<Payload> {
    serde_json::from_value(json)
}

fn direct() -> Value {
    json!({
        "type": "message", "realm_url": "https://zulip.example.com", "realm_name": "Example",
        "user_id": 10, "sender_id": 6, "sender_full_name": "aaron",
        "sender_avatar_url": "https://zulip.example.com/a.png", "recipient_type": "direct",
        "recipient_user_ids": [6, 10], "message_id": 46, "content": "hi", "time": 1754385290,
    })
}

#[test]
fn reads_every_payload_type() {
    let Payload::Message(message) = parse(direct()).unwrap() else {
        panic!("not a message");
    };
    assert_eq!(
        message.recipient,
        Recipient::Direct {
            recipient_user_ids: vec![6, 10]
        }
    );

    let base = json!({
        "realm_url": "https://zulip.example.com", "realm_name": "Example", "user_id": 10,
        "message_ids": [31, 32], "time": 1754577820,
    });
    let with_type = |name: &str| {
        let mut json = base.clone();
        json["type"] = name.into();
        parse(json).unwrap()
    };
    assert!(matches!(with_type("remove"), Payload::Remove(r) if r.message_ids == [31, 32]));
    assert!(matches!(with_type("test"), Payload::Test(t) if t.user_id == 10));
    assert_eq!(with_type("from_the_future"), Payload::Unknown);
}

#[test]
fn refuses_payloads_without_needed_fields() {
    for field in [
        "realm_url",
        "user_id",
        "message_id",
        "content",
        "recipient_user_ids",
    ] {
        let mut json = direct();
        json.as_object_mut().unwrap().remove(field);
        assert!(parse(json).is_err(), "{field}");
    }
}
