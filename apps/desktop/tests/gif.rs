mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, is_live, open, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};
use zooslack_core::{
    content::Block,
    vm::{self, MessageRow, Row, TimelineStart, TimelineTarget},
};
use zooslack_desktop::composer::Composer;

struct Host(Entity<Composer>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .child(self.0.clone())
    }
}

#[gpui_kit::test]
fn live_no_gif_button_without_provider_key(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let carol = runtime
        .block_on(core.login_password(
            common::SERVER.into(),
            "carol@zooslack.test".into(),
            common::PASSWORD.into(),
        ))
        .unwrap();
    core.connect(carol.id).unwrap();
    let to_self = TimelineTarget::Dm { user_ids: vec![] };
    let (window, _) = open(cx, |window, cx| {
        Host(Composer::new(carol.id, to_self, window, cx).unwrap())
    });
    wait(cx, window, "connection", |window, _| {
        window.try_find("composer").is_some() && window.try_find("composer-problem").is_none()
    });
    // dev server configures no GIPHY/Tenor/KLIPY API key
    assert!(!act(cx, window, has("composer-gif")));
}

#[gpui_kit::test]
fn live_gif_picker_searches_inserts_and_plays(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dave = runtime
        .block_on(core.login_password(
            common::SERVER.into(),
            "dave@zooslack.test".into(),
            common::PASSWORD.into(),
        ))
        .unwrap();
    core.connect(dave.id).unwrap();
    let to_self = TimelineTarget::Dm { user_ids: vec![] };
    let timeline = core
        .timeline(dave.id, to_self.clone(), TimelineStart::Newest)
        .unwrap();

    // upload a real animated GIF so both Zooslack and Zulip 13.5 can fetch it over HTTPS
    let gif_bytes = include_bytes!("fixtures/party.gif").to_vec();
    let pre = core.composer(dave.id, to_self.clone()).unwrap();
    pre.attach("party.gif", gif_bytes);
    let mut upload_url = String::new();
    let mut attachment_id = None;
    let start_at = std::time::Instant::now();
    while upload_url.is_empty() {
        while let Ok(state) = pre.updates().try_recv() {
            if let Some(vm::Attachment {
                id,
                state: vm::AttachmentState::Done { url },
                ..
            }) = state.attachments.first()
            {
                upload_url = format!("{}{url}", common::SERVER);
                attachment_id = Some(*id);
            }
        }
        assert!(start_at.elapsed().as_secs() < 20, "gif upload timed out");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if let Some(id) = attachment_id {
        pre.remove_attachment(id);
    }
    drop(pre);

    let server = runtime.block_on(MockServer::start());
    let giphy_body = json!({
        "data": [{
            "title": "Party parrot",
            "images": {
                "fixed_height": {"url": upload_url},
                "downsized_medium": {"url": upload_url}
            }
        }],
        "pagination": {"total_count": 1, "count": 1, "offset": 0}
    });
    let tenor_body = json!({
        "results": [{
            "content_description": "Tenor parrot",
            "media_formats": {
                "tinygif": {"url": upload_url},
                "mediumgif": {"url": upload_url}
            }
        }],
        "next": ""
    });
    runtime.block_on(async {
        Mock::given(method("GET"))
            .and(path("/trending"))
            .respond_with(ResponseTemplate::new(200).set_body_json(giphy_body.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(giphy_body))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/featured"))
            .respond_with(ResponseTemplate::new(200).set_body_json(tenor_body))
            .mount(&server)
            .await;
    });
    core.set_dev_gif_url(Some(server.uri()));

    let mut composer = None;
    let (window, _) = open(cx, |window, cx| {
        let view = Composer::new(dave.id, to_self.clone(), window, cx).unwrap();
        view.focus_handle(cx).focus(window, cx);
        composer = Some(view.clone());
        Host(view)
    });
    let composer = composer.unwrap();
    wait(cx, window, "gif button", has("composer-gif"));

    // open picker, verify privacy notice, switch to Tenor, switch back and search GIPHY
    act(cx, window, |w, cx| {
        w.within("composer").click("composer-gif", cx)
    });
    wait(cx, window, "gif results", has(("gif-item", 0usize)));
    let notice = act(cx, window, |w, _| {
        w.find("gif-notice").label().unwrap().to_string()
    });
    assert!(notice.contains("GIPHY"), "{notice}");

    act(cx, window, |w, cx| w.click("gif-provider-Tenor", cx));
    wait(cx, window, "tenor notice", |w, _| {
        w.try_find("gif-notice")
            .is_some_and(|e| e.label().is_some_and(|l| l.contains("Tenor")))
    });
    wait(cx, window, "tenor gif", has(("gif-item", 0usize)));

    act(cx, window, |w, cx| w.click("gif-provider-GIPHY", cx));
    act(cx, window, |w, cx| w.click("gif-search", cx));
    act(cx, window, |w, cx| {
        w.input("parrot", cx);
        w.press("enter", cx);
    });
    wait(cx, window, "search result", has(("gif-item", 0usize)));

    // verify provider requests carried no Zulip Authorization header and honoured rating=g
    let requests = runtime.block_on(server.received_requests()).unwrap();
    assert!(!requests.is_empty());
    for req in &requests {
        assert!(req.headers.get("authorization").is_none());
    }
    assert!(requests.iter().any(|req| {
        req.url.path() == "/search"
            && req.url.query().unwrap_or_default().contains("q=parrot")
            && req.url.query().unwrap_or_default().contains("rating=g")
    }));

    // pick the GIF, send the message, and verify it comes back as an animated inline image
    act(cx, window, |w, cx| w.click(("gif-item", 0usize), cx));
    wait(cx, window, "gif inserted", |_, cx| {
        composer.read(cx).text(cx).contains(&upload_url)
    });
    act(cx, window, |w, cx| w.within("composer").click("send", cx));

    let mut rows = vec![];
    let mut sent: Option<MessageRow> = None;
    wait(cx, window, "gif message", |_, _| {
        while let Ok(update) = timeline.updates().try_recv() {
            vm::apply(&mut rows, update.diffs);
        }
        sent = rows.iter().rev().find_map(|row| match row {
            Row::Message(row)
                if row.content.iter().any(|b| match b {
                    Block::Images(imgs) => imgs.iter().any(|img| img.url.contains("party.gif")),
                    _ => false,
                }) =>
            {
                Some(row.clone())
            }
            _ => None,
        });
        sent.is_some()
    });
    let sent = sent.unwrap();
    let img_url = sent
        .content
        .iter()
        .find_map(|b| match b {
            Block::Images(imgs) => imgs.first().map(|img| img.url.clone()),
            _ => None,
        })
        .unwrap();
    // verify the GIF actually animates (3 frames decoded by GPUI)
    let file = runtime.block_on(core.image(dave.id, img_url)).unwrap();
    let decoded =
        cx.update(|cx| Image::from_bytes(ImageFormat::Gif, file).to_image_data(cx.svg_renderer()));
    assert_eq!(decoded.unwrap().frame_count(), 3);

    runtime
        .block_on(core.delete_message(dave.id, sent.id))
        .unwrap();
}
