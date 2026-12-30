mod common;

use std::prelude::v1::test; // not the one of gpui_kit
use std::{sync::Arc, time::Duration};

use common::{act, has, is_live, open, open_workspace, start, wait};
use gpui_kit::{
    test::{TestEventExt, TestWindowExt},
    *,
};
use zooslack_core::{
    Core,
    content::plain_text,
    vm::{self, MessageRow, Row, TimelineStart, TimelineTarget},
};
use zooslack_desktop::settings::Settings;
use zooslack_desktop::{
    accounts::Accounts,
    composer::{Composer, HTML_METADATA_PREFIX},
};

/// One pixel.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0, 5, 0, 1, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0, 0,
    0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

struct Host(Entity<Composer>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let place = div().size_full().flex().flex_col().justify_end();
        place.child(self.0.clone())
    }
}

fn open_composer(
    cx: &mut TestAppContext,
    account: i64,
    target: TimelineTarget,
) -> (AnyWindowHandle, Entity<Composer>) {
    let mut composer = None;
    let (window, _) = open(cx, |window, cx| {
        let view = Composer::new(account, target, window, cx).unwrap();
        view.focus_handle(cx).focus(window, cx);
        composer = Some(view.clone());
        Host(view)
    });
    act(cx, window, |_, _| {});
    (window, composer.unwrap())
}

/// Bob and Alice, connected.
fn sign_in(core: &Arc<Core>) -> [zooslack_core::Account; 2] {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    ["alice", "bob"].map(|name| {
        let name = format!("{name}@zooslack.test");
        let login = core.login_password(common::SERVER.into(), name, common::PASSWORD.into());
        let account = runtime.block_on(login).unwrap();
        core.connect(account.id).unwrap();
        account
    })
}

fn value(cx: &mut TestAppContext, view: &Entity<Composer>) -> String {
    cx.read(|cx| view.read(cx).text(cx).to_string())
}

fn input(cx: &mut TestAppContext, window: AnyWindowHandle, text: &str) {
    act(cx, window, |window, cx| window.input(text, cx));
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

/// Alice writes, Bob reads.
#[gpui_kit::test]
fn live_writing(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let [alice, bob] = sign_in(&core);
    let to = |user_id| TimelineTarget::Dm {
        user_ids: vec![user_id],
    };
    let bobs = core
        .timeline(bob.id, to(alice.user_id), TimelineStart::Newest)
        .unwrap();
    let (window, view) = open_composer(cx, alice.id, to(bob.user_id));
    wait(cx, window, "connection", |window, _| {
        window.find("composer").label().is_some() && window.try_find("composer-problem").is_none()
    });

    // the names come with the connection
    wait(cx, window, "completions", |window, cx| {
        window.press("secondary-a", cx);
        window.press("backspace", cx);
        window.input("hi @car", cx);
        window.render_frame(cx);
        window.try_find("completions").is_some()
    });
    press(cx, window, "escape");
    assert!(!act(cx, window, has("completions")));
    input(cx, window, "o");
    assert!(!act(cx, window, has("completions")), "stays closed");
    press(cx, window, "backspace");
    press(cx, window, "backspace");
    press(cx, window, "backspace");
    press(cx, window, "backspace");
    press(cx, window, "backspace");
    input(cx, window, "@car");
    press(cx, window, "enter");
    let text = value(cx, &view);
    assert!(text.starts_with("hi @**Carol"), "{text}");
    // the second one, with the arrow keys, and Tab
    wait(cx, window, "emoji", |_, _| {
        !core.find_emoji(alice.id, "thumb", 5).unwrap().is_empty()
    });
    input(cx, window, ":thumb");
    assert!(act(cx, window, has("completions")));
    press(cx, window, "down");
    press(cx, window, "tab");
    let text = value(cx, &view);
    assert!(text.contains(":+1:"), "{text}");
    input(cx, window, "#gener");
    press(cx, window, "enter");
    let text = value(cx, &view);
    assert!(text.contains("#**general"), "{text}");

    // a line, then send
    press(cx, window, "shift-enter");
    let mark = format!("{:?}", std::time::SystemTime::now());
    input(cx, window, &mark);
    let file = std::env::temp_dir().join(format!("zooslack-{}.txt", std::process::id()));
    std::fs::write(&file, "hello").unwrap();
    let paths = ExternalPaths(vec![file.clone()].into());
    let position = act(cx, window, |window, _| {
        window.find("composer-box").bounds().center()
    });
    for event in [
        FileDropEvent::Entered { position, paths },
        FileDropEvent::Pending { position },
        FileDropEvent::Submit { position },
    ] {
        act(cx, window, |window, cx| {
            window.dispatch_event(PlatformInput::FileDrop(event), cx);
        });
    }
    // one more with the button, and a pasted one
    act(cx, window, |window, cx| {
        window.within("composer").click("attach", cx)
    });
    let picked = file.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
    cx.run_until_parked();
    act(cx, window, |window, cx| {
        let image = Image::from_bytes(ImageFormat::Png, PNG.to_vec());
        cx.write_to_clipboard(ClipboardItem::new_image(&image));
        window.press("secondary-v", cx);
    });
    let mut attachments = 0;
    wait(cx, window, "uploads", |window, _| {
        let all = window.within("composer").elements();
        let labels = all.iter().filter_map(|e| e.label().map(str::to_owned));
        let labels = labels.collect::<Vec<_>>();
        attachments = labels.iter().filter(|l| l.starts_with("Remove ")).count();
        attachments == 3 && !labels.iter().any(|l| l.ends_with('%'))
    });
    press(cx, window, "enter");
    assert_eq!(value(cx, &view), "", "sent");

    let mut rows = vec![];
    let mut last: Option<MessageRow> = None;
    wait(cx, window, "message", |_, _| {
        while let Ok(update) = bobs.updates().try_recv() {
            vm::apply(&mut rows, update.diffs);
        }
        last = rows.iter().rev().find_map(|row| match row {
            Row::Message(row) if plain_text(&row.content).contains(&mark) => Some(row.clone()),
            _ => None,
        });
        last.is_some()
    });
    let last = last.unwrap();
    let text = plain_text(&last.content);
    assert!(text.contains("hi @Carol"), "{text}");
    assert!(text.contains("\n") && text.contains("#general"), "{text}");
    assert!(
        text.contains(".txt") && text.contains("image.png"),
        "{text}"
    );
    std::fs::remove_file(&file).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime
        .block_on(core.delete_message(alice.id, last.id))
        .unwrap();
}

#[gpui_kit::test]
fn live_completions_wait_for_names(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let [alice, bob] = sign_in(&core);
    core.disconnect(alice.id);
    let to_bob = TimelineTarget::Dm {
        user_ids: vec![bob.user_id],
    };
    let (window, _) = open_composer(cx, alice.id, to_bob);
    input(cx, window, "hi @car");
    assert!(!act(cx, window, has("completions")));
    core.connect(alice.id).unwrap();
    wait(cx, window, "completions", has("completions"));
}

#[gpui_kit::test]
fn live_drafts_and_keys(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let [alice, bob] = sign_in(&core);
    let to_bob = TimelineTarget::Dm {
        user_ids: vec![bob.user_id],
    };
    let (window, view) = open_composer(cx, alice.id, to_bob.clone());

    // as the user's input method types "xin đỗ": an invisible space, then the word again
    for text in ["x", "i", "n", " ", "d", "d", "\u{202F}"] {
        input(cx, window, text);
    }
    for _ in 0..3 {
        press(cx, window, "backspace");
    }
    input(cx, window, "đ");
    input(cx, window, "ỗ");
    assert_eq!(value(cx, &view), "xin đỗ");
    press(cx, window, "secondary-z");
    assert_eq!(value(cx, &view), "xin ");
    input(cx, window, "lại");
    press(cx, window, "secondary-z");
    assert_eq!(value(cx, &view), "xin ", "also after an undo");
    press(cx, window, "secondary-z");
    assert_eq!(value(cx, &view), "");
    press(cx, window, "secondary-shift-z");
    assert_eq!(value(cx, &view), "xin ");
    input(cx, window, "a");
    cx.executor().advance_clock(Duration::from_secs(1));
    input(cx, window, "b");
    press(cx, window, "secondary-z");
    assert_eq!(value(cx, &view), "xin a", "a pause ends the step");

    press(cx, window, "secondary-a");
    press(cx, window, "secondary-b");
    assert_eq!(value(cx, &view), "**xin a**");
    press(cx, window, "secondary-b");
    assert_eq!(value(cx, &view), "xin a");
    for (keys, formatted) in [
        ("secondary-i", "*xin a*"),
        ("secondary-shift-x", "~~xin a~~"),
        ("secondary-shift-c", "`xin a`"),
    ] {
        press(cx, window, keys);
        assert_eq!(value(cx, &view), formatted, "{keys}");
        press(cx, window, keys);
        assert_eq!(value(cx, &view), "xin a", "{keys}");
    }
    press(cx, window, "secondary-u");
    // panics if nobody asks for files
    cx.simulate_path_prompt_response(|_| None);
    press(cx, window, "right");
    press(cx, window, "shift-enter");
    input(cx, window, "two");
    assert_eq!(value(cx, &view), "xin a\ntwo");

    // the draft comes back, with the keys the other way round
    let _ = window.update(cx, |_, window, _| window.remove_window());
    drop(view);
    cx.run_until_parked();
    cx.update(|cx| cx.global_mut::<Settings>().enter_sends = false);
    let (window, view) = open_composer(cx, alice.id, to_bob);
    assert_eq!(value(cx, &view), "xin a\ntwo");
    press(cx, window, "enter");
    assert_eq!(value(cx, &view), "xin a\ntwo\n");
    act(cx, window, |window, cx| {
        view.update(cx, |view, cx| view.restore("again", window, cx));
    });
    assert_eq!(value(cx, &view), "xin a\ntwo\n\n\nagain");
    press(cx, window, "secondary-a");
    input(cx, window, "x");
    // it goes to the bin, not to Bob
    press(cx, window, "backspace");
    press(cx, window, "secondary-enter");
    assert_eq!(value(cx, &view), "", "nothing to send, and no new line");
}

#[gpui_kit::test]
fn live_a_refused_message_can_be_edited(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let [alice, _] = sign_in(&core);
    let (window, _) = open_workspace(cx);
    cx.update(|cx| Accounts::global(cx).update(cx, |all, cx| all.signed_in(&alice, cx)));
    // Alice's notes to herself
    let row = ElementId::Name("dm-[]".into());
    wait(cx, window, "sidebar", has(row.clone()));
    act(cx, window, |window, cx| window.click(row, cx));
    wait(cx, window, "composer", has("composer"));
    // the server takes no zero bytes
    let to_self = TimelineTarget::Dm { user_ids: vec![] };
    let id = core.send_message(alice.id, to_self, "refused\0".into());
    let discard = ("discard", id.unwrap() as u64);
    wait(cx, window, "refusal", has(discard));
    act(cx, window, |window, cx| window.click(discard, cx));
    wait(cx, window, "text", |window, _| {
        let all = window.within("composer").elements();
        all.iter()
            .any(|e| e.value().is_some_and(|text| text.starts_with("refused")))
    });
    assert!(!act(cx, window, has(discard)));
}

#[gpui_kit::test]
fn live_composer_extras(cx: &mut TestAppContext) {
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
    let timeline = core
        .timeline(carol.id, to_self.clone(), TimelineStart::Newest)
        .unwrap();
    let (window, view) = open_composer(cx, carol.id, to_self);
    wait(cx, window, "connection", |window, _| {
        window.try_find("composer-problem").is_none()
    });

    // format buttons: link, bullet list, numbered list, quote, code block, spoiler
    input(cx, window, "docs");
    press(cx, window, "secondary-a");
    act(cx, window, |w, cx| w.within("composer").click("link", cx));
    assert_eq!(value(cx, &view), "[docs](url)");

    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    input(cx, window, "one");
    press(cx, window, "shift-enter");
    input(cx, window, "two");
    press(cx, window, "secondary-a");
    act(cx, window, |w, cx| {
        w.within("composer").click("bullet-list", cx)
    });
    assert_eq!(value(cx, &view), "- one\n- two");
    act(cx, window, |w, cx| {
        w.within("composer").click("bullet-list", cx)
    });
    assert_eq!(value(cx, &view), "one\ntwo");
    act(cx, window, |w, cx| {
        w.within("composer").click("numbered-list", cx)
    });
    assert_eq!(value(cx, &view), "1. one\n2. two");

    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    input(cx, window, "note");
    press(cx, window, "secondary-a");
    act(cx, window, |w, cx| w.within("composer").click("quote", cx));
    assert_eq!(value(cx, &view), "```quote\nnote\n```");
    act(cx, window, |w, cx| w.within("composer").click("quote", cx));
    assert_eq!(value(cx, &view), "note");
    act(cx, window, |w, cx| {
        w.within("composer").click("code-block", cx)
    });
    assert_eq!(value(cx, &view), "```\nnote\n```");
    act(cx, window, |w, cx| {
        w.within("composer").click("code-block", cx)
    });
    act(cx, window, |w, cx| {
        w.within("composer").click("spoiler", cx)
    });
    assert_eq!(value(cx, &view), "```spoiler Header\nnote\n```");

    // time picker inserts `<time:...>`
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    act(cx, window, |w, cx| {
        w.within("composer").click("insert-time", cx)
    });
    wait(cx, window, "time dialog", has("choose-time"));
    act(cx, window, |w, cx| w.click("save-time", cx));
    wait(cx, window, "time tag", |_, cx| {
        view.read(cx).text(cx).starts_with("<time:")
    });
    assert!(value(cx, &view).contains("<time:"), "{}", value(cx, &view));

    // paste formatted HTML (table + link) as markdown
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    let html = r#"<p>See <a href="https://zulip.com">Zulip</a></p>
        <table><thead><tr><th>A</th><th>B</th></tr></thead>
        <tbody><tr><td>1</td><td>2</td></tr></tbody></table>"#;
    act(cx, window, |window, cx| {
        let item = ClipboardItem::new_string_with_metadata(
            "See Zulip A B 1 2".into(),
            format!("{HTML_METADATA_PREFIX}{html}"),
        );
        cx.write_to_clipboard(item);
        window.press("secondary-v", cx);
    });
    let pasted = value(cx, &view);
    assert!(pasted.contains("[Zulip](https://zulip.com)"), "{pasted}");
    assert!(pasted.contains("| A | B |"), "{pasted}");
    assert!(pasted.contains("| 1 | 2 |"), "{pasted}");

    // paste plain URL over selection makes a markdown link
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    input(cx, window, "guide");
    press(cx, window, "secondary-a");
    act(cx, window, |window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("https://zulip.com/help/".into()));
        window.press("secondary-v", cx);
    });
    assert_eq!(value(cx, &view), "[guide](https://zulip.com/help/)");

    // preview via `/messages/render`
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    input(cx, window, "**bold**");
    press(cx, window, "shift-enter");
    input(cx, window, "```spoiler Secret");
    press(cx, window, "shift-enter");
    input(cx, window, "peek");
    press(cx, window, "shift-enter");
    input(cx, window, "```");
    act(cx, window, |w, cx| {
        w.within("composer").click("composer-preview-toggle", cx)
    });
    wait(cx, window, "rendered preview", |window, _| {
        window.try_find("composer-preview").is_some()
            && window
                .within("composer-preview")
                .elements()
                .iter()
                .any(|e| e.label() == Some("Show spoiler"))
    });
    act(cx, window, |w, cx| {
        let at = w
            .within("composer-preview")
            .find_by_label("Show spoiler")
            .bounds()
            .center();
        w.pointer_move(at, None, cx);
        w.pointer_down(at, MouseButton::Left, cx);
        w.pointer_up(at, MouseButton::Left, cx);
    });
    wait(cx, window, "spoiler opened", |window, _| {
        window
            .within("composer-preview")
            .elements()
            .iter()
            .any(|e| e.label() == Some("Hide spoiler"))
    });
    press(cx, window, "escape");
    assert!(!act(cx, window, has("composer-preview")));

    // drag resize handle up to grow, double-click to reset
    let before = act(cx, window, |w, _| {
        w.find("composer-box").bounds().size.height
    });
    let handle = act(cx, window, |w, _| {
        w.find("composer-resize").bounds().center()
    });
    let higher = point(handle.x, handle.y - px(120.));
    act(cx, window, |w, cx| {
        w.pointer_move(handle, None, cx);
        w.pointer_down(handle, MouseButton::Left, cx);
        w.pointer_move(
            point(handle.x, handle.y - px(10.)),
            Some(MouseButton::Left),
            cx,
        );
        w.pointer_move(higher, Some(MouseButton::Left), cx);
        w.pointer_up(higher, MouseButton::Left, cx);
    });
    let after = act(cx, window, |w, _| {
        w.find("composer-box").bounds().size.height
    });
    assert!(
        after > before + px(40.),
        "before={before:?} after={after:?}"
    );
    act(cx, window, |w, cx| w.double_click("composer-resize", cx));
    let reset = act(cx, window, |w, _| {
        w.find("composer-box").bounds().size.height
    });
    assert!(reset < after - px(20.), "after={after:?} reset={reset:?}");

    // saved snippets: live from another client, create locally, insert into composer
    press(cx, window, "secondary-a");
    press(cx, window, "backspace");
    let tag = format!(
        "ui-snip-{}",
        std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
    );
    act(cx, window, |w, cx| {
        w.within("composer").click("snippets", cx)
    });
    wait(cx, window, "snippets dialog", has("snippets-dialog"));
    let web_id = runtime
        .block_on(core.create_saved_snippet(carol.id, &tag, "Hello from web!"))
        .unwrap();
    wait(cx, window, "live snippet", has(("snippet", web_id)));

    act(cx, window, |w, cx| w.click("new-snippet", cx));
    wait(cx, window, "snippet form", has("snippet-form"));
    let ours = format!("{tag}-local");
    input(cx, window, &ours);
    act(cx, window, |w, cx| w.click("snippet-content", cx));
    input(cx, window, "Local snippet body");
    act(cx, window, |w, cx| w.click("save-snippet", cx));
    wait(cx, window, "saved snippet back in list", |window, _| {
        window.try_find("snippets-dialog").is_some()
            && window
                .within("snippets-list")
                .elements()
                .iter()
                .any(|e| e.label().is_some_and(|l| l.contains(&ours)))
    });
    act(cx, window, |w, cx| w.click(("snippet", web_id), cx));
    wait(cx, window, "snippet inserted", |_, cx| {
        view.read(cx).text(cx) == "Hello from web!"
    });
    for row in core.saved_snippets(carol.id).unwrap() {
        if row.title.starts_with(&tag) {
            runtime
                .block_on(core.delete_saved_snippet(carol.id, row.id))
                .unwrap();
        }
    }

    // `/poll` dialog sends a real poll without clearing the draft
    let poll_q = format!("Lunch {tag}?");
    act(cx, window, |w, cx| w.within("composer").click("poll", cx));
    wait(cx, window, "poll dialog", has("poll-dialog"));
    input(cx, window, &poll_q);
    act(cx, window, |w, cx| w.click(("poll-option", 0usize), cx));
    input(cx, window, "Pho");
    act(cx, window, |w, cx| w.click(("poll-option", 1usize), cx));
    input(cx, window, "Pizza");
    act(cx, window, |w, cx| w.click("create-poll", cx));
    assert_eq!(value(cx, &view), "Hello from web!", "draft kept");

    let mut rows = vec![];
    let mut poll_msg: Option<MessageRow> = None;
    wait(cx, window, "poll arrives", |_, _| {
        while let Ok(update) = timeline.updates().try_recv() {
            vm::apply(&mut rows, update.diffs);
        }
        poll_msg = rows.iter().rev().find_map(|row| match row {
            Row::Message(row) if row.poll.as_ref().is_some_and(|p| p.question == poll_q) => {
                Some(row.clone())
            }
            _ => None,
        });
        poll_msg.is_some()
    });
    let poll_msg = poll_msg.unwrap();
    let opts: Vec<_> = poll_msg
        .poll
        .as_ref()
        .unwrap()
        .options
        .iter()
        .map(|o| &*o.text)
        .collect();
    assert_eq!(opts, ["Pho", "Pizza"]);

    // `/todo` dialog sends a real todo message
    let todo_title = format!("Tasks {tag}");
    act(cx, window, |w, cx| w.within("composer").click("todo", cx));
    wait(cx, window, "todo dialog", has("todo-dialog"));
    input(cx, window, &todo_title);
    act(cx, window, |w, cx| w.click(("todo-task", 0usize), cx));
    input(cx, window, "Milk");
    act(cx, window, |w, cx| w.click(("todo-desc", 0usize), cx));
    input(cx, window, "2 cartons");
    act(cx, window, |w, cx| w.click("create-todo", cx));

    let mut todo_msg: Option<MessageRow> = None;
    wait(cx, window, "todo arrives", |_, _| {
        while let Ok(update) = timeline.updates().try_recv() {
            vm::apply(&mut rows, update.diffs);
        }
        todo_msg = rows.iter().rev().find_map(|row| match row {
            Row::Message(row) if plain_text(&row.content).contains(&todo_title) => {
                Some(row.clone())
            }
            _ => None,
        });
        todo_msg.is_some()
    });
    let todo_msg = todo_msg.unwrap();

    runtime
        .block_on(core.delete_message(carol.id, poll_msg.id))
        .unwrap();
    runtime
        .block_on(core.delete_message(carol.id, todo_msg.id))
        .unwrap();
}
