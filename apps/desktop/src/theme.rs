//! Colours and fonts. Views take them from gpui-kit's theme; what it has no name for is here.

use std::borrow::Cow;

use gpui_kit::{
    component::{Theme, ThemeRegistry},
    *,
};
use zooslick_core::{content::CodeStyle, vm::legible_color};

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
    let light = registry.themes()["Zooslick Light"].clone();
    let dark = registry.themes()["Zooslick Dark"].clone();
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

/// Parses `#rgb` or `#rrggbb` into a color. Returns `None` for invalid or empty strings.
pub fn hex_color(hex: &str) -> Option<Hsla> {
    let digits = hex.trim().strip_prefix('#')?;
    let value = match digits.len() {
        3 => {
            let mut full = 0u32;
            for ch in digits.chars() {
                let nibble = ch.to_digit(16)?;
                full = (full << 8) | (nibble << 4) | nibble;
            }
            full
        }
        6 => u32::from_str_radix(digits, 16).ok()?,
        _ => return None,
    };
    Some(rgb(value).into())
}

/// The colour of a channel, as it can be seen on `behind`.
pub(crate) fn channel_color(hex: &str, behind: Hsla) -> Option<Hsla> {
    hex_color(hex)?;
    let rgb = behind.to_rgb();
    let [r, g, b] = [rgb.r, rgb.g, rgb.b].map(|part| (part * 255.).round() as u8);
    hex_color(&legible_color(hex, &format!("#{r:02x}{g:02x}{b:02x}")))
}

/// Behind words that ask for attention.
pub fn mention(cx: &App) -> Hsla {
    let dark = Theme::global(cx).mode.is_dark();
    rgb(if dark { 0x4A3F1A } else { 0xFCF4DA }).into()
}

/// Behind messages that mention the person. Links have to stay readable on it, so the bar at
/// its side does the calling.
pub(crate) fn mention_row(is_dark: bool) -> Hsla {
    rgb(if is_dark { 0x26241D } else { 0xFCF4DA }).into()
}

/// The bar next to messages that mention the person.
pub(crate) fn mention_bar() -> Hsla {
    rgb(0xE8A317).into()
}

/// Colours in the content of messages: of the text, and behind it where there are two.
pub(crate) struct ContentColors {
    is_dark: bool,
    pub link: Hsla,
    pub mention: (Hsla, Hsla),
    pub search_hit: (Hsla, Hsla),
    pub alert_word: (Hsla, Hsla),
    pub inserted: (Hsla, Hsla),
    pub deleted: (Hsla, Hsla),
    pub code_background: Hsla,
}

impl ContentColors {
    pub(crate) fn new(is_dark: bool) -> Self {
        let color = |light, dark| rgb(if is_dark { dark } else { light }).into();
        Self {
            is_dark,
            link: color(0x1264A3, 0x1D9BD1),
            mention: (color(0x0B4C8C, 0x7CC8F0), color(0xE3F0F9, 0x1B3A4B)),
            search_hit: (color(0x1D1C1D, 0x1D1C1D), color(0xFFE27A, 0xE8C547)),
            alert_word: (color(0x1D1C1D, 0xF3E3B0), color(0xFCE9B0, 0x4A3F1A)),
            inserted: (color(0x0B4F30, 0xB5E8CC), color(0xD3F0DF, 0x17402B)),
            deleted: (color(0x8A1533, 0xF5BFCB), color(0xFADDE3, 0x4F1D2A)),
            code_background: color(0xF4F4F4, 0x222529),
        }
    }

    /// On `code_background`.
    pub(crate) fn code(&self, style: CodeStyle) -> Hsla {
        let (light, dark) = match style {
            CodeStyle::Plain | CodeStyle::Name => (0x1D1C1D, 0xD1D2D3),
            CodeStyle::Operator => (0x4A494A, 0xB8B9BA),
            CodeStyle::Keyword => (0x7A3E9D, 0xC99BEA),
            CodeStyle::Function => (0x0B5CAD, 0x79B8F2),
            CodeStyle::Type => (0x8A4B00, 0xE0B169),
            CodeStyle::String | CodeStyle::Inserted => (0x176B3A, 0x8CC98F),
            CodeStyle::Number => (0xA3340B, 0xF0A37A),
            CodeStyle::Comment => (0x5F6368, 0x9A9DA1),
            CodeStyle::Deleted | CodeStyle::Error => (0xB3123C, 0xF08A9B),
        };
        rgb(if self.is_dark { dark } else { light }).into()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    /// As WCAG 2 defines it.
    pub(crate) fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let color = color.to_rgb();
            let part = |c: f32| match c <= 0.04045 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            };
            0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b)
        };
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn channels_can_be_seen() {
        for behind in [0xFFFFFF, 0x1A1D21, 0x3F0E40, 0x19171D] {
            let behind = rgb(behind).into();
            for (hex, _) in zooslick_core::vm::CHANNEL_COLORS {
                let contrast = contrast(channel_color(hex, behind).unwrap(), behind);
                assert!(contrast >= 2.95, "{contrast} for {hex} on {behind:?}");
            }
        }
        assert_eq!(channel_color("", white()), None);
    }

    #[test]
    fn content_is_readable() {
        use CodeStyle::*;
        let styles = [
            Plain, Keyword, Name, Function, Type, String, Number, Comment, Operator, Inserted,
            Deleted, Error,
        ];
        for is_dark in [false, true] {
            let colors = ContentColors::new(is_dark);
            let page = rgb(if is_dark { 0x1A1D21 } else { 0xFFFFFF }).into();
            let code = styles.map(|style| (colors.code(style), colors.code_background));
            let others = [
                (colors.link, page),
                (colors.link, colors.code_background),
                (colors.link, mention_row(is_dark)),
                colors.mention,
                colors.search_hit,
                colors.alert_word,
                colors.inserted,
                colors.deleted,
            ];
            for (text, behind) in code.into_iter().chain(others) {
                let contrast = contrast(text, behind);
                assert!(contrast >= 4.5, "{contrast} for {text:?} on {behind:?}");
            }
        }
    }
}
