//! One picture, as large as the window.

use gpui_kit::{
    component::{
        IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::content::Image;

use crate::{image_loader::Picture, key};

pub enum LightboxEvent {
    OpenLink(String),
    Close,
}

/// Draw it anywhere in a window; it covers the whole window.
pub struct Lightbox {
    account: Option<i64>,
    image: Image,
    focus: FocusHandle,
    /// Gets the focus back.
    before: Option<FocusHandle>,
}

impl EventEmitter<LightboxEvent> for Lightbox {}

actions!(lightbox, [Close]);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([key("escape", Close, Some("Lightbox"), cx)]);
}

impl Lightbox {
    pub fn new(
        account: Option<i64>,
        image: Image,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (focus, before) = (cx.focus_handle(), window.focused(cx));
        window.focus(&focus, cx);
        Self {
            account,
            image,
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

    fn picture(&self) -> Option<Picture> {
        let (account, image) = (self.account?, &self.image);
        let small = Picture::new(account, image.url.clone()).fit(ObjectFit::ScaleDown);
        let full = image.full_url();
        if full == image.url {
            return Some(small);
        }
        // the small one stays when the full one is of a kind we cannot show
        let full = Picture::new(account, full.to_owned());
        Some(full.fit(ObjectFit::ScaleDown).fallback(small))
    }
}

impl Render for Lightbox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let label = self.image.alt.clone().unwrap_or_else(|| "Image".into());
        let link = self.image.original.clone();
        let buttons = h_flex()
            .justify_end()
            .gap_2()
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
            .child(
                Button::new("close-image")
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .text_color(white())
                    .accessibility_label("Close")
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        let content = v_flex()
            .id("lightbox")
            .test_support()
            .role(Role::Dialog)
            .aria_label(label.clone())
            .track_focus(&self.focus)
            .key_context("Lightbox")
            .on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx)))
            .occlude()
            .w(size.width)
            .h(size.height)
            .p_4()
            .gap_4()
            .bg(black().opacity(0.9))
            .text_color(white())
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .child(buttons)
            .child(div().flex_1().min_h_0().w_full().children(self.picture()))
            .child(div().flex_none().w_full().text_center().child(label));
        deferred(anchored().position(point(px(0.), px(0.))).child(content)).with_priority(1)
    }
}
