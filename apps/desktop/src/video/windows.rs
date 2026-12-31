//! Media Foundation, a part of Windows.
// its bindings have no safe calls
#![allow(unsafe_code)]

use std::{
    cell::RefCell,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::{RECT, S_OK},
        Graphics::{
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap,
                IWICImagingFactory, WICBitmapCacheOnDemand,
            },
        },
        Media::MediaFoundation::{
            CLSID_MFMediaEngineClassFactory, IMFMediaEngine, IMFMediaEngineClassFactory,
            IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MF_MEDIA_ENGINE_CALLBACK,
            MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_READY_HAVE_METADATA,
            MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION, MFCreateAttributes, MFSTARTUP_FULL,
            MFShutdown, MFStartup,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{BSTR, Interface, Result, implement},
};

use super::pixels::{LONGEST, Pixels};

/// Stops when it is dropped.
pub struct Player {
    engine: IMFMediaEngine,
    images: IWICImagingFactory,
    /// Where frames are copied to, with its size.
    page: RefCell<Option<(IWICBitmap, u32, u32)>>,
    has_failed: Arc<AtomicBool>,
    // after the engine
    _foundation: Foundation,
}

/// Media Foundation counts who uses it.
struct Foundation;

impl Foundation {
    fn new() -> Result<Self> {
        // SAFETY: has no conditions
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };
        Ok(Self)
    }
}

impl Drop for Foundation {
    fn drop(&mut self) {
        // SAFETY: once for each start
        let _ = unsafe { MFShutdown() };
    }
}

/// Is called on other threads.
#[implement(IMFMediaEngineNotify)]
struct Notify(Arc<AtomicBool>);

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, why: usize, code: u32) -> Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            tracing::warn!("cannot play a video: {why}, {code:#x}");
            self.0.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

impl Player {
    pub fn new(path: &Path) -> Option<Self> {
        Self::build(path)
            .inspect_err(|e| tracing::warn!("cannot start Media Foundation: {e}"))
            .ok()
    }

    fn build(path: &Path) -> Result<Self> {
        let foundation = Foundation::new()?;
        let has_failed = Arc::new(AtomicBool::new(false));
        let notify: IMFMediaEngineNotify = Notify(has_failed.clone()).into();
        // SAFETY: GPUI has started COM on this thread, and all pointers are to values that live
        // through the calls
        let (engine, images) = unsafe {
            let mut wanted = None;
            MFCreateAttributes(&mut wanted, 2)?;
            let wanted = wanted.expect("made without an error");
            wanted.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            let format = DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32;
            wanted.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, format)?;
            let engines: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            // without a window of its own it hands the frames to us
            let engine = engines.CreateInstance(0, &wanted)?;
            let images: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            (engine, images)
        };
        let player = Self {
            engine,
            images,
            page: RefCell::default(),
            has_failed,
            _foundation: foundation,
        };
        // SAFETY: as above
        unsafe {
            player
                .engine
                .SetSource(&BSTR::from(&*path.to_string_lossy()))?
        };
        Ok(player)
    }

    /// In seconds, 0 while it is not known.
    pub fn duration(&self) -> f64 {
        // SAFETY: the engine lives, as in all of these
        let duration = unsafe { self.engine.GetDuration() };
        if duration.is_finite() { duration } else { 0. }
    }

    pub fn has_failed(&self) -> bool {
        // else it would go on with the sound alone
        let is_sound = unsafe {
            self.engine.GetReadyState() >= MF_MEDIA_ENGINE_READY_HAVE_METADATA.0 as u16
                && !self.engine.HasVideo().as_bool()
        };
        is_sound || self.has_failed.load(Ordering::Relaxed)
    }

    pub fn is_playing(&self) -> bool {
        unsafe { !self.engine.IsPaused().as_bool() && !self.engine.IsEnded().as_bool() }
    }

    pub fn play(&self, speed: f32) {
        let speed = speed.into();
        // the first one counts while it still loads
        self.check(unsafe { self.engine.SetDefaultPlaybackRate(speed) });
        self.check(unsafe { self.engine.SetPlaybackRate(speed) });
        if unsafe { self.engine.Play() }.is_err() {
            self.has_failed.store(true, Ordering::Relaxed);
        }
    }

    pub fn pause(&self) {
        self.check(unsafe { self.engine.Pause() });
    }

    pub fn set_muted(&self, is_muted: bool) {
        self.check(unsafe { self.engine.SetMuted(is_muted) });
    }

    pub fn position(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }

    pub fn seek(&self, to: f64) {
        self.check(unsafe { self.engine.SetCurrentTime(to) });
    }

    fn check(&self, result: Result<()>) {
        if let Err(e) = result {
            tracing::warn!("a video did not do as told: {e}");
        }
    }

    /// `None` if the last one is still right.
    pub fn frame(&self) -> Option<Pixels> {
        let mut when = 0;
        // SAFETY: as the method of the same name does, which hides that there is no new frame
        let is_new = unsafe {
            (self.engine.vtable().OnVideoStreamTick)(self.engine.as_raw(), &mut when) == S_OK
        };
        if !is_new {
            return None;
        }
        self.copy()
            .inspect_err(|e| tracing::warn!("cannot read a video frame: {e}"))
            .ok()
    }

    fn copy(&self) -> Result<Pixels> {
        let (mut width, mut height) = (0, 0);
        unsafe {
            let (width, height) = (Some(&raw mut width), Some(&raw mut height));
            self.engine.GetNativeVideoSize(width, height)?;
        }
        let (width, height) = shrink(width, height);
        let mut page = self.page.borrow_mut();
        let page = match &mut *page {
            Some((page, w, h)) if (*w, *h) == (width, height) => page,
            page => {
                let new = unsafe {
                    let format = &GUID_WICPixelFormat32bppPBGRA;
                    let cache = WICBitmapCacheOnDemand;
                    self.images.CreateBitmap(width, height, format, cache)?
                };
                &mut page.insert((new, width, height)).0
            }
        };
        let all = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        let mut bytes = vec![0; width as usize * height as usize * 4];
        // SAFETY: the rectangle and the bytes are as large as the bitmap
        unsafe {
            self.engine.TransferVideoFrame(&*page, None, &all, None)?;
            page.CopyPixels(std::ptr::null(), width * 4, &mut bytes)?;
        }
        // videos have none, but what is there is not always 255
        bytes.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Ok(Pixels {
            width,
            height,
            bytes,
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.check(unsafe { self.engine.Shutdown() });
    }
}

/// Into `LONGEST`, and never to nothing.
fn shrink(width: u32, height: u32) -> (u32, u32) {
    let scale = (f64::from(LONGEST) / f64::from(width.max(height).max(1))).min(1.);
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (side(width), side(height))
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn large_frames_shrink() {
        assert_eq!(shrink(3840, 2160), (1920, 1080));
        assert_eq!(shrink(1080, 2400), (864, 1920));
        assert_eq!(shrink(640, 360), (640, 360));
    }
}
