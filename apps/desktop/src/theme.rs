//! Colours and fonts. Views take them from gpui-kit's theme; what it has no name for is here.

use std::borrow::Cow;

use gpui_kit::{
    component::{Theme, ThemeRegistry},
    *,
};

const THEMES: &str = include_str!("../assets/themes.json");
const FONTS: [&[u8]; 5] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Italic.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../assets/fonts/Inter-BoldItalic.ttf"),
];

pub(crate) fn init(cx: &mut App) {
    let fonts = FONTS.map(Cow::Borrowed).to_vec();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        tracing::warn!("using the system font: {e}");
    }
    let registry = ThemeRegistry::global_mut(cx);
    registry
        .load_themes_from_str(THEMES)
        .expect("our themes are valid");
    let light = registry.themes()["Zoolip Light"].clone();
    let dark = registry.themes()["Zoolip Dark"].clone();
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    Theme::sync_system_appearance(None, cx);
}

/// Behind the number of unread mentions, with white text.
pub fn badge() -> Hsla {
    rgb(0xE01E5A).into()
}

/// Behind messages and words that mention the person.
pub fn mention(cx: &App) -> Hsla {
    let dark = Theme::global(cx).mode.is_dark();
    rgb(if dark { 0x4A3F1A } else { 0xFCF4DA }).into()
}
