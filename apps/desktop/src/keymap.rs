//! The shortcuts that people can look up, in one table for the keys and for the window that
//! lists them. Plain arrows, Enter and the like are with their views.

use gpui_kit::*;

use crate::{composer, thread_pane};

actions!(
    zooslack,
    [
        QuickSwitcher,
        SearchHere,
        SearchEverywhere,
        PreviousPlace,
        NextPlace,
        PreviousUnread,
        NextUnread,
        OpenThreads,
        OpenActivity,
        BrowseChannels,
        ShowPeople,
        NewMessage,
        OpenSettings,
        MarkRead,
        MarkAllRead,
        Back,
        Forward,
        ShowShortcuts
    ]
);

/// By its place in the rail, from 0.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = zooslack, no_json)]
pub struct ShowAccount(pub usize);

/// A text field takes some of these keys for itself unless they are bound there too.
const EVERYWHERE: &[&str] = &["Workspace", "Workspace > Input"];
const WRITING: &[&str] = &["Composer > Input"];

pub(crate) struct Shortcut {
    pub name: &'static str,
    /// `secondary` is Cmd on macOS and Ctrl elsewhere.
    pub keys: &'static [&'static str],
    contexts: &'static [&'static str],
    /// Gets the place in `keys`.
    action: fn(usize) -> Box<dyn Action>,
}

macro_rules! shortcut {
    ($name:literal, $keys:expr, $contexts:expr, $action:expr) => {
        Shortcut {
            name: $name,
            keys: &$keys,
            contexts: $contexts,
            action: |_| Box::new($action),
        }
    };
}

pub(crate) const SHORTCUTS: &[(&str, &[Shortcut])] = &[
    (
        "Go to",
        &[
            shortcut!("Quick switcher", ["secondary-k"], EVERYWHERE, QuickSwitcher),
            shortcut!(
                "Search this conversation",
                ["secondary-f"],
                EVERYWHERE,
                SearchHere
            ),
            shortcut!(
                "Search everywhere",
                ["secondary-g"],
                EVERYWHERE,
                SearchEverywhere
            ),
            shortcut!(
                "Previous conversation",
                ["alt-up"],
                EVERYWHERE,
                PreviousPlace
            ),
            shortcut!("Next conversation", ["alt-down"], EVERYWHERE, NextPlace),
            shortcut!(
                "Previous unread",
                ["alt-shift-up"],
                EVERYWHERE,
                PreviousUnread
            ),
            shortcut!("Next unread", ["alt-shift-down"], EVERYWHERE, NextUnread),
            shortcut!("Threads", ["secondary-shift-t"], EVERYWHERE, OpenThreads),
            shortcut!("Activity", ["secondary-shift-m"], EVERYWHERE, OpenActivity),
            shortcut!(
                "Browse channels",
                ["secondary-shift-l"],
                EVERYWHERE,
                BrowseChannels
            ),
            shortcut!("People", ["secondary-shift-e"], EVERYWHERE, ShowPeople),
            shortcut!("New message", ["secondary-n"], EVERYWHERE, NewMessage),
            shortcut!("Settings", ["secondary-,"], EVERYWHERE, OpenSettings),
            shortcut!("Back", ["secondary-["], EVERYWHERE, Back),
            shortcut!("Forward", ["secondary-]"], EVERYWHERE, Forward),
            Shortcut {
                name: "Switch organization",
                keys: &[
                    "secondary-1",
                    "secondary-2",
                    "secondary-3",
                    "secondary-4",
                    "secondary-5",
                    "secondary-6",
                    "secondary-7",
                    "secondary-8",
                    "secondary-9",
                ],
                contexts: EVERYWHERE,
                action: |index| Box::new(ShowAccount(index)),
            },
        ],
    ),
    (
        "Reading",
        &[
            // only here: text fields, popups and the thread close what they have open first
            shortcut!("Mark as read", ["escape"], &["Workspace"], MarkRead),
            shortcut!(
                "Mark everything as read",
                ["shift-escape"],
                EVERYWHERE,
                MarkAllRead
            ),
            shortcut!(
                "Close thread",
                ["escape"],
                &[
                    "ThreadPane",
                    "ThreadPane > Composer > Input",
                    "ThreadPane > Input"
                ],
                thread_pane::Close
            ),
            shortcut!(
                "Keyboard shortcuts",
                ["secondary-/"],
                EVERYWHERE,
                ShowShortcuts
            ),
        ],
    ),
    (
        "Writing",
        &[
            shortcut!(
                "Edit your last message",
                ["up"],
                &["Empty > Input"],
                composer::EditLast
            ),
            shortcut!("Bold", ["secondary-b"], WRITING, composer::Bold),
            shortcut!("Italic", ["secondary-i"], WRITING, composer::Italic),
            shortcut!(
                "Strikethrough",
                ["secondary-shift-x"],
                WRITING,
                composer::Strike
            ),
            shortcut!("Code", ["secondary-shift-c"], WRITING, composer::Code),
            shortcut!("Upload a file", ["secondary-u"], WRITING, composer::Upload),
        ],
    ),
];

/// Comes after the keys of text fields and before those of popups, as the last one wins.
pub(crate) fn init(cx: &mut App) {
    let mut bindings = vec![];
    for shortcut in SHORTCUTS.iter().flat_map(|(_, shortcuts)| *shortcuts) {
        for (index, keys) in shortcut.keys.iter().enumerate() {
            for context in shortcut.contexts {
                let action = (shortcut.action)(index);
                bindings.push(crate::binding(keys, action, Some(context), cx));
            }
        }
    }
    cx.bind_keys(bindings);
}
