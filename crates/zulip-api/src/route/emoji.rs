use reqwest::{
    Method,
    multipart::{Form, Part},
};

use crate::{
    Client, Result,
    client::{Params, check},
};

impl Client {
    /// `name` as Zulip writes them: small letters, digits, `-` and `_`. The server makes
    /// large pictures smaller.
    pub async fn add_custom_emoji(&self, name: &str, picture: Vec<u8>) -> Result<()> {
        // the server goes by the type that we say, and needs a file name
        let mime = match &picture[..] {
            [b'G', b'I', b'F', ..] => "image/gif",
            [0xFF, 0xD8, ..] => "image/jpeg",
            [b'R', b'I', b'F', b'F', ..] => "image/webp",
            _ => "image/png",
        };
        let part = Part::bytes(picture).file_name("emoji").mime_str(mime)?;
        let request = self
            .request(Method::POST, &format!("/api/v1/realm/emoji/{name}"))?
            .timeout(super::uploads::TRANSFER_TIMEOUT)
            .multipart(Form::new().part("filename", part));
        check(request.send().await?).await?;
        Ok(())
    }

    /// Old messages keep showing it.
    pub async fn remove_custom_emoji(&self, name: &str) -> Result<()> {
        let path = format!("realm/emoji/{name}");
        self.run(Method::DELETE, &path, Params::new()).await
    }
}

#[cfg(test)]
mod tests {
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers};

    use reqwest::Method;

    use crate::{Client, Destination, SentMessage, client::Params, live};

    #[tokio::test]
    async fn says_what_kind_of_picture_it_is() {
        for (picture, mime) in [
            (&b"GIF89a"[..], "image/gif"),
            (b"\xFF\xD8\xFF", "image/jpeg"),
            (b"RIFF1234WEBP", "image/webp"),
            (b"\x89PNG", "image/png"),
        ] {
            let server = MockServer::start().await;
            let answer = serde_json::json!({"result": "success", "msg": ""});
            Mock::given(matchers::path("/api/v1/realm/emoji/a_b"))
                .respond_with(ResponseTemplate::new(200).set_body_json(answer))
                .mount(&server)
                .await;
            let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
            client
                .add_custom_emoji("a_b", picture.into())
                .await
                .unwrap();
            let sent = &server.received_requests().await.unwrap()[0].body;
            let has = |part: &[u8]| sent.windows(part.len()).any(|bytes| bytes == part);
            assert!(
                has(format!("Content-Type: {mime}\r\n").as_bytes()),
                "{mime}"
            );
            assert!(has(b"filename=\"emoji\"") && has(picture));
        }
    }

    #[tokio::test]
    async fn live_custom_emoji() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let name = live::unique("api").replace(' ', "_");
        let png = include_bytes!("../../tests/fixtures/blue.png");
        alice.add_custom_emoji(&name, png.into()).await.unwrap();
        let find = |s: crate::Snapshot| {
            let mut all = s.realm_emoji.into_values();
            all.find(|emoji| emoji.name == name).unwrap()
        };
        let snapshot = live::snapshot(&alice).await;
        let me = snapshot.user_id;
        let added = find(snapshot);
        alice.remove_custom_emoji(&name).await.unwrap();
        assert_eq!((added.deactivated, added.author_id), (false, Some(me)));
        assert!(find(live::snapshot(&alice).await).deactivated);
    }
    /// The server turns `:)` into an emoji, by the setting of the sender. So the apps must not.
    #[tokio::test]
    async fn live_emoticons_follow_the_setting() {
        let Some(carol) = live::user("carol").await else {
            return;
        };
        let snapshot = live::snapshot(&carol).await;
        let (me, before) = (snapshot.user_id, snapshot.user_settings.translate_emoticons);
        let set = async |on: bool| {
            let params = Params::new().raw("translate_emoticons", on);
            carol.run(Method::PATCH, "settings", params).await.unwrap();
        };
        let mut shown = vec![];
        for on in [true, false] {
            set(on).await;
            let params = Destination::Direct(&[me]).params();
            let params = params.raw("content", "a :) `:)`");
            let sent: SentMessage = carol.post("messages", params).await.unwrap();
            shown.push(carol.message(sent.id).await.unwrap().content);
        }
        set(before).await;
        assert!(shown[0].contains("emoji-1f642"), "{}", shown[0]);
        assert!(shown[0].contains("<code>:)</code>"), "{}", shown[0]);
        assert_eq!(shown[1], "<p>a :) <code>:)</code></p>");
    }
}
