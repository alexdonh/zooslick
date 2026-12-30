//! Where the window was, for the next start.

use gpui_kit::*;
use serde_json::{Value, json};
use zooslack_core::Core;

const KEY: &str = "window";

/// On macOS positions count from the corner of the display, so that is saved too.
pub fn save(core: &Core, bounds: WindowBounds, display: Option<String>) {
    let state = match bounds {
        WindowBounds::Windowed(_) => "windowed",
        WindowBounds::Maximized(_) => "maximized",
        WindowBounds::Fullscreen(_) => "fullscreen",
    };
    let Bounds { origin, size } = bounds.get_bounds();
    let [x, y, w, h] = [origin.x, origin.y, size.width, size.height].map(f32::from);
    let value = json!({"state": state, "bounds": [x, y, w, h], "display": display});
    if let Err(e) = core.set_setting(KEY, &value.to_string()) {
        tracing::warn!("window size not saved: {e}");
    }
}

pub fn restore(core: &Core, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let saved = core.setting(KEY).ok().flatten();
    let saved = saved.and_then(|value| parse(&value));
    let Some((bounds, display)) = saved else {
        let size = size(px(1280.), px(820.));
        return (WindowBounds::centered(None, size, cx), None);
    };
    let displays = cx.displays();
    let same = displays
        .iter()
        .find(|d| display.is_some() && uuid(&***d) == display);
    // without that display the window would open out of sight
    let rect = match same {
        Some(d) if is_reachable(bounds.get_bounds(), d.bounds().size) => bounds.get_bounds(),
        _ => Bounds::centered(None, bounds.get_bounds().size, cx),
    };
    let bounds = match bounds {
        WindowBounds::Windowed(_) => WindowBounds::Windowed(rect),
        WindowBounds::Maximized(_) => WindowBounds::Maximized(rect),
        WindowBounds::Fullscreen(_) => WindowBounds::Fullscreen(rect),
    };
    (bounds, same.map(|d| d.id()))
}

pub fn uuid(display: &dyn PlatformDisplay) -> Option<String> {
    Some(display.uuid().ok()?.to_string())
}

fn parse(value: &str) -> Option<(WindowBounds, Option<String>)> {
    let value: Value = serde_json::from_str(value).ok()?;
    let [x, y, w, h] = serde_json::from_value::<[f32; 4]>(value["bounds"].clone()).ok()?;
    if w < 1. || h < 1. {
        return None;
    }
    let bounds = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let bounds = match value["state"].as_str()? {
        "maximized" => WindowBounds::Maximized(bounds),
        "fullscreen" => WindowBounds::Fullscreen(bounds),
        _ => WindowBounds::Windowed(bounds),
    };
    Some((bounds, value["display"].as_str().map(Into::into)))
}

/// Enough of the title bar is on the display to drag the window.
fn is_reachable(window: Bounds<Pixels>, display: Size<Pixels>) -> bool {
    let margin = px(80.);
    window.left() < display.width - margin
        && window.right() > margin
        && window.top() >= px(0.)
        && window.top() < display.height - margin
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn refuses_values_that_make_no_window() {
        let good = r#"{"state":"maximized","bounds":[1,2,900,700],"display":"a"}"#;
        let (bounds, display) = parse(good).unwrap();
        assert!(matches!(bounds, WindowBounds::Maximized(_)));
        assert_eq!(bounds.get_bounds().size, size(px(900.), px(700.)));
        assert_eq!(display.as_deref(), Some("a"));
        for bad in [
            "",
            "{}",
            r#"{"state":"windowed","bounds":[1,2,0,0]}"#,
            r#"{"state":"windowed","bounds":[1,2]}"#,
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_window_out_of_sight_is_not_reachable() {
        let display = size(px(1440.), px(900.));
        let at = |x, y| {
            let window = Bounds::new(point(px(x), px(y)), size(px(800.), px(600.)));
            is_reachable(window, display)
        };
        assert!(at(0., 0.));
        assert!(at(-700., 100.));
        assert!(!at(-790., 100.));
        assert!(!at(1400., 100.));
        assert!(!at(100., 890.));
        assert!(!at(100., -50.));
    }
}
