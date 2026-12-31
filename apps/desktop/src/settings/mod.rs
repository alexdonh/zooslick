//! How the app looks and behaves on this device. What Zulip itself keeps is not here.

mod account;
mod notifications;
mod privacy;
mod view;

use gpui_kit::{
    component::{Theme, ThemeMode},
    *,
};
use zooslick_core::Core;

pub(crate) use view::SettingsView;

use crate::{core, log_error};

/// A setting with a few choices, which has a name in the database.
pub trait Choice: Copy + PartialEq + Sized + 'static {
    const KEY: &'static str;
    /// The first one is the default. With the names in the database and on the screen.
    const ALL: &'static [(Self, &'static str, &'static str)];

    fn load(core: &Core) -> Self {
        let saved = core.setting(Self::KEY).ok().flatten();
        let known = Self::ALL
            .iter()
            .find(|(_, key, _)| Some(*key) == saved.as_deref());
        known.unwrap_or(&Self::ALL[0]).0
    }

    fn save(self, core: &Core) {
        if let Some((_, key, _)) = Self::ALL.iter().find(|(choice, ..)| *choice == self) {
            log_error(core.set_setting(Self::KEY, key));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Choice for Appearance {
    const KEY: &'static str = "appearance";
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::System, "system", "Same as the system"),
        (Self::Light, "light", "Light"),
        (Self::Dark, "dark", "Dark"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Comfortable,
    Compact,
}

impl Choice for Density {
    const KEY: &'static str = "density";
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Comfortable, "comfortable", "Comfortable"),
        (Self::Compact, "compact", "Compact"),
    ];
}

impl Density {
    pub(crate) fn of(cx: &App) -> Self {
        // the gallery has no settings
        let settings = cx.try_global::<Settings>();
        settings.map_or(Self::Comfortable, |settings| settings.density)
    }

    /// The size of the text in messages, and the height of its lines.
    pub(crate) fn text(self) -> (Pixels, Pixels) {
        match self {
            Self::Comfortable => (px(15.), px(22.)),
            Self::Compact => (px(13.), px(18.)),
        }
    }

    pub(crate) fn avatar(self) -> Pixels {
        match self {
            Self::Comfortable => px(36.),
            Self::Compact => px(28.),
        }
    }

    /// Above and below a message, of a new person or the same one.
    pub(crate) fn space(self, is_new: bool) -> Pixels {
        match (self, is_new) {
            (Self::Comfortable, true) => px(8.),
            (Self::Comfortable, false) | (Self::Compact, true) => px(4.),
            (Self::Compact, false) => px(1.),
        }
    }
}

/// Of the rail, the sidebar and the title bar. All are dark enough for white text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarColor {
    /// Of the theme.
    Standard,
    Plum,
    Night,
    Ocean,
    Forest,
    Wine,
    Cocoa,
    Slate,
}

impl Choice for SidebarColor {
    const KEY: &'static str = "sidebar_color";
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Standard, "standard", "Standard"),
        (Self::Plum, "plum", "Plum"),
        (Self::Night, "night", "Night"),
        (Self::Ocean, "ocean", "Ocean"),
        (Self::Forest, "forest", "Forest"),
        (Self::Wine, "wine", "Wine"),
        (Self::Cocoa, "cocoa", "Cocoa"),
        (Self::Slate, "slate", "Slate"),
    ];
}

impl SidebarColor {
    pub(crate) fn color(self) -> Option<Hsla> {
        let color = match self {
            Self::Standard => return None,
            Self::Plum => 0x3F0E40,
            Self::Night => 0x141B33,
            Self::Ocean => 0x0B3A53,
            Self::Forest => 0x143D2B,
            Self::Wine => 0x4F1220,
            Self::Cocoa => 0x3E2A1E,
            Self::Slate => 0x2F3640,
        };
        Some(rgb(color).into())
    }
}

/// Lays white over a color.
fn lighter(color: Hsla, share: f32) -> Hsla {
    color.blend(white().opacity(share))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub appearance: Appearance,
    pub sidebar: SidebarColor,
    pub density: Density,
    pub enter_sends: bool,
    pub banners: bool,
    pub sounds: bool,
    /// Whether banners show what was written.
    pub previews: bool,
    /// Without a window.
    pub keep_running: bool,
    /// An icon in the menu bar of macOS.
    pub tray: bool,
}

impl Global for Settings {}

const ENTER_SENDS: &str = "enter_sends";
const BANNERS: &str = "banners";
const SOUNDS: &str = "sounds";
const PREVIEWS: &str = "banner_previews";
const KEEP_RUNNING: &str = "keep_running";
const TRAY: &str = "tray";

/// Elsewhere the tray icon is there whenever the app may run without a window.
pub(crate) fn can_choose_tray() -> bool {
    cfg!(target_os = "macos")
}

impl Settings {
    pub fn load(core: &Core) -> Self {
        let saved = |key| core.setting(key).ok().flatten();
        // all but the tray are on until someone turns them off
        let is_on = |key| saved(key).as_deref() != Some("false");
        Self {
            appearance: Choice::load(core),
            sidebar: Choice::load(core),
            density: Choice::load(core),
            enter_sends: is_on(ENTER_SENDS),
            banners: is_on(BANNERS),
            sounds: is_on(SOUNDS),
            previews: is_on(PREVIEWS),
            keep_running: is_on(KEEP_RUNNING),
            tray: saved(TRAY).as_deref() == Some("true"),
        }
    }

    fn save(&self, core: &Core) {
        self.appearance.save(core);
        self.sidebar.save(core);
        self.density.save(core);
        for (key, is_on) in [
            (ENTER_SENDS, self.enter_sends),
            (BANNERS, self.banners),
            (SOUNDS, self.sounds),
            (PREVIEWS, self.previews),
            (KEEP_RUNNING, self.keep_running),
            (TRAY, self.tray),
        ] {
            log_error(core.set_setting(key, &is_on.to_string()));
        }
    }
}

pub(crate) fn init(cx: &mut App) {
    cx.set_global(Settings::load(&core(cx)));
    apply_theme(cx.window_appearance(), cx);
}

/// Changes the settings at once and for good.
pub(crate) fn change(window: &Window, cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let mut settings = *cx.global::<Settings>();
    change(&mut settings);
    settings.save(&core(cx));
    cx.set_global(settings);
    apply_theme(window.appearance(), cx);
}

/// `system` is what the system asks for.
pub(crate) fn apply_theme(system: WindowAppearance, cx: &mut App) {
    let settings = *cx.global::<Settings>();
    let mode = match settings.appearance {
        Appearance::System => system.into(),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    // brings the colors of the theme back too
    Theme::change(mode, None, cx);
    let Some(color) = settings.sidebar.color() else {
        return;
    };
    Theme::update(cx, |theme| {
        theme.sidebar = color;
        theme.title_bar = color;
        theme.title_bar_border = color;
        theme.sidebar_foreground = lighter(color, 0.8);
        theme.sidebar_accent = lighter(color, 0.1);
        theme.sidebar_border = lighter(color, 0.16);
    });
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;
    use crate::theme::tests::contrast;

    #[test]
    fn every_sidebar_is_readable() {
        for (color, name, _) in SidebarColor::ALL {
            let Some(color) = color.color() else {
                continue;
            };
            for background in [color, lighter(color, 0.1)] {
                for text in [white(), lighter(color, 0.8)] {
                    let contrast = contrast(text, background);
                    assert!(contrast >= 4.5, "{name}: {contrast}");
                }
            }
        }
    }
}
