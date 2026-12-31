//! GStreamer, which most Linux systems have. The packages of the system decide what plays.

use std::{cell::Cell, path::Path};

use gstreamer::{
    self as gst, Caps, ClockTime, Element, ElementFactory, IntRange, MessageView, SeekFlags,
    SeekType, State, prelude::*,
};
use gstreamer_app::AppSink;
use gstreamer_video::{VideoFrameExt, VideoFrameRef, VideoInfo};

use super::pixels::{LONGEST, Pixels};

/// Stops when it is dropped.
pub struct Player {
    playbin: Element,
    sink: AppSink,
    is_playing: Cell<bool>,
    has_failed: Cell<bool>,
    speed: Cell<f64>,
    /// The last one that was known, as there is none during a jump.
    position: Cell<f64>,
}

impl Player {
    pub fn new(path: &Path) -> Option<Self> {
        Self::build(path)
            .inspect_err(|e| tracing::warn!("cannot start GStreamer: {e}"))
            .ok()
    }

    fn build(path: &Path) -> Result<Self, gst::glib::Error> {
        gst::init()?;
        let failed = |e: gst::glib::BoolError| {
            gst::glib::Error::new(gst::CoreError::MissingPlugin, &e.to_string())
        };
        let side = IntRange::new(1, LONGEST as i32);
        let caps = Caps::builder("video/x-raw")
            .field("format", "BGRA")
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .field("width", side)
            .field("height", side)
            .build();
        // only the newest frame is of use
        let sink = AppSink::builder()
            .caps(&caps)
            .max_buffers(1)
            .drop(true)
            .build();
        let playbin = ElementFactory::make("playbin")
            .property("uri", gst::glib::filename_to_uri(path, None)?.as_str())
            .property("video-sink", &sink)
            .build()
            .map_err(failed)?;
        // keeps voices as high as they are at other speeds
        if let Ok(tempo) = ElementFactory::make("scaletempo").build() {
            playbin.set_property("audio-filter", &tempo);
        }
        // turns what a phone filmed upright
        let flip = ElementFactory::make("videoflip").property_from_str("video-direction", "auto");
        if let Ok(flip) = flip.build() {
            playbin.set_property("video-filter", &flip);
        }
        Ok(Self {
            playbin,
            sink,
            is_playing: Cell::new(false),
            has_failed: Cell::new(false),
            speed: Cell::new(1.),
            position: Cell::new(0.),
        })
    }

    /// In seconds, 0 while it is not known.
    pub fn duration(&self) -> f64 {
        let duration = self.playbin.query_duration::<ClockTime>();
        duration.map_or(0., ClockTime::seconds_f64)
    }

    pub fn has_failed(&self) -> bool {
        let Some(bus) = self.playbin.bus() else {
            return true;
        };
        while let Some(message) = bus.pop() {
            match message.view() {
                // or a jump back would play on
                MessageView::Eos(_) => self.pause(),
                MessageView::Error(e) => {
                    tracing::warn!("cannot play a video: {}", e.error());
                    self.has_failed.set(true);
                }
                MessageView::AsyncDone(_) if self.playbin.property::<i32>("n-video") == 0 => {
                    self.has_failed.set(true);
                }
                // else it would go on with the sound alone
                MessageView::Element(e) if e.has_name("missing-plugin") => {
                    self.has_failed.set(true);
                }
                _ => {}
            }
        }
        self.has_failed.get()
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing.get()
    }

    pub fn play(&self, speed: f32) {
        let speed = f64::from(speed);
        if self.speed.replace(speed) != speed {
            // the only way to change it
            self.seek(self.position());
        }
        self.is_playing.set(self.go(State::Playing));
    }

    pub fn pause(&self) {
        self.go(State::Paused);
        self.is_playing.set(false);
    }

    fn go(&self, state: State) -> bool {
        let is_going = self.playbin.set_state(state).is_ok();
        if !is_going {
            self.has_failed.set(true);
        }
        is_going
    }

    pub fn set_muted(&self, is_muted: bool) {
        self.playbin.set_property("mute", is_muted);
    }

    pub fn position(&self) -> f64 {
        if let Some(position) = self.playbin.query_position::<ClockTime>() {
            self.position.set(position.seconds_f64());
        }
        self.position.get()
    }

    pub fn seek(&self, to: f64) {
        let jumped = self.playbin.seek(
            self.speed.get(),
            SeekFlags::FLUSH | SeekFlags::ACCURATE,
            SeekType::Set,
            ClockTime::from_seconds_f64(to.max(0.)),
            SeekType::None,
            ClockTime::NONE,
        );
        match jumped {
            Ok(()) => self.position.set(to),
            Err(e) => tracing::warn!("cannot jump in a video: {e}"),
        }
    }

    /// `None` if the last one is still right.
    pub fn frame(&self) -> Option<Pixels> {
        let none = ClockTime::ZERO;
        // the first after a jump, also while it is paused; asking for the others throws it away
        let sample = self.sink.try_pull_preroll(none);
        let sample = sample.or_else(|| self.sink.try_pull_sample(none))?;
        let info = VideoInfo::from_caps(sample.caps()?).ok()?;
        let frame = VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
        let (row, rows) = (info.width() as usize * 4, info.height() as usize);
        let stride = usize::try_from(*frame.plane_stride().first()?).ok()?;
        let mut bytes = Vec::with_capacity(row * rows);
        for line in frame.plane_data(0).ok()?.chunks(stride).take(rows) {
            bytes.extend_from_slice(&line[..row]);
        }
        Some(Pixels {
            width: info.width(),
            height: info.height(),
            bytes,
        })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // or its threads go on
        let _ = self.playbin.set_state(State::Null);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    use super::*;

    fn until<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = get() {
                return found;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no {what}");
            sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn plays_jumps_and_ends() {
        let clip = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/clip.mp4");
        let player = Player::new(Path::new(clip)).unwrap();
        player.play(1.);
        let frame = until("frame", || player.frame());
        assert_eq!((frame.width, frame.height), (320, 180));
        assert_eq!(frame.bytes.len(), 320 * 180 * 4);
        assert!((player.duration() - 8.).abs() < 0.2);
        assert!(!player.has_failed());

        player.pause();
        while player.frame().is_some() {}
        player.seek(4.);
        until("frame after a jump", || player.frame());
        assert!((player.position() - 4.).abs() < 0.2);

        // four seconds in two
        let start = Instant::now();
        player.play(2.);
        until("end", || {
            // the end waits until the last frame is taken
            player.frame();
            player.has_failed();
            (!player.is_playing()).then_some(())
        });
        let took = start.elapsed().as_secs_f64();
        assert!((1.5..3.).contains(&took), "{took}");

        player.seek(2.);
        until("frame after the end", || player.frame());
        sleep(Duration::from_millis(500));
        assert!((player.position() - 2.).abs() < 0.2);
        assert!(!player.is_playing());
    }

    #[test]
    fn says_when_it_cannot_play() {
        let player = Player::new(Path::new("/nothing/here.mp4")).unwrap();
        player.play(1.);
        until("failure", || player.has_failed().then_some(()));
    }
}
