//! Pictures from the server, decoded and kept in memory while they are in use.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{prelude::*, *};

use crate::core;

/// For decoded pictures, in bytes. The files are on disk as well.
const LIMIT: usize = 128 * 1024 * 1024;
/// A failed picture is tried again when it is drawn after this time.
const RETRY: Duration = Duration::from_secs(30);

type Key = (i64, SharedString);

#[derive(Default)]
struct Images {
    entries: HashMap<Key, Entry>,
    /// Counts draws, to know what was not used for the longest time.
    clock: u64,
}

impl Global for Images {}

struct Entry {
    state: State,
    used: u64,
}

enum State {
    /// With the views that wait for it.
    Loading(HashSet<EntityId>),
    Ready(Arc<RenderImage>),
    Failed(Instant),
}

impl Images {
    /// `None` until it is there. The second value asks to load it.
    fn get(&mut self, key: &Key, view: EntityId) -> (Option<Arc<RenderImage>>, bool) {
        self.clock += 1;
        let used = self.clock;
        let loading = || State::Loading(HashSet::from([view]));
        let Some(entry) = self.entries.get_mut(key) else {
            let state = loading();
            self.entries.insert(key.clone(), Entry { state, used });
            return (None, true);
        };
        entry.used = used;
        match &mut entry.state {
            State::Ready(image) => (Some(image.clone()), false),
            State::Loading(views) => {
                views.insert(view);
                (None, false)
            }
            State::Failed(when) if when.elapsed() < RETRY => (None, false),
            State::Failed(_) => {
                entry.state = loading();
                (None, true)
            }
        }
    }

    /// The views to draw again, and the pictures that had to make room.
    fn finish(
        &mut self,
        key: Key,
        image: Option<Arc<RenderImage>>,
        limit: usize,
    ) -> (HashSet<EntityId>, Vec<Arc<RenderImage>>) {
        let Some(entry) = self.entries.get_mut(&key) else {
            return Default::default();
        };
        let state = match image {
            Some(image) => State::Ready(image),
            None => State::Failed(Instant::now()),
        };
        let State::Loading(views) = std::mem::replace(&mut entry.state, state) else {
            return Default::default();
        };

        let ready = self
            .entries
            .iter()
            .filter_map(|(k, entry)| match &entry.state {
                State::Ready(image) => Some((entry.used, k.clone(), bytes(image))),
                _ => None,
            });
        let mut ready: Vec<_> = ready.collect();
        ready.sort_unstable_by_key(|(used, ..)| *used);
        let mut total: usize = ready.iter().map(|(.., bytes)| bytes).sum();
        let mut dropped = vec![];
        for (_, old, bytes) in ready {
            if total <= limit {
                break;
            }
            // one that is larger than the limit still has to show
            if old == key {
                continue;
            }
            total -= bytes;
            if let Some(Entry {
                state: State::Ready(image),
                ..
            }) = self.entries.remove(&old)
            {
                dropped.push(image);
            }
        }
        (views, dropped)
    }
}

fn bytes(image: &RenderImage) -> usize {
    let frames = 0..image.frame_count();
    frames
        .filter_map(|i| image.as_bytes(i))
        .map(<[u8]>::len)
        .sum()
}

pub(crate) fn load(key: Key, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let (image, wanted) = cx
        .default_global::<Images>()
        .get(&key, window.current_view());
    if wanted {
        let (core, svg) = (core(cx), cx.svg_renderer());
        cx.spawn(async move |cx| {
            let image = match core.image(key.0, key.1.to_string()).await {
                Ok(file) => {
                    let decode = async move { decode(file, svg) };
                    cx.background_executor().spawn(decode).await
                }
                Err(e) => {
                    tracing::warn!("cannot load an image: {e}");
                    None
                }
            };
            cx.update(|cx| {
                let images = cx.default_global::<Images>();
                let (views, dropped) = images.finish(key, image, LIMIT);
                views.into_iter().for_each(|view| cx.notify(view));
                dropped.into_iter().for_each(|old| cx.drop_image(old, None));
            });
        })
        .detach();
    }
    image
}

pub(crate) fn decode(file: Vec<u8>, svg: SvgRenderer) -> Option<Arc<RenderImage>> {
    let image = Image::from_bytes(format(&file)?, file);
    let decoded = image.to_image_data(svg);
    decoded
        .inspect_err(|e| tracing::warn!("cannot read an image: {e}"))
        .ok()
}

/// Of the kinds that Zulip shows. File names and server headers can be wrong.
pub(crate) fn format(file: &[u8]) -> Option<ImageFormat> {
    match file {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xFF, 0xD8, 0xFF, ..] => Some(ImageFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(ImageFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Some(ImageFormat::Tiff),
        [b'B', b'M', ..] => Some(ImageFormat::Bmp),
        _ => None,
    }
}

/// Fills its parent. Shows `fallback` until the picture is there.
#[derive(IntoElement)]
pub struct Picture {
    key: Key,
    fit: ObjectFit,
    radius: Pixels,
    fallback: Option<AnyElement>,
}

impl Picture {
    pub fn new(account: i64, url: impl Into<SharedString>) -> Self {
        Self {
            key: (account, url.into()),
            fit: ObjectFit::Cover,
            radius: px(0.),
            fallback: None,
        }
    }

    pub fn fit(mut self, fit: ObjectFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn round(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    pub fn fallback(mut self, fallback: impl IntoElement) -> Self {
        self.fallback = Some(fallback.into_any_element());
        self
    }
}

impl RenderOnce for Picture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::Name(self.key.1.clone());
        match load(self.key, window, cx) {
            // with an id, or moving pictures stand still
            Some(image) => img(image)
                .id(id)
                .size_full()
                .object_fit(self.fit)
                .rounded(self.radius)
                .into_any_element(),
            None => self.fallback.unwrap_or_else(|| div().into_any_element()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    /// 1 by 1 pixel.
    const BMP: &[u8] = &[
        b'B', b'M', 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1,
        0, 24, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3,
        0,
    ];

    #[gpui_kit::test]
    fn keeps_what_was_used_last(cx: &mut TestAppContext) {
        let svg = cx.update(|cx| cx.svg_renderer());
        let image = || decode(BMP.into(), svg.clone());
        let size = bytes(&image().unwrap());
        let key = |url: &'static str| (1, SharedString::from(url));
        let (view, other) = (EntityId::from(1u64), EntityId::from(2u64));

        let mut images = Images::default();
        for url in ["a", "b", "c"] {
            assert!(images.get(&key(url), view).1, "asks once");
            assert!(!images.get(&key(url), other).1);
        }
        let (views, dropped) = images.finish(key("a"), image(), 2 * size);
        assert_eq!((views.len(), dropped.len()), (2, 0));
        images.finish(key("b"), image(), 2 * size);
        images.get(&key("a"), view);
        images.get(&key("c"), view);
        let (_, dropped) = images.finish(key("c"), image(), 2 * size);
        assert_eq!(dropped.len(), 1);
        assert!(images.get(&key("a"), view).0.is_some());
        assert!(images.get(&key("b"), view).1, "was dropped, so asks again");

        // larger than all there is room for
        images.finish(key("b"), image(), size - 1);
        assert!(images.get(&key("b"), view).0.is_some());
        assert!(images.get(&key("a"), view).0.is_none());
    }

    /// Draws for real, but not on the screen.
    #[cfg(target_os = "macos")]
    #[test]
    fn moving_pictures_move() {
        use zooslick_core::content::{Block, Inline};

        /// By itself, as in reactions and the picker, and in the text of a message.
        struct Party;
        impl Render for Party {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let text = vec![Block::Paragraph(vec![Inline::CustomEmoji {
                    url: "party".into(),
                    text: ":party:".into(),
                }])];
                let (open, handler) = (
                    HashSet::new(),
                    std::rc::Rc::new(|_, _: &mut _, _: &mut _| {}),
                );
                let text = crate::content::message_content("m", &text, Some(1), &open, handler, cx);
                let alone = div().size(px(20.)).child(Picture::new(1, "party"));
                div().size_full().flex().flex_col().child(alone).child(text)
            }
        }
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(NoopTextSystem::new()),
            Arc::new(()),
            gpui_kit::platform::current_headless_renderer,
        );
        let gif = include_bytes!("../tests/fixtures/party.gif").to_vec();
        cx.update(|cx| {
            gpui_kit::init(cx);
            let image = decode(gif, cx.svg_renderer());
            let (images, key) = (cx.default_global::<Images>(), (1, "party".into()));
            images.get(&key, EntityId::from(1u64));
            images.finish(key, image, LIMIT);
        });
        let area = size(px(60.), px(60.));
        let window = cx.open_window(area, |_, cx| cx.new(|_| Party));
        let window = window.unwrap().into();
        let (mut alone, mut in_text) = (HashSet::new(), HashSet::new());
        // each of the three stays for 0.3 seconds
        for _ in 0..12 {
            cx.update_window(window, |_, window, cx| {
                window.activate_window();
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
            let image = cx.capture_screenshot(window).unwrap();
            // of the pixels, the strong ones are the picture
            for (_, y, pixel) in image.enumerate_pixels() {
                let [r, g, b, _] = pixel.0;
                if r.max(g).max(b) - r.min(g).min(b) == 255 {
                    let is_text = y >= image.height() / 3;
                    if is_text { &mut in_text } else { &mut alone }.insert([r, g, b]);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(
            (alone.len(), in_text.len()),
            (3, 3),
            "{alone:?} {in_text:?}"
        );
    }

    #[test]
    fn failures_wait_before_the_next_try() {
        let mut images = Images::default();
        let (key, view) = ((1, "a".into()), EntityId::from(1u64));
        images.get(&key, view);
        images.finish(key.clone(), None, 0);
        assert!(!images.get(&key, view).1);
        images.entries.get_mut(&key).unwrap().state =
            State::Failed(Instant::now().checked_sub(RETRY).unwrap());
        assert!(images.get(&key, view).1);
    }

    #[test]
    fn unknown_files_are_no_pictures() {
        for file in ["", "<svg/>", "<html>", "RIFF1234WAVE"] {
            assert_eq!(format(file.as_bytes()), None);
        }
        assert_eq!(format(b"RIFF1234WEBPVP8"), Some(ImageFormat::Webp));
    }
}
