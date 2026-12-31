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
    let icon = Icon::from_rgba(picture(), SIZE, SIZE)?;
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

const SIZE: u32 = 32;

/// A white Z on a dark square, or on macOS only the Z, whose color does not count.
fn picture() -> Vec<u8> {
    let pixels = (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y)));
    let color = |(x, y)| {
        let is_inside = (7..25).contains(&x) && (6..26).contains(&y);
        let is_bar = !(10..22).contains(&y);
        // from the end of the upper bar to the start of the lower one
        let is_slash = (28..=34).contains(&(x + y));
        match is_inside && (is_bar || is_slash) {
            true => [255, 255, 255, 255],
            false if cfg!(target_os = "macos") => [0; 4],
            false => [0x3F, 0x0E, 0x40, 255],
        }
    };
    pixels.flat_map(color).collect()
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn the_picture_fits() {
        assert!(Icon::from_rgba(picture(), SIZE, SIZE).is_ok());
        assert_eq!(tooltip(0), "Zooslick");
        assert_eq!(tooltip(3), "Zooslick: 3 unread");
    }
}
