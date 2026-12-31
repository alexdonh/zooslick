//! Asks the relay as Zulip's `send_to_push_bouncer` does, with stand-ins for Apple and
//! Google.

use std::{fs, path::PathBuf};

use aws_lc_rs::{
    encoding::{AsDer, Pkcs8V1Der},
    rand::SystemRandom,
    rsa,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, body_string_contains, header, method, path},
};
use zooslick_push_proto::{Registration, TokenKind, token_id};

use crate::{
    config::{ApnsConfig, FcmConfig},
    *,
};

const REALM: &str = "e502dde1-74fc-44b3-9e3a-114c41ed3ea4";
const IOS: &str = "aabbccdd";
const ANDROID: &str = "android:token";

struct Test {
    url: String,
    /// Apple and Google.
    phones: MockServer,
    key: RelayKey,
    http: reqwest::Client,
    files: PathBuf,
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.files);
    }
}

fn pem(der: &[u8]) -> String {
    let body = BASE64_STANDARD.encode(der);
    format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n")
}

impl Test {
    async fn new() -> Self {
        Self::with(true).await
    }

    async fn with(credentials: bool) -> Self {
        let phones = MockServer::start().await;
        let key = RelayKey::generate();
        let name = format!("zooslick-relay-{}", token_id(&key.public_base64()));
        let files = std::env::temp_dir().join(name.replace('/', "_"));
        fs::create_dir_all(&files).unwrap();

        let apple =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new());
        fs::write(files.join("apple.p8"), pem(apple.unwrap().as_ref())).unwrap();
        let google = rsa::KeyPair::generate(rsa::KeySize::Rsa2048).unwrap();
        let google: Pkcs8V1Der = google.as_der().unwrap();
        let account = json!({
            "project_id": "zooslick",
            "client_email": "relay@example.com",
            "private_key": pem(google.as_ref()),
            "token_uri": format!("{}/token", phones.uri()),
        });
        fs::write(files.join("google.json"), account.to_string()).unwrap();

        let servers = [("server", "secret"), ("other", "other-secret")];
        let relay = Relay::new(Config {
            listen: String::new(),
            database: ":memory:".into(),
            servers: servers.map(|(id, key)| (id.into(), key.into())).into(),
            registration_keys: vec![RelayKey::generate().secret_base64(), key.secret_base64()],
            apns: credentials.then(|| ApnsConfig {
                key_file: files.join("apple.p8"),
                key_id: "KEY".into(),
                team_id: "TEAM".into(),
                url: phones.uri(),
            }),
            fcm: credentials.then(|| FcmConfig {
                service_account_file: files.join("google.json"),
                url: phones.uri(),
            }),
        })
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router(relay)).await });
        Self {
            url,
            phones,
            key,
            http: reqwest::Client::new(),
            files,
        }
    }

    fn request(&self, method: Method, endpoint: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}/api/v1/remotes/{endpoint}", self.url))
            .basic_auth("server", Some("secret"))
    }

    async fn report(&self, realms: Value) -> (StatusCode, Value) {
        let form = [
            ("realm_counts", "[]".to_owned()),
            ("installation_counts", "[]".to_owned()),
            ("realmauditlog_rows", "[]".to_owned()),
            ("realms", realms.to_string()),
            ("version", "\"13.5\"".to_owned()),
            ("api_feature_level", "530".to_owned()),
        ];
        answer(self.request(Method::POST, "server/analytics").form(&form)).await
    }

    fn registration(&self, token: &str, timestamp: u64) -> Vec<(&'static str, String)> {
        let ios = token == IOS;
        let registration = Registration {
            token_kind: if ios { TokenKind::Apns } else { TokenKind::Fcm },
            token: token.into(),
            timestamp,
            ios_app_id: ios.then(|| "com.zooslick.app".into()),
        };
        let public = self.key.public_base64();
        vec![
            ("realm_uuid", REALM.into()),
            ("token_id", token_id(token)),
            (
                "encrypted_push_registration",
                registration.seal(&public).unwrap(),
            ),
            ("bouncer_public_key", public),
        ]
    }

    async fn register(&self, form: &[(&'static str, String)]) -> (StatusCode, Value) {
        answer(self.request(Method::POST, "push/e2ee/register").form(form)).await
    }

    async fn notify(&self, pushes: Value) -> (StatusCode, Value) {
        let body = json!({ "realm_uuid": REALM, "push_requests": pushes });
        answer(self.request(Method::POST, "push/e2ee/notify").json(&body)).await
    }

    /// A realm with one iPhone and one Android phone.
    async fn with_devices(credentials: bool) -> Self {
        let test = Self::with(credentials).await;
        test.report(json!([{ "uuid": REALM }])).await;
        for token in [IOS, ANDROID] {
            let (status, body) = test.register(&test.registration(token, now())).await;
            assert_eq!(status, 200, "{body}");
        }
        test
    }

    async fn google_gives_token(&self) {
        let token = json!({ "access_token": "google", "expires_in": 3599, "token_type": "Bearer" });
        Mock::given(path("/token"))
            .and(body_string_contains("jwt-bearer"))
            .respond_with(ResponseTemplate::new(200).set_body_json(token))
            .expect(1)
            .mount(&self.phones)
            .await;
    }
}

/// Zulip parses each answer as JSON and needs a `msg` in it.
async fn answer(request: reqwest::RequestBuilder) -> (StatusCode, Value) {
    let response = request.send().await.unwrap();
    let status = response.status();
    let body: Value = response.json().await.unwrap();
    assert!(body["msg"].is_string(), "{body}");
    (status, body)
}

fn ios_push() -> Value {
    json!({
        "token_id": token_id(IOS),
        "http_headers": { "apns_priority": 10, "apns_push_type": "alert" },
        "payload": {
            "push_key_id": 10, "encrypted_data": "abc",
            "aps": { "mutable-content": 1, "alert": { "title": "New notification" }, "sound": "default" },
        },
    })
}

fn android_push() -> Value {
    json!({
        "token_id": token_id(ANDROID),
        "fcm_priority": "high",
        "payload": { "push_key_id": 20, "encrypted_data": "def" },
    })
}

#[tokio::test]
async fn refuses_strangers() {
    let test = Test::new().await;
    let url = format!("{}/api/v1/remotes/server/analytics/status", test.url);
    let requests = [
        test.http.get(&url),
        test.http.get(&url).bearer_auth("secret"),
        test.http.get(&url).basic_auth("server", Some("wrong")),
        test.http.get(&url).basic_auth("nobody", Some("secret")),
        test.http.get(&url).basic_auth("server", None::<&str>),
    ];
    for request in requests {
        let (status, body) = answer(request).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::UNAUTHORIZED, &json!("UNAUTHORIZED"))
        );
    }
}

#[tokio::test]
async fn every_error_is_json() {
    let test = Test::new().await;
    test.report(json!([{ "uuid": REALM }])).await;
    let post = |endpoint| test.request(Method::POST, endpoint);
    let requests = [
        (404, test.request(Method::GET, "push/notify")),
        (404, test.http.get(&test.url)),
        (405, test.request(Method::GET, "push/e2ee/notify")),
        (415, post("push/e2ee/register")),
        (
            422,
            post("push/e2ee/register").form(&[("realm_uuid", REALM)]),
        ),
        (415, post("push/e2ee/notify").body("{}")),
        (422, post("push/e2ee/notify").json(&json!({}))),
        (
            400,
            post("server/analytics").form(&[("realm_counts", "?"), ("installation_counts", "[]")]),
        ),
        (
            413,
            post("push/e2ee/notify").json(&json!({ "realm_uuid": "a".repeat(3 << 20) })),
        ),
    ];
    for (expected, request) in requests {
        let (status, body) = answer(request).await;
        assert_eq!(status, expected, "{body}");
        assert_eq!(body["code"], "BAD_REQUEST");
    }
}

#[tokio::test]
async fn analytics_turns_push_on() {
    let test = Test::new().await;
    let (status, body) = test
        .report(json!([{ "uuid": REALM, "id": 2 }, { "uuid": "bots" }]))
        .await;
    assert_eq!(status, 200);
    let on = json!({ "can_push": true, "expected_end_timestamp": null });
    assert_eq!(body["realms"], json!({ REALM: on, "bots": on }));
}

#[tokio::test]
async fn analytics_remembers_the_last_rows() {
    let test = Test::new().await;
    let status = || answer(test.request(Method::GET, "server/analytics/status"));
    let ids = |body: &Value| {
        [
            "last_realm_count_id",
            "last_installation_count_id",
            "last_realmauditlog_id",
        ]
        .map(|key| body[key].as_i64().unwrap())
    };
    assert_eq!(ids(&status().await.1), [0, 0, 0]);

    let form = [
        ("realm_counts", r#"[{"id": 5, "property": "a"}, {"id": 7}]"#),
        ("installation_counts", "[]"),
        ("realmauditlog_rows", r#"[{"id": 12}]"#),
        ("realms", "[]"),
    ];
    let upload = test.request(Method::POST, "server/analytics").form(&form);
    assert_eq!(answer(upload).await.0, 200);
    test.report(json!([])).await;
    assert_eq!(ids(&status().await.1), [7, 0, 12]);

    let url = format!("{}/api/v1/remotes/server/analytics/status", test.url);
    let other = test.http.get(url).basic_auth("other", Some("other-secret"));
    assert_eq!(ids(&answer(other).await.1), [0, 0, 0]);
}

#[tokio::test]
async fn a_realm_belongs_to_one_server() {
    let test = Test::with_devices(true).await;
    let post = |endpoint: &str| {
        let url = format!("{}/api/v1/remotes/{endpoint}", test.url);
        test.http
            .post(url)
            .basic_auth("other", Some("other-secret"))
    };
    let realms = json!([{ "uuid": REALM }]).to_string();
    let form = [
        ("realm_counts", "[]"),
        ("installation_counts", "[]"),
        ("realms", &realms),
    ];
    let (status, _) = answer(post("server/analytics").form(&form)).await;
    assert_eq!(status, 400);
    let body = json!({ "realm_uuid": REALM, "push_requests": [ios_push()] });
    let (status, body) = answer(post("push/e2ee/notify").json(&body)).await;
    assert_eq!(status, 403);
    assert_eq!(body["code"], "REMOTE_REALM_SERVER_MISMATCH_ERROR");
}

#[tokio::test]
async fn registers_more_than_once() {
    let test = Test::with_devices(true).await;
    let (status, _) = test.register(&test.registration(IOS, now())).await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn refuses_bad_registrations() {
    let test = Test::new().await;
    let good = test.registration(IOS, now());
    let with = |field: usize, value: String| {
        let mut form = good.clone();
        form[field].1 = value;
        form
    };
    let (status, body) = test.register(&good).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::FORBIDDEN, &json!("MISSING_REMOTE_REALM"))
    );

    test.report(json!([{ "uuid": REALM }])).await;
    let day = 24 * 60 * 60;
    let cases = [
        (with(1, token_id("another")), "BAD_REQUEST"),
        (with(2, "AAAA".into()), "BAD_REQUEST"),
        (
            with(3, RelayKey::generate().public_base64()),
            "INVALID_BOUNCER_PUBLIC_KEY",
        ),
        (test.registration(IOS, now() - day - 60), "REQUEST_EXPIRED"),
    ];
    for (form, code) in cases {
        let (status, body) = test.register(&form).await;
        assert_eq!(
            (status, &body["code"]),
            (StatusCode::BAD_REQUEST, &json!(code))
        );
    }
    let (status, _) = test
        .register(&test.registration(IOS, now() - day + 60))
        .await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn notify_needs_a_known_realm() {
    let test = Test::new().await;
    let (status, body) = test.notify(json!([])).await;
    assert_eq!(
        (status, &body["code"]),
        (StatusCode::FORBIDDEN, &json!("MISSING_REMOTE_REALM"))
    );
}

#[tokio::test]
async fn sends_to_both_kinds_of_phones() {
    let test = Test::with_devices(true).await;
    test.google_gives_token().await;
    Mock::given(method("POST"))
        .and(path("/3/device/aabbccdd"))
        .and(header("apns-topic", "com.zooslick.app"))
        .and(header("apns-push-type", "alert"))
        .and(header("apns-priority", "10"))
        .and(body_json(&ios_push()["payload"]))
        .respond_with(ResponseTemplate::new(200))
        .expect(2)
        .mount(&test.phones)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/projects/zooslick/messages:send"))
        .and(header("authorization", "Bearer google"))
        .and(body_json(json!({ "message": {
            "token": ANDROID,
            "data": { "push_key_id": "20", "encrypted_data": "def" },
            "android": { "priority": "HIGH" },
        } })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "name": "1" })))
        .expect(2)
        .mount(&test.phones)
        .await;

    // twice: the second time with the tokens from the first
    for _ in 0..2 {
        let unknown = json!({ "token_id": "AAAAAAAAAAE=", "fcm_priority": "normal",
            "payload": { "push_key_id": 1, "encrypted_data": "x" } });
        let (status, body) = test
            .notify(json!([ios_push(), android_push(), unknown]))
            .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            json!({
                "result": "success", "msg": "",
                "apple_successfully_sent_count": 1,
                "android_successfully_sent_count": 1,
                "delete_token_ids": ["AAAAAAAAAAE="],
                "realm_push_status": { "can_push": true, "expected_end_timestamp": null },
            })
        );
    }
    let requests = test.phones.received_requests().await.unwrap();
    let tokens: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path().starts_with("/3/"))
        .map(|r| r.headers["authorization"].to_str().unwrap())
        .collect();
    assert_eq!(
        tokens[0], tokens[1],
        "Apple refuses tokens that change often"
    );
    let header = jsonwebtoken::decode_header(tokens[0].strip_prefix("Bearer ").unwrap()).unwrap();
    assert_eq!(header.kid.as_deref(), Some("KEY"));
}

#[tokio::test]
async fn removal_wakes_the_app_on_ios() {
    let test = Test::with_devices(true).await;
    Mock::given(path("/3/device/aabbccdd"))
        .and(header("apns-push-type", "background"))
        .and(header("apns-priority", "5"))
        .and(body_json(json!({
            "push_key_id": 10, "encrypted_data": "abc", "aps": { "content-available": 1 },
        })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&test.phones)
        .await;
    let mut push = ios_push();
    push["http_headers"] = json!({ "apns_priority": 5, "apns_push_type": "background" });
    push["payload"]["aps"] = json!({ "mutable-content": 1 });
    let (_, body) = test.notify(json!([push])).await;
    assert_eq!(body["apple_successfully_sent_count"], 1);
}

#[tokio::test]
async fn forgets_only_dead_tokens() {
    let unregistered = json!({ "error": { "code": 404, "status": "NOT_FOUND", "details": [
        { "@type": "type.googleapis.com/google.firebase.fcm.v1.FcmError", "errorCode": "UNREGISTERED" },
    ] } });
    let quota = json!({ "error": { "code": 429, "status": "RESOURCE_EXHAUSTED" } });
    let cases = [
        (
            410,
            json!({ "reason": "Unregistered", "timestamp": 1 }),
            404,
            unregistered,
            true,
        ),
        (
            403,
            json!({ "reason": "ExpiredProviderToken" }),
            429,
            quota,
            false,
        ),
        (503, json!("?"), 500, json!("?"), false),
    ];
    for (apple, apple_body, google, google_body, dead) in cases {
        let test = Test::with_devices(true).await;
        test.google_gives_token().await;
        for (route, status, body) in [
            ("/3/device/aabbccdd", apple, apple_body),
            ("/v1/projects/zooslick/messages:send", google, google_body),
        ] {
            Mock::given(path(route))
                .respond_with(ResponseTemplate::new(status).set_body_json(body))
                .mount(&test.phones)
                .await;
        }
        let mut both = [token_id(IOS), token_id(ANDROID)];
        both.sort();
        for _ in 0..2 {
            let (status, body) = test.notify(json!([ios_push(), android_push()])).await;
            assert_eq!(status, 200);
            assert_eq!(body["apple_successfully_sent_count"], 0);
            assert_eq!(body["android_successfully_sent_count"], 0);
            let expected = if dead { json!(both) } else { json!([]) };
            assert_eq!(body["delete_token_ids"], expected, "{apple}");
        }
        if dead {
            // the phone may get the same token again
            let (status, _) = test.register(&test.registration(IOS, now())).await;
            assert_eq!(status, 200);
            let (_, body) = test.notify(json!([ios_push()])).await;
            let requests = test.phones.received_requests().await.unwrap();
            let asked = requests.iter().filter(|r| r.url.path().starts_with("/3/"));
            assert_eq!(asked.count(), 2, "{body}");
        }
    }
}

#[tokio::test]
async fn without_credentials_nothing_is_forgotten() {
    let test = Test::with_devices(false).await;
    let (status, body) = test.notify(json!([ios_push(), android_push()])).await;
    assert_eq!(status, 200);
    assert_eq!(body["delete_token_ids"], json!([]));
    assert_eq!(body["apple_successfully_sent_count"], 0);
}
