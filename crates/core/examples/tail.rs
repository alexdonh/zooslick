//! Signs in and prints a channel as it happens:
//!
//! `cargo run -p zooslack-core --example tail -- chat.example.com me@example.com general [topic]`
//!
//! Without a topic it shows the channel's main messages. The password comes from
//! `ZOOSLACK_PASSWORD`, else from the first line of the input. Nothing is stored.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

use futures_executor::block_on;
use zooslack_core::{
    ConnectionState, Core, Result, SecretStore,
    content::{Block, Inline},
    vm::{ListDiff, Row, SwitcherRow, TimelineStart, TimelineTarget},
};

#[derive(Default)]
struct Forgetful(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for Forgetful {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }
    fn set(&self, key: String, value: Vec<u8>) -> Result<()> {
        self.0.lock().unwrap().insert(key, value);
        Ok(())
    }
    fn delete(&self, key: String) -> Result<()> {
        self.0.lock().unwrap().remove(&key);
        Ok(())
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [server, user, channel, rest @ ..] = &args[..] else {
        return Err("usage: tail <server> <email> <channel> [topic]".into());
    };
    let password = std::env::var("ZOOSLACK_PASSWORD").or_else(|_| {
        eprint!("password (shown as you type): ");
        std::io::stdin().lines().next().unwrap_or(Ok(String::new()))
    })?;

    let core = Core::new(Path::new(":memory:"), Arc::<Forgetful>::default())?;
    let account = block_on(core.login_password(server.clone(), user.clone(), password))?;
    let states = core.connect(account.id)?;
    loop {
        let state = block_on(states.recv())?;
        eprintln!("{state:?}");
        if state == ConnectionState::Live {
            break;
        }
    }
    thread::spawn(move || {
        while let Ok(state) = states.recv_blocking() {
            eprintln!("{state:?}");
        }
    });

    let found = core.find_places(account.id, &format!("#{channel}"))?;
    let id = found.iter().find_map(|row| match row {
        SwitcherRow::Channel(row) if row.name == *channel => Some(row.id),
        _ => None,
    });
    let target = TimelineTarget::Topic {
        channel_id: id.ok_or("no such channel")?,
        topic: rest.join(" "),
    };
    let timeline = core.timeline(account.id, target, TimelineStart::Newest)?;
    let updates = timeline.updates();
    while let Ok(update) = block_on(updates.recv()) {
        for diff in update.diffs {
            match diff {
                ListDiff::Reset(rows) | ListDiff::Insert { items: rows, .. } => {
                    rows.iter().for_each(|row| print(row, ""));
                }
                ListDiff::Update { item, .. } => print(&item, " (changed)"),
                ListDiff::Remove { .. } => {}
            }
        }
    }
    Ok(())
}

fn print(row: &Row, note: &str) {
    if let Row::Message(message) = row {
        let text = blocks(&message.content);
        println!("{}{note}: {}", message.sender_name, text.trim_end());
    }
}

/// Only the usual parts; others show as what they are called.
fn blocks(content: &[Block]) -> String {
    let mut out = String::new();
    for block in content {
        out += &match block {
            Block::Paragraph(content) | Block::Heading { content, .. } => inlines(content),
            Block::Quote(content) => format!("> {}", blocks(content).trim_end()),
            Block::ListBlock { items, .. } => {
                let items = items.iter().map(|item| format!("- {}", blocks(item)));
                items.collect::<String>()
            }
            Block::CodeBlock { spans, .. } => spans.iter().map(|span| &*span.text).collect(),
            other => {
                let name = format!("{other:?}");
                format!("[{}]", name.split(['(', ' ']).next().unwrap_or_default())
            }
        };
        out.push('\n');
    }
    out
}

fn inlines(content: &[Inline]) -> String {
    let parts = content.iter().map(|inline| match inline {
        Inline::Text { text, .. }
        | Inline::UserMention { text, .. }
        | Inline::GroupMention { text, .. }
        | Inline::WildcardMention { text }
        | Inline::CustomEmoji { text, .. }
        | Inline::Time { text, .. }
        | Inline::Math(text)
        | Inline::UnknownInline(text) => text.clone(),
        Inline::UnicodeEmoji { emoji, .. } => emoji.clone(),
        Inline::LineBreak => "\n".into(),
        Inline::Bold(content)
        | Inline::Italic(content)
        | Inline::Strike(content)
        | Inline::Code(content)
        | Inline::Link { content, .. } => inlines(content),
        Inline::InlineImage(_) => "[image]".into(),
    });
    parts.collect()
}
