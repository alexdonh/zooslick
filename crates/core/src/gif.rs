//! GIF search for GIPHY, Tenor and KLIPY, honouring the organization's `gif_rating_policy`.
//! Requests go directly to the provider with no Zulip credentials.

use serde::Deserialize;
use url::Url;
use zooslack_api::GifRatingPolicy;

use crate::{Core, Error, Result, store::Store};

const LIMIT: &str = "15";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum GifProvider {
    Giphy,
    Tenor,
    Klipy,
}

impl GifProvider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Giphy => "GIPHY",
            Self::Tenor => "Tenor",
            Self::Klipy => "KLIPY",
        }
    }

    /// Shown in the picker because searches go straight to the provider, not the Zulip server.
    pub fn privacy_notice(self) -> &'static str {
        match self {
            Self::Giphy => "Searches are sent directly to GIPHY.",
            Self::Tenor => "Searches are sent directly to Tenor.",
            Self::Klipy => "Searches are sent directly to KLIPY.",
        }
    }

    fn base_url(self, override_base: Option<&str>) -> String {
        if let Some(base) = override_base {
            return base.trim_end_matches('/').to_owned();
        }
        match self {
            Self::Giphy => "https://api.giphy.com/v1/gifs".into(),
            Self::Tenor => "https://tenor.googleapis.com/v2".into(),
            Self::Klipy => "https://api.klipy.com/v2".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GifItem {
    /// Smaller animated GIF for the picker grid.
    pub preview_url: String,
    /// Full GIF inserted into the message.
    pub insert_url: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct GifPage {
    pub items: Vec<GifItem>,
    /// Pass back to load the next page.
    pub next: Option<String>,
}

/// Zulip's markdown for an inline GIF without showing the raw address.
pub fn gif_markdown(url: &str) -> String {
    format!("[]({url})")
}

pub(crate) fn providers_in(store: &Store, has_override: bool) -> Vec<GifProvider> {
    if store.realm.settings.realm_gif_rating_policy == GifRatingPolicy::Disabled {
        return vec![];
    }
    let keys = &store.realm.gif_keys;
    let mut out = vec![];
    if !keys.giphy.is_empty() {
        out.push(GifProvider::Giphy);
    }
    if !keys.tenor.is_empty() {
        out.push(GifProvider::Tenor);
    }
    if !keys.klipy.is_empty() {
        out.push(GifProvider::Klipy);
    }
    if out.is_empty() && has_override {
        out.extend([GifProvider::Giphy, GifProvider::Tenor]);
    }
    out
}

fn key_for(store: &Store, provider: GifProvider, has_override: bool) -> Option<String> {
    if store.realm.settings.realm_gif_rating_policy == GifRatingPolicy::Disabled {
        return None;
    }
    let key = match provider {
        GifProvider::Giphy => &store.realm.gif_keys.giphy,
        GifProvider::Tenor => &store.realm.gif_keys.tenor,
        GifProvider::Klipy => &store.realm.gif_keys.klipy,
    };
    if !key.is_empty() {
        return Some(key.clone());
    }
    has_override.then(|| "dev-key".to_owned())
}

impl Core {
    /// Debug-only helper to point GIF provider requests at a local test server.
    #[cfg(debug_assertions)]
    pub fn set_dev_gif_url(&self, url: Option<String>) {
        self.session.set_gif_override(url);
    }

    /// Providers the account's server has a key for; empty when GIFs are disabled.
    pub fn gif_providers(&self, account_id: i64) -> Result<Vec<GifProvider>> {
        let has_override = self.session.gif_override().is_some();
        self.read_live(account_id, |live| {
            live.store
                .as_ref()
                .map_or_else(Vec::new, |s| providers_in(s, has_override))
        })
    }

    /// Trending/featured GIFs when `query` is empty, otherwise search results.
    pub async fn search_gifs(
        &self,
        account_id: i64,
        provider: GifProvider,
        query: String,
        cursor: Option<String>,
    ) -> Result<GifPage> {
        let override_base = self.session.gif_override();
        let has_override = override_base.is_some();
        let (key, rating) = self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let key = key_for(store, provider, has_override).ok_or(Error::GifsUnavailable)?;
            Ok::<_, Error>((key, store.realm.settings.realm_gif_rating_policy))
        })??;
        let base = provider.base_url(override_base.as_deref());
        self.run(
            async move { fetch(&base, provider, &key, rating, &query, cursor.as_deref()).await },
        )
        .await
    }
}

async fn fetch(
    base: &str,
    provider: GifProvider,
    key: &str,
    rating: GifRatingPolicy,
    query: &str,
    cursor: Option<&str>,
) -> Result<GifPage> {
    let (url, params) = build_request(base, provider, key, rating, query, cursor)?;
    let refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let body = zooslack_api::get_public(&url, &refs).await?;
    parse_response(provider, &body)
}

fn build_request(
    base: &str,
    provider: GifProvider,
    key: &str,
    rating: GifRatingPolicy,
    query: &str,
    cursor: Option<&str>,
) -> Result<(Url, Vec<(&'static str, String)>)> {
    let query = query.trim();
    let base = base.trim_end_matches('/');
    match provider {
        GifProvider::Giphy => {
            let rating = giphy_rating(rating).ok_or(Error::GifsUnavailable)?;
            let endpoint = if query.is_empty() {
                "trending"
            } else {
                "search"
            };
            let url = Url::parse(&format!("{base}/{endpoint}"))
                .map_err(|e| zooslack_api::Error::InvalidUrl(e.to_string()))?;
            let mut params = vec![
                ("api_key", key.to_owned()),
                ("limit", LIMIT.to_owned()),
                ("rating", rating.to_owned()),
                ("offset", cursor.unwrap_or("0").to_owned()),
                (
                    "fields",
                    "images.downsized_medium,images.fixed_height,title".to_owned(),
                ),
            ];
            if !query.is_empty() {
                params.push(("q", query.to_owned()));
            }
            Ok((url, params))
        }
        GifProvider::Tenor | GifProvider::Klipy => {
            let filter = tenor_filter(rating).ok_or(Error::GifsUnavailable)?;
            let endpoint = if query.is_empty() {
                "featured"
            } else {
                "search"
            };
            let url = Url::parse(&format!("{base}/{endpoint}"))
                .map_err(|e| zooslack_api::Error::InvalidUrl(e.to_string()))?;
            let mut params = vec![
                ("key", key.to_owned()),
                ("limit", LIMIT.to_owned()),
                ("media_filter", "tinygif,mediumgif".to_owned()),
                ("contentfilter", filter.to_owned()),
            ];
            if !query.is_empty() {
                params.push(("q", query.to_owned()));
            }
            if let Some(pos) = cursor.filter(|pos| !pos.is_empty()) {
                params.push(("pos", pos.to_owned()));
            }
            Ok((url, params))
        }
    }
}

fn giphy_rating(policy: GifRatingPolicy) -> Option<&'static str> {
    match policy {
        GifRatingPolicy::Disabled => None,
        GifRatingPolicy::G | GifRatingPolicy::Unknown => Some("g"),
        GifRatingPolicy::Pg => Some("pg"),
        GifRatingPolicy::Pg13 => Some("pg-13"),
        GifRatingPolicy::R => Some("r"),
    }
}

fn tenor_filter(policy: GifRatingPolicy) -> Option<&'static str> {
    match policy {
        GifRatingPolicy::Disabled => None,
        GifRatingPolicy::G | GifRatingPolicy::Unknown => Some("high"),
        GifRatingPolicy::Pg => Some("medium"),
        GifRatingPolicy::Pg13 => Some("low"),
        GifRatingPolicy::R => Some("off"),
    }
}

fn parse_response(provider: GifProvider, body: &[u8]) -> Result<GifPage> {
    match provider {
        GifProvider::Giphy => parse_giphy(body),
        GifProvider::Tenor | GifProvider::Klipy => parse_tenor(body),
    }
}

fn parse_giphy(body: &[u8]) -> Result<GifPage> {
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        data: Vec<Entry>,
        #[serde(default)]
        pagination: Pagination,
    }
    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        title: String,
        images: Images,
    }
    #[derive(Deserialize)]
    struct Images {
        fixed_height: Media,
        downsized_medium: Media,
    }
    #[derive(Deserialize)]
    struct Media {
        url: String,
    }
    #[derive(Default, Deserialize)]
    struct Pagination {
        #[serde(default)]
        total_count: usize,
        #[serde(default)]
        count: usize,
        #[serde(default)]
        offset: usize,
    }
    let parsed: Response =
        serde_json::from_slice(body).map_err(|e| zooslack_api::Error::Malformed {
            status: 200,
            detail: e.to_string(),
        })?;
    let items: Vec<_> = parsed
        .data
        .into_iter()
        .filter_map(|entry| {
            let preview_url = safe_media_url(&entry.images.fixed_height.url)?;
            let insert_url = safe_media_url(&entry.images.downsized_medium.url)?;
            Some(GifItem {
                preview_url,
                insert_url,
                title: entry.title,
            })
        })
        .collect();
    let end = parsed
        .pagination
        .offset
        .saturating_add(parsed.pagination.count);
    let next = (parsed.pagination.count > 0 && end < parsed.pagination.total_count)
        .then(|| end.to_string());
    Ok(GifPage { items, next })
}

fn parse_tenor(body: &[u8]) -> Result<GifPage> {
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        results: Vec<Entry>,
        #[serde(default)]
        next: String,
    }
    #[derive(Deserialize)]
    struct Entry {
        #[serde(default)]
        content_description: String,
        media_formats: Formats,
    }
    #[derive(Deserialize)]
    struct Formats {
        tinygif: Media,
        mediumgif: Media,
    }
    #[derive(Deserialize)]
    struct Media {
        url: String,
    }
    let parsed: Response =
        serde_json::from_slice(body).map_err(|e| zooslack_api::Error::Malformed {
            status: 200,
            detail: e.to_string(),
        })?;
    let items: Vec<_> = parsed
        .results
        .into_iter()
        .filter_map(|entry| {
            let preview_url = safe_media_url(&entry.media_formats.tinygif.url)?;
            let insert_url = safe_media_url(&entry.media_formats.mediumgif.url)?;
            Some(GifItem {
                preview_url,
                insert_url,
                title: entry.content_description,
            })
        })
        .collect();
    let next = (!parsed.next.is_empty() && !items.is_empty()).then_some(parsed.next);
    Ok(GifPage { items, next })
}

fn safe_media_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let allow_http = cfg!(any(test, debug_assertions))
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    (url.scheme() == "https" || allow_http).then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;
    use serde_json::json;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

    use super::*;
    use crate::{store::tests::snapshot, tests::core_with};

    #[test]
    fn providers_follow_keys_and_policy() {
        let mut s = snapshot();
        assert!(providers_in(&Store::new(s.clone()), false).is_empty());

        s.giphy_api_key = "g-key".into();
        s.klipy_api_key = "k-key".into();
        assert_eq!(
            providers_in(&Store::new(s.clone()), false),
            [GifProvider::Giphy, GifProvider::Klipy]
        );

        s.tenor_api_key = "t-key".into();
        assert_eq!(
            providers_in(&Store::new(s.clone()), false),
            [GifProvider::Giphy, GifProvider::Tenor, GifProvider::Klipy]
        );

        s.realm.realm_gif_rating_policy = GifRatingPolicy::Disabled;
        assert!(providers_in(&Store::new(s), true).is_empty());
    }

    #[test]
    fn builds_requests_with_rating_mapping() {
        for (policy, giphy, tenor) in [
            (GifRatingPolicy::G, "g", "high"),
            (GifRatingPolicy::Pg, "pg", "medium"),
            (GifRatingPolicy::Pg13, "pg-13", "low"),
            (GifRatingPolicy::R, "r", "off"),
        ] {
            let (url, params) = build_request(
                "https://api.giphy.com/v1/gifs",
                GifProvider::Giphy,
                "k",
                policy,
                "cat",
                Some("15"),
            )
            .unwrap();
            assert_eq!(url.as_str(), "https://api.giphy.com/v1/gifs/search");
            assert!(params.contains(&("rating", giphy.into())));
            assert!(params.contains(&("offset", "15".into())));
            assert!(params.contains(&("q", "cat".into())));

            let (url, params) = build_request(
                "https://tenor.googleapis.com/v2",
                GifProvider::Tenor,
                "k",
                policy,
                "",
                None,
            )
            .unwrap();
            assert_eq!(url.as_str(), "https://tenor.googleapis.com/v2/featured");
            assert!(params.contains(&("contentfilter", tenor.into())));
            assert!(!params.iter().any(|(k, _)| *k == "q"));

            let (url, params) = build_request(
                "https://api.klipy.com/v2",
                GifProvider::Klipy,
                "k",
                policy,
                "dog",
                Some("abc"),
            )
            .unwrap();
            assert_eq!(url.as_str(), "https://api.klipy.com/v2/search");
            assert!(params.contains(&("contentfilter", tenor.into())));
            assert!(params.contains(&("pos", "abc".into())));
        }
        assert!(
            build_request(
                "https://api.giphy.com/v1/gifs",
                GifProvider::Giphy,
                "k",
                GifRatingPolicy::Disabled,
                "",
                None
            )
            .is_err()
        );
    }

    #[test]
    fn parses_giphy_and_tenor_responses() {
        let giphy = json!({
            "data": [{
                "title": "Party",
                "images": {
                    "fixed_height": {"url": "https://media.giphy.com/small.gif"},
                    "downsized_medium": {"url": "https://media.giphy.com/full.gif"}
                }
            }],
            "pagination": {"total_count": 30, "count": 15, "offset": 0}
        });
        let page =
            parse_response(GifProvider::Giphy, &serde_json::to_vec(&giphy).unwrap()).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(
            page.items[0].preview_url,
            "https://media.giphy.com/small.gif"
        );
        assert_eq!(page.items[0].insert_url, "https://media.giphy.com/full.gif");
        assert_eq!(page.next.as_deref(), Some("15"));

        let tenor = json!({
            "results": [{
                "content_description": "Wave",
                "media_formats": {
                    "tinygif": {"url": "https://media.tenor.com/tiny.gif"},
                    "mediumgif": {"url": "https://media.tenor.com/med.gif"}
                }
            }],
            "next": "cursor-2"
        });
        let page =
            parse_response(GifProvider::Tenor, &serde_json::to_vec(&tenor).unwrap()).unwrap();
        assert_eq!(page.items[0].title, "Wave");
        assert_eq!(page.next.as_deref(), Some("cursor-2"));
        assert_eq!(
            gif_markdown(&page.items[0].insert_url),
            "[](https://media.tenor.com/med.gif)"
        );
    }

    #[test]
    fn sends_no_zulip_credentials_to_provider() {
        let core = core_with(Default::default());
        block_on(core.run(async {
            let server = MockServer::start().await;
            let body = json!({
                "data": [{
                    "title": "Cat",
                    "images": {
                        "fixed_height": {"url": format!("{}/small.gif", server.uri())},
                        "downsized_medium": {"url": format!("{}/full.gif", server.uri())}
                    }
                }],
                "pagination": {"total_count": 1, "count": 1, "offset": 0}
            });
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(&server)
                .await;
            let page = fetch(
                &server.uri(),
                GifProvider::Giphy,
                "public-giphy-key",
                GifRatingPolicy::Pg,
                "cat",
                None,
            )
            .await
            .unwrap();
            assert_eq!(page.items.len(), 1);
            assert_eq!(page.next, None);
            let requests = server.received_requests().await.unwrap();
            assert_eq!(requests.len(), 1);
            assert!(requests[0].headers.get("authorization").is_none());
            let query = requests[0].url.query().unwrap_or_default();
            assert!(query.contains("api_key=public-giphy-key"), "{query}");
            assert!(query.contains("rating=pg"), "{query}");
            assert!(query.contains("q=cat"), "{query}");
            Ok(())
        }))
        .unwrap();
    }
}
