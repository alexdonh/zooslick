mod common;

use std::prelude::v1::test; // not the one of gpui_kit
use std::{cell::RefCell, rc::Rc};

use common::{act, open, start};
use gpui_kit::{test::TestWindowExt, *};
use zoolip_core::vm::{ChannelRow, DmRow, ListDiff, Section, SidebarRow, TimelineTarget};
use zoolip_desktop::sidebar::{Sidebar, SidebarEvent};

fn channel(id: u64, unread: u32, mentions: u32) -> SidebarRow {
    SidebarRow::Channel(ChannelRow {
        id,
        name: format!("channel {id}"),
        is_private: false,
        is_joined: true,
        is_muted: false,
        unread,
        mentions,
    })
}

fn rows() -> Vec<SidebarRow> {
    let dm = DmRow {
        user_ids: vec![9],
        name: "Bob".into(),
        avatar_url: None,
        is_bot: false,
        availability: None,
        status_emoji: None,
        unread: 0,
        mentions: 0,
    };
    let section = |section| SidebarRow::Section {
        section,
        is_collapsed: false,
    };
    vec![
        section(Section::Channels),
        channel(1, 0, 0),
        channel(2, 0, 0),
        section(Section::Dms),
        SidebarRow::Dm(dm),
    ]
}

#[gpui_kit::test]
fn follows_updates_and_the_keyboard(cx: &mut TestAppContext) {
    start(cx);
    let (updates, receiver) = async_channel::unbounded();
    let (window, sidebar) = open(cx, |_, cx| Sidebar::new(1, receiver, cx));
    let events = Rc::new(RefCell::new(vec![]));
    let log = events.clone();
    let _events = cx.update(|cx| {
        cx.subscribe(&sidebar, move |_, event, _| {
            log.borrow_mut().push(match event {
                SidebarEvent::Open(TimelineTarget::Topic { channel_id, .. }) => {
                    format!("channel {channel_id}")
                }
                SidebarEvent::Open(TimelineTarget::NewThread { .. }) => unreachable!(),
                SidebarEvent::Open(TimelineTarget::Dm { user_ids }) => format!("dm {user_ids:?}"),
                SidebarEvent::OpenThreads => "threads".into(),
                SidebarEvent::OpenPage(_) => "page".into(),
                SidebarEvent::Browse => "browse".into(),
                SidebarEvent::NewMessage => "new message".into(),
                SidebarEvent::SetStatus | SidebarEvent::ShowMe => unreachable!(),
                SidebarEvent::Collapse(section, to) => format!("{section:?} {to}"),
            });
        })
    });
    updates.try_send(vec![ListDiff::Reset(rows())]).unwrap();
    cx.run_until_parked();

    let label = |cx: &mut TestAppContext| {
        act(cx, window, |window, _| {
            window.find(("channel", 2u64)).label().unwrap().to_string()
        })
    };
    assert_eq!(label(cx), "channel 2");
    let item = channel(2, 3, 1);
    updates
        .try_send(vec![ListDiff::Update { index: 2, item }])
        .unwrap();
    cx.run_until_parked();
    assert_eq!(label(cx), "channel 2, 3 unread, 1 for you");

    act(cx, window, |window, cx| {
        window.click(("channel", 1u64), cx);
        window.press("down", cx);
        window.press("enter", cx);
        window.press("down", cx);
        window.press("left", cx);
        window.press("down", cx);
        window.press("down", cx); // the end
        window.press("enter", cx);
    });
    // without folding the section it is in
    act(cx, window, |window, cx| window.click("browse", cx));
    let expected = ["channel 1", "channel 2", "Dms true", "dm [9]", "browse"];
    assert_eq!(*events.borrow(), expected);
}
