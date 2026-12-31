use std::sync::Arc;

use gpui_kit::*;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

use crate::show_window;

const OPEN: &str = "open";
const QUIT: &str = "quit";

#[derive(Default)]
struct Tray {
    icon: Option<TrayIcon>,
    unread: u32,
}

impl Global for Tray {}

pub(super) fn init(cx: &mut App) {
    cx.set_global(Tray::default());
    let (chosen, choices) = async_channel::unbounded();
    let clicked = chosen.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = chosen.try_send(event.id.0);
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        // on macOS a click opens the menu
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
            && cfg!(not(target_os = "macos"))
        {
            let _ = clicked.try_send(OPEN.into());
        }
    }));
    cx.spawn(async move |cx| {
        while let Ok(choice) = choices.recv().await {
            cx.update(|cx| match choice.as_str() {
                OPEN => {
                    show_window(cx);
                    cx.activate(true);
                }
                QUIT => cx.quit(),
                _ => {}
            });
        }
    })
    .detach();
}

pub(super) fn set_visible(is_visible: bool, cx: &mut App) {
    // tests run on other threads and have no menu bar
    #[cfg(target_os = "macos")]
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    let tray = cx.global_mut::<Tray>();
    if !is_visible {
        tray.icon = None;
    } else if tray.icon.is_none() {
        match build(tray.unread) {
            Ok(icon) => tray.icon = Some(icon),
            Err(e) => tracing::error!("cannot show the tray icon: {e}"),
        }
    }
}

pub(super) fn set_unread(unread: u32, cx: &mut App) {
    let tray = cx.global_mut::<Tray>();
    if std::mem::replace(&mut tray.unread, unread) != unread
        && let Some(icon) = &tray.icon
        && let Err(e) = icon.set_tooltip(Some(tooltip(unread)))
    {
        tracing::error!("cannot change the tray icon: {e}");
    }
}

fn build(unread: u32) -> std::result::Result<TrayIcon, Box<dyn std::error::Error>> {
    let menu = Menu::new();
    menu.append(&MenuItem::with_id(OPEN, "Open Zooslick", true, None))?;
    menu.append(&MenuItem::with_id(QUIT, "Quit Zooslick", true, None))?;
    let icon = Icon::from_rgba(PICTURE.to_vec(), SIZE, SIZE)?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(cfg!(target_os = "macos"))
        .with_tooltip(tooltip(unread));
    // the system gives it the color of the menu bar
    #[cfg(target_os = "macos")]
    let tray = tray.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.with_icon(icon);
    Ok(tray.build()?)
}

fn tooltip(unread: u32) -> String {
    match unread {
        0 => "Zooslick".into(),
        _ => format!("Zooslick: {unread} unread"),
    }
}

/// Plain RGBA, so that nothing has to decode it. On macOS only the shape counts.
#[cfg(target_os = "macos")]
const PICTURE: &[u8] = include_bytes!("../../assets/app-icon/tray-macos-36.rgba");
#[cfg(target_os = "macos")]
const SIZE: u32 = 36;
#[cfg(not(target_os = "macos"))]
const PICTURE: &[u8] = include_bytes!("../../assets/app-icon/tray-32.rgba");
#[cfg(not(target_os = "macos"))]
const SIZE: u32 = 32;

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn the_picture_fits() {
        assert!(Icon::from_rgba(PICTURE.to_vec(), SIZE, SIZE).is_ok());
        assert_eq!(tooltip(0), "Zooslick");
        assert_eq!(tooltip(3), "Zooslick: 3 unread");
    }
}
