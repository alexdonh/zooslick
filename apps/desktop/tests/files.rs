mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, is_live, open_workspace, start, wait};
use gpui_kit::{test::*, *};
use zooslick_core::vm::TimelineTarget;
use zooslick_desktop::accounts::Accounts;

#[gpui_kit::test]
fn live_channel_thread_files_tabs_and_my_files_delete(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let bob = runtime
        .block_on(core.login_password(
            common::SERVER.into(),
            "bob@zooslick.test".into(),
            common::PASSWORD.into(),
        ))
        .unwrap();

    let (window, _) = open_workspace(cx);
    cx.simulate_window_resize(window, size(px(1280.), px(820.)));
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&bob, cx)));

    let sandbox = ("channel", 2u64);
    wait(cx, window, "sidebar", has(sandbox));

    // Upload a text file and a PNG image and send them into a fresh thread in #sandbox.
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let topic = format!("files-ui-{now}");
    let txt_name = format!("spec-{now}.txt");
    let png_name = format!("shot-{now}.png");
    let png_bytes = include_bytes!("../../../crates/zulip-api/tests/fixtures/blue.png").to_vec();

    let target = TimelineTarget::Topic {
        channel_id: 2,
        topic: topic.clone(),
    };
    let composer = core.composer(bob.id, target.clone()).unwrap();
    let updates = composer.updates();
    composer.attach(&txt_name, b"specification document contents".to_vec());
    composer.attach(&png_name, png_bytes);
    let mut ready = false;
    wait(cx, window, "uploads finished", |_, _| {
        while let Ok(state) = updates.try_recv() {
            ready = state.attachments.len() == 2
                && state
                    .attachments
                    .iter()
                    .all(|a| matches!(a.state, zooslick_core::vm::AttachmentState::Done { .. }));
        }
        ready
    });
    composer.edit("shared files for p618");
    assert!(composer.send(false).unwrap());

    // Wait for My files to show the text file attached to a message.
    let mut txt_file_id = 0;
    let mut txt_file_url = String::new();
    let mut png_file_id = 0;
    let mut png_preview = None;
    let mut msg_id = 0;
    wait(cx, window, "server lists attachments", |_, _| {
        let Ok(mine) = runtime.block_on(core.my_files(bob.id)) else {
            return false;
        };
        let txt = mine
            .files
            .iter()
            .find(|f| f.name == txt_name && !f.message_ids.is_empty());
        let png = mine
            .files
            .iter()
            .find(|f| f.name == png_name && !f.message_ids.is_empty());
        if let (Some(t), Some(p)) = (txt, png) {
            txt_file_id = t.id;
            txt_file_url = t.url.clone();
            png_file_id = p.id;
            png_preview = p.preview_url.clone();
            msg_id = t.message_ids[0];
            true
        } else {
            false
        }
    });

    // 1. Channel Files tab: both files appear under Files (`has:attachment`), image under Images (`has:image`).
    act(cx, window, |w, cx| w.click(sandbox, cx));
    wait(cx, window, "channel Files tab", has("tab-files"));
    act(cx, window, |w, cx| w.click("tab-files", cx));
    wait(cx, window, "txt in channel files", |w, _| {
        w.within("conversation-files")
            .elements()
            .iter()
            .any(|e| e.label().is_some_and(|l| l.contains(&txt_name)))
    });
    act(cx, window, |w, cx| w.click("files-filter-images", cx));
    wait(cx, window, "png in channel images", |w, _| {
        w.within("conversation-files")
            .elements()
            .iter()
            .any(|e| e.label().is_some_and(|l| l.contains(&png_name)))
    });

    // 2. Thread Files tab: open the thread via channel Threads tab and switch to its Files tab.
    act(cx, window, |w, cx| w.click("tab-threads", cx));
    let thread_row = ElementId::Name(format!("thread-2-{topic}").into());
    wait(cx, window, "thread row", has(thread_row.clone()));
    act(cx, window, |w, cx| w.click(thread_row, cx));
    wait(cx, window, "thread Files tab", has("thread-tab-files"));

    // The picture is in the message, not a link to it, and opens inside the app.
    let mut at = None;
    wait(cx, window, "picture in the chat", |w, _| {
        let pane = w.within("thread-pane").elements();
        let picture = pane
            .iter()
            .find(|e| e.label().is_some_and(|l| l == png_name));
        at = picture.map(|e| e.bounds().center());
        at.is_some()
    });
    act(cx, window, |w, cx| {
        let at = at.unwrap();
        w.pointer_move(at, None, cx);
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
    });
    wait(cx, window, "picture over the window", has("lightbox"));
    act(cx, window, |w, cx| w.click("close-image", cx));
    wait(cx, window, "picture closed", |w, _| {
        w.try_find("lightbox").is_none()
    });

    act(cx, window, |w, cx| w.click("thread-tab-files", cx));
    wait(cx, window, "txt in thread files", |w, _| {
        w.within("thread-pane")
            .elements()
            .iter()
            .any(|e| e.label().is_some_and(|l| l.contains(&txt_name)))
    });

    // 3. "My files": open from Files toolbar, verify size + usage, delete txt file, confirm link fails.
    act(cx, window, |w, cx| {
        w.within("thread-pane").click("files-open-mine", cx);
    });
    wait(cx, window, "my files row", has(("my-file", txt_file_id)));
    assert!(act(cx, window, has(("my-file-msg", txt_file_id))));

    let preview = runtime.block_on(core.image(bob.id, png_preview.expect("an image")));
    assert!(preview.unwrap().starts_with(b"RIFF"), "a webp thumbnail");
    // The image opens inside the app, as in the channel.
    act(cx, window, |w, cx| w.click(("my-file", png_file_id), cx));
    wait(cx, window, "image over the window", has("lightbox"));
    assert!(act(cx, window, has("open-original")));
    act(cx, window, |w, cx| w.click("close-image", cx));
    wait(cx, window, "image closed", |w, _| {
        w.try_find("lightbox").is_none()
    });

    act(cx, window, |w, cx| {
        w.click(("delete-file", txt_file_id), cx)
    });
    wait(cx, window, "confirm delete dialog", |w, _| {
        w.try_find_by_label("Delete").is_some()
    });
    act(cx, window, |w, cx| {
        let at = w.find_by_label("Delete").bounds().center();
        w.pointer_move(at, None, cx);
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
    });
    wait(cx, window, "file removed from My files", |w, _| {
        w.try_find(("my-file", txt_file_id)).is_none()
    });

    // Deleting makes the file's link fail on the server!
    assert!(
        runtime
            .block_on(core.open_link(bob.id, txt_file_url))
            .is_err()
    );

    // Clean up remaining test upload and message.
    let _ = runtime.block_on(core.delete_file(bob.id, png_file_id, None));
    let _ = runtime.block_on(core.delete_message(bob.id, msg_id));
}
