//! Plays a downloaded video in a window of its own. The system decodes, GPUI draws.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::{
    component::{
        Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        slider::{Slider, SliderEvent, SliderState},
        v_flex,
    },
    prelude::*,
    *,
};

use crate::{CloseWindow, icons::IconName, key};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(not(target_os = "macos"))]
mod pixels;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use self::linux::Player;
#[cfg(target_os = "macos")]
use self::mac::{Player, Screen};
#[cfg(not(target_os = "macos"))]
use self::pixels::Screen;
#[cfg(target_os = "windows")]
use self::windows::Player;

/// Of the media that core saves as files.
const KINDS: [&str; 5] = ["m4v", "mkv", "mov", "mp4", "webm"];
const SPEEDS: [f32; 7] = [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];
/// For an arrow key, in seconds.
const STEP: f64 = 5.;
/// Jumps stop this long before the end, where there still is a picture.
const LAST: f64 = 0.1;
/// The new picture comes this long after a jump, at most.
const SETTLE: Duration = Duration::from_millis(500);

actions!(
    video,
    [Close, PlayPause, Mute, FullScreen, Backward, Forward]
);

/// There is one at a time, so only one makes sound.
#[derive(Default)]
struct Open(Option<AnyWindowHandle>);
impl Global for Open {}

pub(crate) fn init(cx: &mut App) {
    let context = Some("Video");
    cx.bind_keys([
        key("escape", Close, context, cx),
        key("space", PlayPause, context, cx),
        key("m", Mute, context, cx),
        key("f", FullScreen, context, cx),
        key("left", Backward, context, cx),
        key("right", Forward, context, cx),
    ]);
}

pub(crate) fn window(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<Open>()?.0
}

/// False if it is no video, or if we know at once that it does not play.
pub(crate) fn open(path: &Path, cx: &mut App) -> bool {
    let kind = path.extension().unwrap_or_default().to_ascii_lowercase();
    if !KINDS.iter().any(|known| kind == *known) {
        return false;
    }
    let Some(player) = Player::new(path) else {
        return false;
    };
    if let Some(old) = cx.default_global::<Open>().0.take() {
        let _ = old.update(cx, |_, window, _| window.remove_window());
    }
    // the cache puts a hash in front
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.split_once('-').map_or(&*name, |(_, name)| name);
    let name = SharedString::from(name.to_owned());
    let bounds = Bounds::centered(None, size(px(960.), px(620.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(420.), px(280.))),
        app_id: Some("com.zooslick.app".into()),
        titlebar: Some(TitlebarOptions {
            title: Some(name.clone()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let path = path.to_owned();
    let window = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Video::new(name, path, player, window, cx))
    });
    cx.spawn(async move |cx| match window.await {
        Ok((window, _)) => cx.update(|cx| cx.set_global(Open(Some(window)))),
        Err(e) => tracing::warn!("cannot open a window for a video: {e}"),
    })
    .detach();
    true
}

struct Video {
    name: SharedString,
    path: PathBuf,
    player: Player,
    screen: Screen,
    speed: f32,
    is_muted: bool,
    /// Where to and when, until the player is there.
    jump: Option<(f64, Instant)>,
    /// If the next frame of the window looks for a new picture.
    is_waiting: bool,
    slider: Entity<SliderState>,
    focus: FocusHandle,
    _slider_events: Subscription,
}

impl Video {
    fn new(
        name: SharedString,
        path: PathBuf,
        player: Player,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // of the whole, as the length is not known at first
        let slider = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.0001));
        let events = cx.subscribe_in(&slider, window, |this, _, event, window, cx| {
            if let SliderEvent::Change(to) = event {
                this.seek(f64::from(to.end()) * this.player.duration(), window, cx);
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        player.play(1.);
        let mut this = Self {
            name,
            path,
            player,
            screen: Screen::default(),
            speed: 1.,
            is_muted: false,
            jump: Some((0., Instant::now())),
            is_waiting: false,
            slider,
            focus,
            _slider_events: events,
        };
        this.wait(window, cx);
        this
    }

    fn position(&self) -> f64 {
        self.jump
            .map_or_else(|| self.player.position(), |(to, _)| to)
    }

    fn wait(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_waiting {
            self.is_waiting = true;
            cx.on_next_frame(window, Self::tick);
        }
        cx.notify();
    }

    /// Goes on while it plays, and after a jump until the picture is there.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_waiting = false;
        if self.player.has_failed() {
            // another program may know this kind
            cx.open_with_system(&self.path);
            window.remove_window();
            return;
        }
        self.screen.update(&self.player, window, cx);
        self.jump.take_if(|(_, when)| when.elapsed() > SETTLE);
        let part = (self.position() / self.player.duration().max(0.1)) as f32;
        self.slider
            .update(cx, |slider, cx| slider.set_value(part, window, cx));
        if self.player.is_playing() || self.jump.is_some() {
            self.wait(window, cx);
        }
        cx.notify();
    }

    fn seek(&mut self, to: f64, window: &mut Window, cx: &mut Context<Self>) {
        let to = to.clamp(0., (self.player.duration() - LAST).max(0.));
        self.player.seek(to);
        self.jump = Some((to, Instant::now()));
        self.wait(window, cx);
    }

    fn play_or_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.player.is_playing() {
            self.player.pause();
        } else {
            if self.position() >= self.player.duration() - LAST - 0.05 {
                self.seek(0., window, cx);
            }
            self.player.play(self.speed);
        }
        self.wait(window, cx);
    }

    fn mute(&mut self, cx: &mut Context<Self>) {
        self.is_muted = !self.is_muted;
        self.player.set_muted(self.is_muted);
        cx.notify();
    }

    fn set_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.speed = speed;
        if self.player.is_playing() {
            self.player.play(speed);
        }
        cx.notify();
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let button = |id, icon, label: &'static str| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .text_color(white())
                .accessibility_label(label)
                .tooltip(label)
        };
        let play = if self.player.is_playing() {
            button("play", IconName::Pause, "Pause")
        } else {
            button("play", IconName::Play, "Play")
        };
        let mute = if self.is_muted {
            button("mute", IconName::VolumeX, "Unmute")
        } else {
            button("mute", IconName::Volume, "Mute")
        };
        let (this, current) = (cx.entity(), self.speed);
        let speed = Button::new("speed")
            .ghost()
            .small()
            .label(speed_text(current))
            .text_color(white())
            .accessibility_label("Playback speed")
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                SPEEDS.into_iter().fold(menu, |menu, speed| {
                    let this = this.clone();
                    let item = PopupMenuItem::new(speed_text(speed)).checked(speed == current);
                    menu.item(item.on_click(move |_, _, cx| {
                        this.update(cx, |this, cx| this.set_speed(speed, cx));
                    }))
                })
            });
        let time = format!(
            "{} / {}",
            clock(self.position()),
            clock(self.player.duration())
        );
        h_flex()
            .flex_none()
            .w_full()
            .px_3()
            .py_2()
            .gap_3()
            .text_size(px(13.))
            .child(play.on_click(cx.listener(|this, _, window, cx| this.play_or_pause(window, cx))))
            .child(div().flex_none().child(time))
            .child(
                div()
                    .flex_1()
                    .child(Slider::new(&self.slider).accessibility_label("Position")),
            )
            .child(mute.on_click(cx.listener(|this, _, _, cx| this.mute(cx))))
            .child(speed)
            .child(
                button("full-screen", IconName::Maximize, "Full screen")
                    .on_click(|_, window, _| window.toggle_fullscreen()),
            )
    }
}

impl Render for Video {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("video")
            .test_support()
            .role(Role::Video)
            .aria_label(self.name.clone())
            .track_focus(&self.focus)
            .key_context("Video")
            .on_action(|_: &Close, window, _| {
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                } else {
                    window.remove_window();
                }
            })
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_action(
                cx.listener(|this, _: &PlayPause, window, cx| this.play_or_pause(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Mute, _, cx| this.mute(cx)))
            .on_action(|_: &FullScreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(|this, _: &Backward, window, cx| {
                this.seek(this.position() - STEP, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Forward, window, cx| {
                this.seek(this.position() + STEP, window, cx);
            }))
            .size_full()
            .bg(black())
            .text_color(white())
            .child(
                div()
                    .id("video-picture")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_click(cx.listener(|this, _, window, cx| this.play_or_pause(window, cx)))
                    .children(self.screen.draw()),
            )
            .child(self.controls(cx))
    }
}

fn speed_text(speed: f32) -> String {
    format!("{speed}×")
}

fn clock(seconds: f64) -> String {
    let all = seconds as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn times_read_as_on_a_clock() {
        assert_eq!(clock(0.9), "0:00");
        assert_eq!(clock(61.), "1:01");
        assert_eq!(clock(3725.), "1:02:05");
    }
}
