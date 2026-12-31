//! The pictures of a message, one at a time and as large as the window.

use gpui_kit::{
    component::{
        Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::content::{Album, Image};

use crate::{icons::IconName, image_loader::load, key};

pub enum LightboxEvent {
    OpenLink(String),
    Close,
}

/// Above and below a picture that is not zoomed, for the buttons and the name.
const BAR: f32 = 56.;
/// For a button or a key.
const STEP: f32 = 1.5;
const DOUBLE_CLICK: f32 = 2.5;
/// For an arrow key.
const PAN: f32 = 80.;

/// Draw it anywhere in a window; it covers the whole window.
pub struct Lightbox {
    account: Option<i64>,
    album: Album,
    index: usize,
    view: View,
    /// Where the pointer was last while it moves the picture.
    drag: Option<Point<Pixels>>,
    focus: FocusHandle,
    /// Gets the focus back.
    before: Option<FocusHandle>,
}

impl EventEmitter<LightboxEvent> for Lightbox {}

actions!(
    lightbox,
    [Close, ZoomIn, ZoomOut, ResetZoom, Left, Right, Up, Down]
);

pub(crate) fn init(cx: &mut App) {
    let context = Some("Lightbox");
    cx.bind_keys([
        key("escape", Close, context, cx),
        key("+", ZoomIn, context, cx),
        key("=", ZoomIn, context, cx),
        key("-", ZoomOut, context, cx),
        key("0", ResetZoom, context, cx),
        key("left", Left, context, cx),
        key("right", Right, context, cx),
        key("up", Up, context, cx),
        key("down", Down, context, cx),
    ]);
}

/// How a picture lies in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    /// 1 if all of it shows.
    zoom: f32,
    /// From the middle of the window to the middle of the picture.
    offset: Point<f32>,
}

impl View {
    const FIT: Self = Self {
        zoom: 1.,
        offset: point(0., 0.),
    };

    fn is_zoomed(self) -> bool {
        self.zoom > 1.
    }

    /// What is below `at`, seen from the middle of the window, stays there.
    fn zoom_to(self, zoom: f32, at: Point<f32>, picture: Picture) -> Self {
        let zoom = zoom.clamp(1., picture.max_zoom());
        let ratio = zoom / self.zoom;
        let axis = |at: f32, offset: f32| at - (at - offset) * ratio;
        let offset = point(axis(at.x, self.offset.x), axis(at.y, self.offset.y));
        Self { zoom, offset }.inside(picture)
    }

    fn pan(self, by: Point<f32>, picture: Picture) -> Self {
        let offset = point(self.offset.x + by.x, self.offset.y + by.y);
        Self { offset, ..self }.inside(picture)
    }

    /// No edge comes further in than it has to.
    fn inside(self, picture: Picture) -> Self {
        let axis = |offset: f32, picture: f32, window: f32| {
            let room = ((picture * self.zoom - window) / 2.).max(0.);
            offset.clamp(-room, room)
        };
        let (fit, window) = (picture.fit(), picture.window);
        let x = axis(self.offset.x, fit.width, window.width);
        let y = axis(self.offset.y, fit.height, window.height);
        Self {
            offset: point(x, y),
            ..self
        }
    }
}

#[derive(Clone, Copy)]
struct Picture {
    /// In pixels of the file.
    natural: Size<f32>,
    window: Size<f32>,
}

impl Picture {
    /// Its size when all of it shows. Never larger than it is.
    fn fit(self) -> Size<f32> {
        let height = (self.window.height - 2. * BAR).max(1.);
        let scale = (self.window.width / self.natural.width)
            .min(height / self.natural.height)
            .min(1.);
        self.natural.map(|side| side * scale)
    }

    /// Enough to see each pixel of a large one.
    fn max_zoom(self) -> f32 {
        (2. * self.natural.width / self.fit().width).max(5.)
    }
}

impl Lightbox {
    pub fn new(
        account: Option<i64>,
        album: Album,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (focus, before) = (cx.focus_handle(), window.focused(cx));
        window.focus(&focus, cx);
        Self {
            account,
            index: album.index as usize,
            album,
            view: View::FIT,
            drag: None,
            focus,
            before,
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(before) = self.before.take() {
            window.focus(&before, cx);
        }
        cx.emit(LightboxEvent::Close);
    }

    fn image(&self) -> &Image {
        &self.album.images[self.index]
    }

    /// The small one stays while the full one loads, or if it is of a kind we cannot show.
    fn loaded(&self, window: &Window, cx: &mut App) -> Option<std::sync::Arc<RenderImage>> {
        let (account, image) = (self.account?, self.image());
        let mut get = |url: &str| load((account, url.to_owned().into()), window, cx);
        get(image.full_url()).or_else(|| get(&image.url))
    }

    fn picture(&self, window: &Window, cx: &mut App) -> Picture {
        let image = self.image();
        let natural = match (image.width, image.height) {
            (Some(width @ 1..), Some(height @ 1..)) => size(width as f32, height as f32),
            _ => self
                .loaded(window, cx)
                .map(|image| image.size(0).map(|side| i32::from(side).max(1) as f32))
                .unwrap_or(size(240., 180.)),
        };
        Picture {
            natural,
            window: window.viewport_size().map(f32::from),
        }
    }

    fn zoom(
        &mut self,
        zoom: f32,
        at: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let picture = self.picture(window, cx);
        let at = at.map_or(point(0., 0.), |at| {
            let middle = window.viewport_size().map(|side| side / 2.);
            point(
                f32::from(at.x - middle.width),
                f32::from(at.y - middle.height),
            )
        });
        self.view = self.view.zoom_to(zoom, at, picture);
        cx.notify();
    }

    fn pan(&mut self, by: Point<f32>, window: &Window, cx: &mut Context<Self>) {
        let picture = self.picture(window, cx);
        self.view = self.view.pan(by, picture);
        cx.notify();
    }

    /// Stops at the first and the last one.
    fn turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        let index = if forward {
            (self.index + 1).min(self.album.images.len() - 1)
        } else {
            self.index.saturating_sub(1)
        };
        if index != self.index {
            self.index = index;
            self.view = View::FIT;
            self.drag = None;
            cx.notify();
        }
    }

    fn sideways(&mut self, forward: bool, window: &Window, cx: &mut Context<Self>) {
        if self.view.is_zoomed() {
            let by = if forward { -PAN } else { PAN };
            self.pan(point(by, 0.), window, cx);
        } else {
            self.turn(forward, cx);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(20.)).map(f32::from);
        if event.modifiers.secondary(cx) || event.modifiers.control {
            let zoom = self.view.zoom * (delta.y / 200.).exp();
            self.zoom(zoom, Some(event.position), window, cx);
        } else if self.view.is_zoomed() {
            self.pan(delta, window, cx);
        }
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // or the click closes
        cx.stop_propagation();
        if event.click_count == 2 {
            let zoom = if self.view.is_zoomed() {
                1.
            } else {
                DOUBLE_CLICK
            };
            self.zoom(zoom, Some(event.position), window, cx);
        } else if self.view.is_zoomed() {
            self.drag = Some(event.position);
            cx.notify();
        }
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.drag else { return };
        if !event.dragging() {
            // let go outside of the window
            self.drag = None;
            return;
        }
        self.drag = Some(event.position);
        let by = event.position - last;
        self.pan(by.map(f32::from), window, cx);
    }

    fn button(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        is_enabled: bool,
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Button {
        Button::new(id)
            .ghost()
            .small()
            .icon(icon)
            .text_color(white().opacity(if is_enabled { 1. } else { 0.4 }))
            .accessibility_label(label)
            .tooltip(label)
            .disabled(!is_enabled)
            .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
    }

    fn top(&self, max_zoom: f32, cx: &Context<Self>) -> Div {
        let zoom = self.view.zoom;
        let count = self.album.images.len();
        let place = (count > 1).then(|| format!("{} of {count}", self.index + 1));
        let link = self.image().original.clone();
        bar()
            .top_0()
            .child(div().flex_1().children(place))
            .child(self.button(
                "zoom-out",
                IconName::ZoomOut,
                "Zoom out",
                zoom > 1.,
                cx,
                |this, window, cx| this.zoom(this.view.zoom / STEP, None, window, cx),
            ))
            .child(self.button(
                "reset-zoom",
                IconName::Scan,
                "Fit to window",
                zoom > 1.,
                cx,
                |this, window, cx| this.zoom(1., None, window, cx),
            ))
            .child(self.button(
                "zoom-in",
                IconName::ZoomIn,
                "Zoom in",
                zoom < max_zoom,
                cx,
                |this, window, cx| this.zoom(this.view.zoom * STEP, None, window, cx),
            ))
            .children(link.map(|link| {
                Button::new("open-original")
                    .ghost()
                    .small()
                    .label("Open in browser")
                    .text_color(white())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(LightboxEvent::OpenLink(link.clone()));
                    }))
            }))
            .child(self.button(
                "close-image",
                IconName::Close,
                "Close",
                true,
                cx,
                |this, window, cx| this.close(window, cx),
            ))
    }

    fn turn_buttons(&self, cx: &Context<Self>) -> [Div; 2] {
        let last = self.album.images.len() - 1;
        let side = |button: Button| {
            div()
                .absolute()
                .top(relative(0.5))
                .rounded(px(6.))
                .bg(black().opacity(0.6))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(button)
        };
        [
            side(self.button(
                "previous-image",
                IconName::ChevronLeft,
                "Previous image",
                self.index > 0,
                cx,
                |this, _, cx| this.turn(false, cx),
            ))
            .left_4(),
            side(self.button(
                "next-image",
                IconName::ChevronRight,
                "Next image",
                self.index < last,
                cx,
                |this, _, cx| this.turn(true, cx),
            ))
            .right_4(),
        ]
    }
}

fn bar() -> Div {
    h_flex()
        .absolute()
        .left_0()
        .w_full()
        .h(px(BAR))
        .px_4()
        .gap_2()
        .bg(black().opacity(0.6))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

impl Render for Lightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picture = self.picture(window, cx);
        // the window can have become smaller
        self.view = self.view.inside(picture);
        let size = picture.fit().map(|side| px(side * self.view.zoom));
        let window_size = window.viewport_size();
        let left = (window_size.width - size.width) / 2. + px(self.view.offset.x);
        let top = (window_size.height - size.height) / 2. + px(self.view.offset.y);
        let label = self.image().alt.clone().unwrap_or_else(|| "Image".into());
        let url = SharedString::from(self.image().full_url().to_owned());
        let loaded = self.loaded(window, cx).map(|image| {
            // with an id, or moving pictures stand still
            img(image)
                .id(ElementId::Name(url))
                .size_full()
                .object_fit(ObjectFit::Fill)
        });
        let picture_box = div()
            .id("lightbox-picture")
            .test_support()
            .absolute()
            .left(left)
            .top(top)
            .w(size.width)
            .h(size.height)
            .map(|picture| match (self.view.is_zoomed(), self.drag) {
                (false, _) => picture,
                (true, None) => picture.cursor_grab(),
                (true, Some(_)) => picture.cursor_grabbing(),
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .children(loaded);
        let turn_buttons = (self.album.images.len() > 1).then(|| self.turn_buttons(cx));
        let content = div()
            .id("lightbox")
            .test_support()
            .role(Role::Dialog)
            .aria_label(label.clone())
            .track_focus(&self.focus)
            .key_context("Lightbox")
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.zoom(this.view.zoom * STEP, None, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.zoom(this.view.zoom / STEP, None, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &ResetZoom, window, cx| this.zoom(1., None, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Left, window, cx| this.sideways(false, window, cx)))
            .on_action(cx.listener(|this, _: &Right, window, cx| this.sideways(true, window, cx)))
            .on_action(cx.listener(|this, _: &Up, window, cx| this.pan(point(0., PAN), window, cx)))
            .on_action(
                cx.listener(|this, _: &Down, window, cx| this.pan(point(0., -PAN), window, cx)),
            )
            .occlude()
            .relative()
            .overflow_hidden()
            .w(window_size.width)
            .h(window_size.height)
            .bg(black().opacity(0.9))
            .text_color(white())
            .on_scroll(cx.listener(Self::scroll))
            .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| {
                let zoom = this.view.zoom * (1. + event.delta);
                this.zoom(zoom, Some(event.position), window, cx);
            }))
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .child(picture_box)
            .child(self.top(picture.max_zoom(), cx))
            .child(
                bar()
                    .bottom_0()
                    .justify_center()
                    .child(div().truncate().child(label)),
            )
            .children(turn_buttons.into_iter().flatten());
        deferred(anchored().position(point(px(0.), px(0.))).child(content)).with_priority(1)
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    /// Fits at half its size, 800 by 400.
    const WIDE: Picture = Picture {
        natural: size(1600., 800.),
        window: size(800., 600.),
    };

    #[test]
    fn small_pictures_stay_small() {
        let natural = size(100., 50.);
        assert_eq!(Picture { natural, ..WIDE }.fit(), natural);
        assert_eq!(WIDE.fit(), size(800., 400.));
    }

    #[test]
    fn zooms_around_the_pointer() {
        let at = point(200., 100.);
        let view = View::FIT.zoom_to(2., at, WIDE);
        assert_eq!(view.offset, point(-200., -100.));
        // and out again, where nothing is left to move
        assert_eq!(view.zoom_to(0.1, at, WIDE), View::FIT);
        assert_eq!(view.zoom_to(1000., at, WIDE).zoom, WIDE.max_zoom());
    }

    #[test]
    fn stops_at_the_edges() {
        assert_eq!(View::FIT.pan(point(50., 50.), WIDE), View::FIT);
        // 1600 by 800 in 800 by 600
        let view = View::FIT.zoom_to(2., point(0., 0.), WIDE);
        assert_eq!(
            view.pan(point(9999., -9999.), WIDE).offset,
            point(400., -100.)
        );
    }
}
