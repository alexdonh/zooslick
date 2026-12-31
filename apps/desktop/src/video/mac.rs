//! AVFoundation, a part of macOS.
// its bindings have no safe calls
#![allow(unsafe_code)]

use std::{path::Path, ptr::NonNull};

use gpui_kit::{prelude::*, *};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVAsset, AVMediaTypeVideo, AVPlayer, AVPlayerItem, AVPlayerItemVideoOutput, AVVideoComposition,
};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_media::CMTime;
use objc2_core_video::{
    CVPixelBuffer, kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

/// What is on the screen.
#[derive(Default)]
pub struct Screen(Option<CFRetained<CVPixelBuffer>>);

impl Screen {
    pub fn update(&mut self, player: &Player, _: &mut Window, _: &mut App) {
        if let Some(frame) = player.frame() {
            self.0 = Some(frame);
        }
    }

    pub fn draw(&self) -> Option<AnyElement> {
        let frame = self.0.clone()?;
        Some(surface(frame).size_full().into_any_element())
    }
}

/// Stops when it is dropped.
pub struct Player {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Retained<AVPlayerItemVideoOutput>,
    /// In seconds.
    duration: f64,
}

impl Player {
    pub fn new(path: &Path) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
        // SAFETY: on the main thread, and the keys belong to values of these types
        unsafe {
            let asset = AVAsset::assetWithURL(&url);
            #[allow(deprecated)] // the file is on the disk, so there is nothing to wait for
            let tracks = asset.tracksWithMediaType(AVMediaTypeVideo?);
            if !asset.isPlayable() || tracks.is_empty() {
                return None;
            }
            // the only kind of frame that GPUI draws
            let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
            let metal = NSNumber::new_bool(true);
            let wanted: Retained<NSDictionary<NSString, AnyObject>> =
                NSDictionary::from_slices::<NSString>(
                    &[
                        ns_string(kCVPixelBufferPixelFormatTypeKey),
                        ns_string(kCVPixelBufferMetalCompatibilityKey),
                    ],
                    &[format.as_ref(), metal.as_ref()],
                );
            let output = AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
                AVPlayerItemVideoOutput::alloc(),
                Some(&wanted),
            );
            let item = AVPlayerItem::playerItemWithAsset(&asset, main);
            // turns what a phone filmed upright
            #[allow(deprecated)]
            let upright = AVVideoComposition::videoCompositionWithPropertiesOfAsset(&asset);
            item.setVideoComposition(Some(&upright));
            item.addOutput(&output);
            let player = AVPlayer::initWithPlayerItem(AVPlayer::alloc(main), Some(&item));
            Some(Self {
                duration: seconds(asset.duration()),
                player,
                item,
                output,
            })
        }
    }

    /// In seconds, 0 while it is not known.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// `new` refuses what does not play.
    pub fn has_failed(&self) -> bool {
        false
    }

    pub fn is_playing(&self) -> bool {
        // SAFETY: on the main thread, as in all of these
        unsafe { self.player.rate() != 0. }
    }

    pub fn play(&self, speed: f32) {
        unsafe { self.player.setRate(speed) }
    }

    pub fn pause(&self) {
        unsafe { self.player.pause() }
    }

    pub fn set_muted(&self, is_muted: bool) {
        unsafe { self.player.setMuted(is_muted) }
    }

    pub fn position(&self) -> f64 {
        unsafe { seconds(self.item.currentTime()) }
    }

    pub fn seek(&self, to: f64) {
        unsafe {
            let (to, exactly) = (CMTime::with_seconds(to, 600), CMTime::new(0, 1));
            let (player, before) = (&self.player, exactly);
            player.seekToTime_toleranceBefore_toleranceAfter(to, before, exactly);
        }
    }

    /// `None` if the last one is still right.
    fn frame(&self) -> Option<CFRetained<CVPixelBuffer>> {
        unsafe {
            let now = self.item.currentTime();
            if !self.output.hasNewPixelBufferForItemTime(now) {
                return None;
            }
            let output = &self.output;
            let frame =
                output.copyPixelBufferForItemTime_itemTimeForDisplay(now, std::ptr::null_mut())?;
            Some(CFRetained::retain(NonNull::from(&*frame)))
        }
    }
}

/// They are the same thing to the system.
fn ns_string(text: &CFString) -> &NSString {
    // SAFETY: toll-free bridged
    unsafe { &*std::ptr::from_ref(text).cast() }
}

/// 0 while it is not known.
fn seconds(time: CMTime) -> f64 {
    let seconds = unsafe { time.seconds() };
    if seconds.is_finite() { seconds } else { 0. }
}
