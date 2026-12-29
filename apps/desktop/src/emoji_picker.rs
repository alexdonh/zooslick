//! Finds an emoji by its name.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zoolip_core::vm::{Completion, CompletionKind};

use crate::{core, image_loader::Picture};

const COLUMNS: usize = 8;
const CELL: Pixels = px(36.);

/// The name of the chosen emoji.
pub struct Picked(pub String);

pub struct EmojiPicker {
    account: i64,
    input: Entity<InputState>,
    found: Vec<Completion>,
    selected: usize,
    scroll: UniformListScrollHandle,
    _input: Subscription,
}

impl EventEmitter<Picked> for EmojiPicker {}

impl EmojiPicker {
    pub fn new(account: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        let events = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => this.search(cx),
            InputEvent::PressEnter { .. } => this.pick(this.selected, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            input,
            found: vec![],
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            _input: events,
        };
        this.search(cx);
        this
    }

    /// After the popover took the focus for itself.
    pub(crate) fn focus_later(picker: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let focus = picker.focus_handle(cx);
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        });
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value();
        self.found = core(cx)
            .find_emoji(self.account, query.trim(), u32::MAX)
            .unwrap_or_default();
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(CompletionKind::Emoji { name, .. }) = self.found.get(index).map(|c| &c.kind) {
            cx.emit(Picked(name.clone()));
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.found.len().saturating_sub(1);
        let to = match &*event.keystroke.key {
            _ if event.keystroke.modifiers.modified() => return,
            "up" => self.selected.checked_sub(COLUMNS),
            "down" => Some(self.selected + COLUMNS).filter(|to| *to <= last),
            "left" => self.selected.checked_sub(1),
            "right" => Some((self.selected + 1).min(last)),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            self.selected = to;
            self.scroll
                .scroll_to_item(to / COLUMNS, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn rows(&self, range: Range<usize>, cx: &Context<Self>) -> Vec<Div> {
        let theme = cx.theme();
        let cell = |index: usize| {
            let CompletionKind::Emoji {
                name,
                emoji,
                image_url,
            } = &self.found.get(index)?.kind
            else {
                return None;
            };
            Some(
                div()
                    .id(("emoji", index))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .aria_selected(index == self.selected)
                    .size(CELL)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(index == self.selected, |cell| cell.bg(theme.accent))
                    .hover(|style| style.bg(theme.accent))
                    .child(emoji_image(
                        self.account,
                        emoji.as_deref(),
                        image_url.as_deref(),
                        px(22.),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(index, cx))),
            )
        };
        range
            .map(|row| {
                let cells = row * COLUMNS..(row + 1) * COLUMNS;
                div().flex().children(cells.filter_map(cell))
            })
            .collect()
    }
}

/// An emoji, as large as `size`.
pub(crate) fn emoji_image(
    account: i64,
    emoji: Option<&str>,
    image_url: Option<&str>,
    size: Pixels,
) -> Div {
    let place = div().size(size).flex_none().line_height(size);
    match (emoji, image_url) {
        (Some(emoji), _) => place
            .text_size(size * 0.8)
            .text_center()
            .child(emoji.to_owned()),
        (None, Some(url)) => place.child(Picture::new(account, url.to_owned())),
        (None, None) => place,
    }
}

impl Focusable for EmojiPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.found.len().div_ceil(COLUMNS);
        let list = uniform_list(
            "emoji",
            rows,
            cx.processor(|this, range, _, cx| this.rows(range, cx)),
        );
        // shows what Enter picks
        let name = match self.found.get(self.selected).map(|c| &c.kind) {
            Some(CompletionKind::Emoji { name, .. }) => format!(":{name}:"),
            _ => "No emoji has this name.".into(),
        };
        v_flex()
            .id("emoji-picker")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Emoji")
            .capture_key_down(cx.listener(Self::key_down))
            .w(CELL * COLUMNS as f32)
            .gap_2()
            .child(Input::new(&self.input).aria_label("Search emoji"))
            .child(list.track_scroll(&self.scroll).h(CELL * 6.))
            .child(
                div()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(cx.theme().muted_foreground)
                    .child(name),
            )
    }
}
