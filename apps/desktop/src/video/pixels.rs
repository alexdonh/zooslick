//! Frames as plain pictures, where GPUI cannot draw those of the system.

use std::sync::Arc;

use gpui_kit::{prelude::*, *};
use image::{Frame, RgbaImage};

use super::Player;

/// Larger frames are made smaller, because each one is copied.
// ponytail: 1080p; hand over textures instead if GPUI ever takes them on Windows and Linux
pub const LONGEST: u32 = 1920;

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Blue, green, red and alpha, row by row.
    pub bytes: Vec<u8>,
}

/// What is on the screen.
#[derive(Default)]
pub struct Screen(Option<Arc<RenderImage>>);

impl Screen {
    pub fn update(&mut self, player: &Player, window: &mut Window, cx: &mut App) {
        let Some(frame) = player.frame() else { return };
        // GPUI wants its bytes in this order too
        let Some(frame) = RgbaImage::from_raw(frame.width, frame.height, frame.bytes) else {
            return;
        };
        let new = Arc::new(RenderImage::new(vec![Frame::new(frame)]));
        if let Some(old) = self.0.replace(new) {
            // or each frame stays in the memory of the graphics card
            cx.drop_image(old, Some(window));
        }
    }

    pub fn draw(&self) -> Option<AnyElement> {
        let frame = self.0.clone()?;
        let picture = img(frame).size_full().object_fit(ObjectFit::Contain);
        Some(picture.into_any_element())
    }
}
