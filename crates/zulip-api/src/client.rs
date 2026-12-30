use std::{fmt, path::Path, time::Duration};

use reqwest::{Certificate, Method, RequestBuilder, Response, StatusCode, header};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use url::Url;

use crate::{Error, MIN_FEATURE_LEVEL, Result};

/// The feature level from which [`Client::send_message`] can be repeated.
pub const IDEMPOTENCY_KEYS: u32 = 529;

/// Whether the server knows the flag `hide_link_previews`.
pub fn can_hide_previews(feature_level: u32) -> bool {
    feature_level >= 510
}

pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Credentials {
    pub email: String,
    pub api_key: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credentials(..)")
    }
}

/// Talks to one realm, as one user or anonymously. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Client {
    http: reqwest::Client,
    realm: Url,
    credentials: Option<Credentials>,
    feature_level: u32,
}

impl Client {
    pub fn new(realm: Url, credentials: Option<Credentials>) -> Result<Self> {
        if realm.scheme() != "https" {
            return Err(Error::InsecureRealm(realm));
        }
        let dev_ca = cfg!(debug_assertions)
            .then(|| std::env::var_os("ZOOSLACK_DEV_CA"))
            .flatten();
        Self::build(realm, credentials, dev_ca.as_ref().map(Path::new))
    }

    pub(crate) fn build(
        realm: Url,
        credentials: Option<Credentials>,
        dev_ca: Option<&Path>,
    ) -> Result<Self> {
        let mut http = reqwest::Client::builder()
            .user_agent(user_agent())
            // well below TIMEOUT, to know that the server has not seen the request
            .connect_timeout(Duration::from_secs(10))
            .https_only(realm.scheme() == "https");
        if let Some(path) = dev_ca {
            let pem = std::fs::read(path)
                .unwrap_or_else(|e| panic!("ZOOSLACK_DEV_CA {}: {e}", path.display()));
            #[cfg(target_os = "android")]
            if realm.host_str() == Some("zulip.localhost") {
                let port = realm.port_or_known_default().unwrap_or(443);
                http = http.tls_certs_only([Certificate::from_pem(&pem)?]).resolve(
                    "zulip.localhost",
                    std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                );
            }
            #[cfg(not(target_os = "android"))]
            {
                http = http.tls_certs_merge([Certificate::from_pem(&pem)?]);
            }
        }
        Ok(Self {
            http: http.build()?,
            realm,
            credentials,
            feature_level: MIN_FEATURE_LEVEL,
        })
    }

    /// Turns on what newer servers can do. The level is in [`crate::Snapshot`].
    pub fn with_feature_level(mut self, feature_level: u32) -> Self {
        self.feature_level = feature_level;
        self
    }

    /// Whether [`Client::send_message`] with the same key is safe to repeat.
    pub fn has_idempotency_keys(&self) -> bool {
        self.feature_level >= IDEMPOTENCY_KEYS
    }

    pub fn realm(&self) -> &Url {
        &self.realm
    }

    pub(crate) async fn get<T: DeserializeOwned>(&self, path: &str, params: Params) -> Result<T> {
        self.call(Method::GET, path, params, TIMEOUT).await
    }

    /// For requests whose answer carries nothing of interest.
    pub(crate) async fn run(&self, method: Method, path: &str, params: Params) -> Result<()> {
        self.call_raw(method, path, params, TIMEOUT).await?;
        Ok(())
    }

    pub(crate) async fn post<T: DeserializeOwned>(&self, path: &str, params: Params) -> Result<T> {
        self.call(Method::POST, path, params, TIMEOUT).await
    }

    /// `path` is relative to `/api/v1/`. Parameters go in the query for GET, else in the body.
    pub(crate) async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        params: Params,
        timeout: Duration,
    ) -> Result<T> {
        decode(&self.call_raw(method, path, params, timeout).await?)
    }

    pub(crate) async fn call_raw(
        &self,
        method: Method,
        path: &str,
        params: Params,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        let request = self.api_request(method, path, params, timeout)?;
        check(request.send().await?).await
    }

    pub(crate) fn api_request(
        &self,
        method: Method,
        path: &str,
        params: Params,
        timeout: Duration,
    ) -> Result<RequestBuilder> {
        let is_get = method == Method::GET;
        let request = self
            .request(method, &format!("/api/v1/{path}"))?
            .timeout(timeout);
        Ok(if is_get {
            request.query(&params.0)
        } else {
            request.form(&params.0)
        })
    }

    pub(crate) fn resolve(&self, url: &str) -> Result<Url> {
        let joined = self.realm.join(url);
        joined.map_err(|e| Error::InvalidUrl(format!("{url}: {e}")))
    }

    /// `url` may be relative to the realm or absolute. Only the realm's own origin gets the
    /// credentials; reqwest also drops them when a redirect leaves that origin.
    pub(crate) fn request(&self, method: Method, url: &str) -> Result<RequestBuilder> {
        let url = self.resolve(url)?;
        let same_origin = url.origin() == self.realm.origin();
        let request = self.http.request(method, url);
        Ok(match &self.credentials {
            Some(c) if same_origin => request.basic_auth(&c.email, Some(&c.api_key)),
            _ => request,
        })
    }
}

/// Anonymous GET to an external service (such as a GIF provider). Never sends Zulip credentials.
pub async fn get_public(url: &Url, query: &[(&str, &str)]) -> Result<Vec<u8>> {
    let allow_http = cfg!(any(test, debug_assertions))
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    if url.scheme() != "https" && !allow_http {
        return Err(Error::InsecureRealm(url.clone()));
    }
    let http = reqwest::Client::builder()
        .user_agent(user_agent())
        .connect_timeout(Duration::from_secs(10))
        .https_only(!allow_http)
        .build()?;
    let response = http
        .get(url.clone())
        .query(query)
        .timeout(TIMEOUT)
        .send()
        .await?;
    let status = response.status();
    let retry_header = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let body = Vec::from(response.bytes().await?);
    if status.is_success() {
        return Ok(body);
    }
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::RateLimited {
            retry_after: retry_header.and_then(|s| Duration::try_from_secs_f64(s).ok()),
        });
    }
    Err(Error::Malformed {
        status: status.as_u16(),
        detail: format!("HTTP {}", status.as_u16()),
    })
}

fn user_agent() -> String {
    format!(
        "Zooslack/{} ({})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    )
}

/// Request parameters. Each endpoint in `zulip.yaml` says which fields are JSON-encoded;
/// it only matters for strings, lists and objects.
#[derive(Clone, Default)]
pub(crate) struct Params(Vec<(&'static str, String)>);

impl Params {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn raw(mut self, name: &'static str, value: impl ToString) -> Self {
        self.0.push((name, value.to_string()));
        self
    }

    pub fn json(self, name: &'static str, value: &(impl Serialize + ?Sized)) -> Self {
        let value = serde_json::to_string(value).expect("parameters are plain data");
        self.raw(name, value)
    }

    pub fn raw_opt(self, name: &'static str, value: Option<impl ToString>) -> Self {
        match value {
            Some(value) => self.raw(name, value),
            None => self,
        }
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    msg: String,
    #[serde(rename = "retry-after")]
    retry_after: Option<f64>,
}

/// The body of a successful response; anything else becomes an error.
pub(crate) async fn check(response: Response) -> Result<Vec<u8>> {
    let status = response.status();
    let retry_header = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let body = Vec::from(response.bytes().await?);
    if status.is_success() {
        #[cfg(test)]
        assert_no_ignored_parameters(&body);
        return Ok(body);
    }
    let error = serde_json::from_slice::<ErrorBody>(&body);
    if status == StatusCode::TOO_MANY_REQUESTS {
        let seconds = error.ok().and_then(|e| e.retry_after).or(retry_header);
        return Err(Error::RateLimited {
            retry_after: seconds.and_then(|s| Duration::try_from_secs_f64(s).ok()),
        });
    }
    if status == StatusCode::UNAUTHORIZED {
        // the upload endpoint answers without a `code`
        let (code, msg) = error.map(|e| (e.code, e.msg)).unwrap_or_default();
        return Err(Error::Unauthorized { code, msg });
    }
    let ErrorBody { code, msg, .. } = error.map_err(|e| malformed(status, e))?;
    Err(Error::Api {
        code,
        msg,
        status: status.as_u16(),
    })
}

pub(crate) fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|e| malformed(StatusCode::OK, e))
}

fn malformed(status: StatusCode, e: serde_json::Error) -> Error {
    Error::Malformed {
        status: status.as_u16(),
        detail: e.to_string(),
    }
}

/// The server accepts unknown parameters and only mentions them, so a typo would go unnoticed.
#[cfg(test)]
fn assert_no_ignored_parameters(body: &[u8]) {
    let body: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let ignored = &body["ignored_parameters_unsupported"];
    assert!(ignored.is_null(), "server ignored parameters: {ignored}");
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_string, header as has_header, method, path},
    };

    use super::*;
    use crate::Effect;

    fn client(server: &MockServer) -> Client {
        let credentials = Credentials {
            email: "a@example.com".into(),
            api_key: "sekrit".into(),
        };
        Client::build(server.uri().parse().unwrap(), Some(credentials), None).unwrap()
    }

    async fn respond(template: ResponseTemplate) -> Result<Value> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(template)
            .mount(&server)
            .await;
        client(&server).get("x", Params::new()).await
    }

    fn error(status: u16, code: &str) -> ResponseTemplate {
        ResponseTemplate::new(status)
            .set_body_json(json!({"result": "error", "msg": "Übersetzt", "code": code}))
    }

    #[tokio::test]
    async fn sends_auth_user_agent_and_encoding() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/register"))
            .and(has_header(
                "authorization",
                "Basic YUBleGFtcGxlLmNvbTpzZWtyaXQ=",
            ))
            .and(body_string(
                "idle_queue_timeout=%22mobile%22&topic=a+b%26c&to=%5B1%2C2%5D",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": 1})))
            .expect(1)
            .mount(&server)
            .await;
        let params = Params::new()
            .json("idle_queue_timeout", "mobile")
            .raw("topic", "a b&c")
            .json("to", &[1, 2])
            .raw_opt("skipped", None::<&str>);
        let body: Value = client(&server).post("register", params).await.unwrap();
        assert_eq!(body["ok"], 1);
        let request = &server.received_requests().await.unwrap()[0];
        let agent = request.headers["user-agent"].to_str().unwrap();
        assert!(agent.starts_with("Zooslack/"), "{agent}");
    }

    #[tokio::test]
    async fn api_error_keeps_code() {
        let e = respond(error(400, "BAD_EVENT_QUEUE_ID")).await.unwrap_err();
        assert!(matches!(e, Error::Api { code, status: 400, .. } if code == "BAD_EVENT_QUEUE_ID"),);
    }

    #[tokio::test]
    async fn unauthorized_keeps_code() {
        let e = respond(error(401, "AUTHENTICATION_FAILED"))
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Unauthorized { code, .. } if code == "AUTHENTICATION_FAILED"));
    }

    #[tokio::test]
    async fn unauthorized_without_code() {
        let body = json!({"message": "Unauthenticated upload"});
        let e = respond(ResponseTemplate::new(401).set_body_json(body)).await;
        assert!(matches!(e, Err(Error::Unauthorized { code, .. }) if code.is_empty()));
    }

    #[tokio::test]
    async fn rate_limit_reads_body_then_header() {
        let body = json!({"code": "RATE_LIMIT_HIT", "msg": "", "retry-after": 28.5});
        let e = respond(ResponseTemplate::new(429).set_body_json(body)).await;
        assert!(
            matches!(e, Err(Error::RateLimited { retry_after: Some(d) }) if d.as_millis() == 28500),
        );
        let html = ResponseTemplate::new(429)
            .insert_header("retry-after", "7")
            .set_body_string("<html>");
        let e = respond(html).await;
        assert!(matches!(e, Err(Error::RateLimited { retry_after: Some(d) }) if d.as_secs() == 7));
    }

    #[tokio::test]
    async fn server_errors_keep_the_status() {
        let e = respond(ResponseTemplate::new(502).set_body_string("<html>Bad gateway"))
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Malformed { status: 502, .. }));
        let e = respond(error(500, "SERVER_NOT_READY")).await.unwrap_err();
        assert!(matches!(e, Error::Api { status: 500, .. }));
    }

    #[tokio::test]
    async fn says_whether_a_request_took_effect() {
        let page = |status| ResponseTemplate::new(status).set_body_string("<html>");
        for (answer, effect) in [
            (error(400, "BAD_REQUEST"), Effect::Refused),
            (page(413), Effect::Refused),
            (error(409, "IDEMPOTENCY_KEY_IN_USE"), Effect::Unknown),
            (error(500, "INTERNAL"), Effect::Unknown),
            (page(504), Effect::Unknown),
            (page(408), Effect::Unknown),
            (page(200), Effect::Unknown),
            (error(401, "X"), Effect::None { retry_after: None }),
            (page(429), Effect::None { retry_after: None }),
        ] {
            assert_eq!(respond(answer).await.unwrap_err().effect(), effect);
        }
        // the connection was open, so the server may have acted
        let server = MockServer::start().await;
        let slow = ResponseTemplate::new(200).set_delay(Duration::from_secs(5));
        Mock::given(method("GET"))
            .respond_with(slow)
            .mount(&server)
            .await;
        let short = Duration::from_millis(100);
        let lost: Result<Value> = client(&server)
            .call(Method::GET, "x", Params::new(), short)
            .await;
        assert_eq!(lost.unwrap_err().effect(), Effect::Unknown);
    }

    #[tokio::test]
    async fn bad_json_is_malformed() {
        let e = respond(ResponseTemplate::new(200).set_body_string("{"))
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Malformed { status: 200, .. }));
    }

    #[tokio::test]
    async fn network_error_hides_the_url() {
        let realm = "http://127.0.0.1:1".parse().unwrap();
        let client = Client::build(realm, None, None).unwrap();
        let params = Params::new().raw("queue_id", "secret-queue");
        let e = client.get::<Value>("events", params).await.unwrap_err();
        assert!(matches!(e, Error::Network(_)));
        assert_eq!(e.effect(), Effect::None { retry_after: None });
        assert!(!format!("{e} {e:?}").contains("secret-queue"));
    }

    #[tokio::test]
    async fn foreign_origin_gets_no_credentials() {
        let (realm, foreign) = (MockServer::start().await, MockServer::start().await);
        Mock::given(path("/away"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", foreign.uri()))
            .mount(&realm)
            .await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&foreign)
            .await;
        let client = client(&realm);
        for url in [format!("{}/avatar.png", foreign.uri()), "/away".into()] {
            let request = client.request(Method::GET, &url).unwrap();
            request.send().await.unwrap();
        }
        let received = foreign.received_requests().await.unwrap();
        assert_eq!(received.len(), 2);
        assert!(
            received
                .iter()
                .all(|r| !r.headers.contains_key("authorization"))
        );
        let own = &realm.received_requests().await.unwrap()[0];
        assert!(own.headers.contains_key("authorization"));
    }

    #[test]
    fn refuses_plain_http_and_hides_the_key() {
        let realm = "http://zulip.example.com".parse().unwrap();
        assert!(matches!(
            Client::new(realm, None),
            Err(Error::InsecureRealm(_))
        ));
        let credentials = Credentials {
            email: "a@example.com".into(),
            api_key: "sekrit".into(),
        };
        let realm = "https://zulip.example.com".parse().unwrap();
        let client = Client::build(realm, Some(credentials), None).unwrap();
        assert!(!format!("{client:?}").contains("sekrit"));
    }
}
