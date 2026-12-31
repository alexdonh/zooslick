mod common;

use std::prelude::v1::test; // not the one of gpui_kit
use std::sync::Arc;

use common::{act, has, is_live, open, start, wait};
use gpui_kit::{test::TestWindowExt, *};
use tokio::runtime::Runtime;
use zooslick_core::{
    Account, Core,
    content::{Block, Inline},
    vm::{self, CompletionKind, Row, TimelineStart, TimelineTarget},
};
use zooslick_desktop::{composer::Composer, timeline::TimelineView};

/// Three colours, one after another.
const PARTY: &[u8] = include_bytes!("fixtures/party.gif");

struct Host<V: Render>(Entity<V>);

impl<V: Render> Render for Host<V> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let place = div().size_full().flex().flex_col().justify_end();
        place.child(self.0.clone())
    }
}

/// Takes the emoji away at the end, also when the test failed.
struct Cleanup<'a>(&'a Runtime, Arc<Core>, i64, Vec<String>);

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        for name in &self.3 {
            // most are gone already
            let _ = self.0.block_on(self.1.remove_emoji(self.2, name.clone()));
        }
    }
}

fn sign_in(core: &Core, runtime: &Runtime, name: &str) -> Account {
    let login = core.login_password(
        common::SERVER.into(),
        format!("{name}@zooslick.test"),
        common::PASSWORD.into(),
    );
    let account = runtime.block_on(login).unwrap();
    core.connect(account.id).unwrap();
    account
}

fn to(user_id: u64) -> TimelineTarget {
    TimelineTarget::Dm {
        user_ids: vec![user_id],
    }
}

fn click(cx: &mut TestAppContext, window: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    act(cx, window, |window, cx| window.click(id, cx));
}

fn press(cx: &mut TestAppContext, window: AnyWindowHandle, key: &str) {
    act(cx, window, |window, cx| window.press(key, cx));
}

/// The name under the list, of what Enter picks.
fn chosen(cx: &mut TestAppContext, window: AnyWindowHandle) -> String {
    act(cx, window, |window, _| {
        window.find("emoji-name").label().unwrap().to_string()
    })
}

fn search(cx: &mut TestAppContext, window: AnyWindowHandle, name: &str) {
    act(cx, window, |window, cx| {
        window.press("secondary-a", cx);
        window.input(name, cx);
    });
}

fn open_composer(
    cx: &mut TestAppContext,
    account: i64,
    to: TimelineTarget,
) -> (AnyWindowHandle, Entity<Composer>) {
    let mut composer = None;
    let (window, _) = open(cx, |window, cx| {
        let view = Composer::new(account, to, window, cx).unwrap();
        composer = Some(view.clone());
        Host(view)
    });
    (window, composer.unwrap())
}

#[gpui_kit::test]
fn live_picker_by_keyboard(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = Runtime::new().unwrap();
    let dave = sign_in(&core, &runtime, "dave");
    let (window, composer) = open_composer(cx, dave.id, to(dave.user_id));
    // the picker fills by itself when the names come
    click(cx, window, "composer-emoji");
    wait(cx, window, "emoji", has(("emoji", 0usize)));
    wait(cx, window, "names", |window, _| {
        window.find("emoji-name").label() == Some(":+1:")
    });
    assert!(!act(cx, window, has("add-emoji")), "Dave is a guest");

    press(cx, window, "right");
    assert_eq!(chosen(cx, window), ":tada:");
    // from the most used into the first category, and back
    press(cx, window, "down");
    assert_eq!(chosen(cx, window), ":smiley:");
    press(cx, window, "up");
    assert_eq!(chosen(cx, window), ":tada:");

    let is_on = |cx: &mut TestAppContext, tab: &'static str| {
        act(cx, window, |window, _| {
            window.find(tab).selected() == Some(true)
        })
    };
    assert!(is_on(cx, "tab-Frequent"));
    // a tab with the keyboard
    act(cx, window, |window, cx| {
        let is_it = |window: &Window| window.find("tab-Flags").focused() == Some(true);
        for _ in 0..40 {
            if is_it(window) {
                break;
            }
            window.press("shift-tab", cx);
            window.render_frame(cx);
        }
        assert!(is_it(window), "Tab reaches the categories");
        window.press("enter", cx);
    });
    assert_eq!(chosen(cx, window), ":checkered_flag:");
    assert!(is_on(cx, "tab-Flags"));
    // the arrows go on from there, and the tab follows
    press(cx, window, "left");
    act(cx, window, |_, _| {});
    assert!(is_on(cx, "tab-Symbols"));

    // the last one cannot scroll to the top
    click(cx, window, "tab-Custom");
    act(cx, window, |_, _| {});
    assert!(is_on(cx, "tab-Custom") && !is_on(cx, "tab-Flags"));

    search(cx, window, "octop");
    assert_eq!(chosen(cx, window), ":octopus:");
    search(cx, window, "no such emoji");
    assert_eq!(chosen(cx, window), "No emoji has this name.");
    search(cx, window, "octop");
    press(cx, window, "enter");
    assert!(!act(cx, window, has("emoji-picker")));
    let text = cx.read(|cx| composer.read(cx).text(cx).to_string());
    assert_eq!(text, ":octopus: ");
}

#[gpui_kit::test]
fn live_custom_emoji(cx: &mut TestAppContext) {
    if !is_live() {
        return;
    }
    let core = start(cx);
    let runtime = Runtime::new().unwrap();
    let [alice, bob] = ["alice", "bob"].map(|name| sign_in(&core, &runtime, name));
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
    let [ours, theirs] = ["ours", "theirs"].map(|name| format!("{name}_{}", now.as_millis()));
    let _cleanup = Cleanup(
        &runtime,
        core.clone(),
        alice.id,
        vec![ours.clone(), theirs.clone()],
    );
    let (window, _composer) = open_composer(cx, alice.id, to(bob.user_id));

    // another one's comes and goes while the picker is open
    click(cx, window, "composer-emoji");
    wait(cx, window, "right to add", has("add-emoji"));
    search(cx, window, &theirs);
    assert_eq!(chosen(cx, window), "No emoji has this name.");
    runtime
        .block_on(core.add_emoji(bob.id, &theirs, PARTY.into()))
        .unwrap();
    let shown = format!(":{theirs}:");
    wait(cx, window, "emoji of Bob", |window, _| {
        window.find("emoji-name").label() == Some(&*shown)
    });
    // Alice is an owner, so she may remove it
    click(cx, window, "remove-emoji");
    wait(cx, window, "question", has("ok"));
    assert!(!act(cx, window, has("emoji-picker")));
    click(cx, window, "ok");
    wait(cx, window, "end of the emoji", |_, _| {
        core.find_emoji(bob.id, &theirs, 1).unwrap().is_empty()
    });

    // our own, from a file
    let folder = std::env::temp_dir().join(format!("zooslick-emoji-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (picture, text) = (folder.join(format!("{ours}.gif")), folder.join("a.png"));
    std::fs::write(&picture, PARTY).unwrap();
    std::fs::write(&text, "no picture").unwrap();
    click(cx, window, "composer-emoji");
    wait(cx, window, "button", has("add-emoji"));
    click(cx, window, "add-emoji");
    wait(cx, window, "form", has("add-emoji-form"));
    let choose = |cx: &mut TestAppContext, path: &std::path::Path| {
        click(cx, window, "choose-picture");
        cx.simulate_path_prompt_response(|_| Some(vec![path.to_owned()]));
        cx.run_until_parked();
    };
    choose(cx, &text);
    wait(cx, window, "problem", has("add-emoji-problem"));
    choose(cx, &picture);
    wait(cx, window, "preview", has("emoji-preview"));
    assert!(!act(cx, window, has("add-emoji-problem")));
    // the file gave the name
    click(cx, window, "save-emoji");
    wait(cx, window, "end of the form", |window, _| {
        window.try_find("add-emoji-form").is_none()
    });
    wait(cx, window, "our emoji at Bob", |_, _| {
        !core.find_emoji(bob.id, &ours, 1).unwrap().is_empty()
    });
    std::fs::remove_dir_all(&folder).unwrap();

    // in a message and as a reaction, where it stays after its end
    let timeline = |account: i64, to| core.timeline(account, to, TimelineStart::Newest).unwrap();
    let bobs = timeline(bob.id, to(alice.user_id));
    let text = core.composer(alice.id, to(bob.user_id)).unwrap();
    text.edit(&format!("look :{ours}:"));
    assert!(text.send(false).unwrap());
    let mut rows = vec![];
    let mut found = None;
    let mut last = |cx: &mut TestAppContext, what: &str, reactions: usize| {
        wait(cx, window, what, |_, _| {
            while let Ok(update) = bobs.updates().try_recv() {
                vm::apply(&mut rows, update.diffs);
            }
            found = rows.iter().rev().find_map(|row| match row {
                Row::Message(row) if format!("{:?}", row.content).contains(&ours) => {
                    Some(row.clone())
                }
                _ => None,
            });
            found
                .as_ref()
                .is_some_and(|row| row.reactions.len() == reactions)
        });
        found.clone().unwrap()
    };
    let row = last(cx, "message", 0);
    let [Block::Paragraph(line)] = &row.content[..] else {
        panic!("{row:?}");
    };
    let url = line.iter().find_map(|inline| match inline {
        Inline::CustomEmoji { url, .. } => Some(url.clone()),
        _ => None,
    });
    // two uses bring it to the quick reactions
    let view = |cx: &mut TestAppContext| {
        open(cx, |window, cx| {
            let start = TimelineStart::Newest;
            Host(TimelineView::open(alice.id, to(bob.user_id), start, window, cx).unwrap())
        })
        .0
    };
    let window = view(cx);
    core.emoji_picked(alice.id, &ours);
    core.emoji_picked(alice.id, &ours);
    wait(cx, window, "message", has(("message", row.id)));
    act(cx, window, |window, cx| {
        window.hover(("message", row.id), cx)
    });
    let quick = ElementId::Name(format!("quick-0-{}", row.id).into());
    click(cx, window, quick);
    let row = last(cx, "reaction", 1);
    assert_eq!(row.reactions[0].name, ours);
    assert_eq!(row.reactions[0].image_url, url, "the same picture");

    // the picture that comes from the server still moves
    let file = runtime.block_on(core.image(bob.id, url.clone().unwrap()));
    let picture = Image::from_bytes(ImageFormat::Gif, file.unwrap());
    let picture = cx.update(|cx| picture.to_image_data(cx.svg_renderer()));
    assert_eq!(picture.unwrap().frame_count(), 3);

    let found = core.find_emoji(bob.id, &ours, 1).unwrap();
    assert!(matches!(&found[0].kind, CompletionKind::Emoji { image_url, .. } if *image_url == url));
    runtime
        .block_on(core.remove_emoji(alice.id, ours.clone()))
        .unwrap();
    wait(cx, window, "end of ours", |_, _| {
        core.find_emoji(bob.id, &ours, 1).unwrap().is_empty()
    });
    let row = last(cx, "reaction", 1);
    assert_eq!(row.reactions[0].image_url, url, "old ones stay");
    runtime
        .block_on(core.delete_message(alice.id, row.id))
        .unwrap();
}
