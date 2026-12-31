//! Banners and sounds of the system for what `zooslick-core` finds worth telling.

use gpui_kit::*;
use zooslick_core::Notice;

use crate::{accounts::Accounts, core, log_error, settings::Settings, show_window};

pub fn init(cx: &mut App) {
    cx.set_app_identity("com.zooslick.app", "Zooslick");
    cx.on_system_notification_response(|response, cx| {
        if let Some((account, message)) = parse(&response.tag) {
            show_window(cx);
            cx.activate(true);
            Accounts::global(cx).update(cx, |accounts, cx| {
                accounts.wanted = Some((account, message));
                accounts.activate(account, cx);
            });
        }
    });
    let notices = core(cx).notices();
    cx.spawn(async move |cx| {
        while let Ok(notice) = notices.recv().await {
            cx.update(|cx| tell(notice, cx));
        }
    })
    .detach();
}

/// Alone enough to find the message again, also after a restart.
fn tag(account: i64, message: u64) -> String {
    format!("{account}:{message}")
}

fn parse(tag: &str) -> Option<(i64, u64)> {
    let (account, message) = tag.split_once(':')?;
    Some((account.parse().ok()?, message.parse().ok()?))
}

fn tell(notice: Notice, cx: &mut App) {
    match notice {
        Notice::New {
            account_id,
            message_id,
            title,
            text,
            shows,
            sounds,
        } => {
            let paused = core(cx).notifications_paused();
            let settings = *cx.global::<Settings>();
            if is_in_use(cx) || !matches!(paused, Ok(None)) {
                return log_error(paused.map(drop));
            }
            if shows && settings.banners {
                cx.show_system_notification(SystemNotification {
                    tag: tag(account_id, message_id).into(),
                    title: title.into(),
                    body: match settings.previews {
                        true => text.into(),
                        false => "New message".into(),
                    },
                    actions: vec![],
                });
            }
            if sounds && settings.sounds {
                play_sound(cx);
            }
        }
        Notice::Gone {
            account_id,
            message_ids,
        } => {
            for id in message_ids {
                cx.dismiss_system_notification(&tag(account_id, id))
                    .detach();
            }
        }
    }
}

/// The person looks at one of our windows.
fn is_in_use(cx: &mut App) -> bool {
    let mut windows = cx.windows().into_iter();
    windows.any(|window| {
        let is_active = window.update(cx, |_, window, _| window.is_window_active());
        is_active.unwrap_or(false)
    })
}

/// GPUI's banners are silent on macOS. On Windows and Linux the system has its own sounds.
#[cfg(all(target_os = "macos", not(test)))]
fn play_sound(cx: &App) {
    let play = || {
        let mut player = std::process::Command::new("/usr/bin/afplay");
        if let Err(e) = player.arg("/System/Library/Sounds/Glass.aiff").status() {
            tracing::warn!("cannot play a sound: {e}");
        }
    };
    cx.background_spawn(async move { play() }).detach();
}

#[cfg(any(not(target_os = "macos"), test))]
fn play_sound(_: &App) {}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn a_tag_leads_back() {
        assert_eq!(parse(&tag(3, 5000)), Some((3, 5000)));
        for other in ["", "3", "3:", "a:5"] {
            assert_eq!(parse(other), None);
        }
    }
}
