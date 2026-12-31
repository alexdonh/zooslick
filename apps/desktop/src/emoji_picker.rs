//! Chooses an emoji: by category, by name, or from those used most.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Selectable, Sizable, WindowExt,
        button::{Button, ButtonVariant, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::vm::{Completion, CompletionKind, EmojiCategory, EmojiSection};

use crate::{
    accounts::Accounts, add_emoji::AddEmoji, core, icons::IconName, image_loader::Picture, key,
};

const COLUMNS: usize = 9;
/// Titles are as high, because all lines of the list are.
const CELL: Pixels = px(36.);
const LINES: f32 = 7.;

pub enum PickerEvent {
    /// The name of the chosen emoji.
    Picked(String),
    /// Nothing was picked.
    Close,
}

enum Line {
    Title(EmojiCategory),
    /// Places in `emoji`.
    Cells(Range<usize>),
}

pub struct EmojiPicker {
    account: i64,
    input: Entity<InputState>,
    /// All that is shown, one after another.
    emoji: Vec<Completion>,
    lines: Vec<Line>,
    selected: usize,
    can_add: bool,
    scroll: UniformListScrollHandle,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<PickerEvent> for EmojiPicker {}

actions!(emoji_picker, [Close]);

/// Comes after the keys of the thread, or that would close instead.
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([key("escape", Close, Some("EmojiPicker > Input"), cx)]);
}

/// Calls `update` whenever there may be other emoji than before.
pub(crate) fn watch_emoji<V: 'static>(
    account: i64,
    cx: &mut Context<V>,
    update: fn(&mut V, &mut Context<V>),
) -> Task<()> {
    let Ok(changes) = core(cx).emoji_changes(account) else {
        return Task::ready(());
    };
    cx.spawn(async move |this, cx| {
        while changes.recv().await.is_ok() {
            if this.update(cx, update).is_err() {
                break;
            }
        }
    })
}

impl EmojiPicker {
    pub fn new(account: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        let events = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => {
                this.load(cx);
                this.select(0, cx);
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            InputEvent::PressEnter { .. } => this.pick(this.selected, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            input,
            emoji: vec![],
            lines: vec![],
            selected: 0,
            can_add: false,
            scroll: UniformListScrollHandle::new(),
            _input: events,
            _changes: watch_emoji(account, cx, Self::changed),
        };
        this.load(cx);
        this
    }

    /// After the popover took the focus for itself.
    pub(crate) fn focus_later(picker: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let focus = picker.focus_handle(cx);
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        });
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let core = core(cx);
        let query = self.input.read(cx).value();
        let query = query.trim();
        self.can_add = core.can_add_emoji(self.account).unwrap_or_default();
        if query.is_empty() {
            let sections = core.emoji_sections(self.account).unwrap_or_default();
            (self.emoji, self.lines) = lay_out(sections);
        } else {
            let found = core.find_emoji(self.account, query, u32::MAX);
            self.emoji = found.unwrap_or_default();
            self.lines = cells(0..self.emoji.len()).collect();
        }
        cx.notify();
    }

    /// The list is another one, but the person is still looking at the same emoji.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let before = self.name(self.selected).map(str::to_owned);
        self.load(cx);
        // nobody chose the first one, it is only where the picker starts
        if self.selected > 0 && self.name(self.selected).map(str::to_owned) != before {
            let names = 0..self.emoji.len();
            let mut same = names.filter(|&i| self.name(i) == before.as_deref());
            let last = self.emoji.len().saturating_sub(1);
            self.selected = same.next().unwrap_or(self.selected.min(last));
        }
    }

    fn name(&self, index: usize) -> Option<&str> {
        match &self.emoji.get(index)?.kind {
            CompletionKind::Emoji { name, .. } => Some(name),
            _ => None,
        }
    }

    fn pick(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(name) = self.name(index) {
            cx.emit(PickerEvent::Picked(name.to_owned()));
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.selected != index {
            self.selected = index;
            cx.notify();
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // on the buttons, the keys are theirs
        if event.keystroke.modifiers.modified() || !self.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(to) = step(&self.lines, self.selected, &event.keystroke.key) else {
            return;
        };
        cx.stop_propagation();
        self.select(to, cx);
        if let Some(line) = line_of(&self.lines, to) {
            // the title on top covers one line
            self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
            if line <= self.top() {
                let above = line.saturating_sub(1);
                self.scroll.scroll_to_item(above, ScrollStrategy::Top);
            }
        }
    }

    /// The first line in view, also if only a part of it is.
    fn top(&self) -> usize {
        let offset = -self.scroll.0.borrow().base_handle.offset().y;
        (offset / CELL).max(0.) as usize
    }

    /// The category of the first line in view. `None` in search results.
    fn category(&self) -> Option<EmojiCategory> {
        category_at(&self.lines, self.top())
    }

    /// The last categories cannot come to the top, so there the selected emoji says which it is.
    fn open_tab(&self) -> Option<EmojiCategory> {
        let last = line_of(&self.lines, self.selected)
            .filter(|line| *line >= self.top() && self.scroll.is_scrolled_to_end() == Some(true));
        match last {
            Some(line) => category_at(&self.lines, line),
            None => self.category(),
        }
    }

    fn go_to(&mut self, category: EmojiCategory, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).value().is_empty() {
            self.input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.load(cx);
        }
        let is_it = |line: &Line| matches!(line, Line::Title(title) if *title == category);
        if let Some(line) = self.lines.iter().position(is_it) {
            self.scroll.scroll_to_item_strict(line, ScrollStrategy::Top);
            if let Some(Line::Cells(cells)) = self.lines.get(line + 1) {
                self.selected = cells.start;
            }
        }
        // so that arrows and Enter go on from there
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PickerEvent::Close);
        let account = self.account;
        // once the focus is back where it goes after the dialog
        window.defer(cx, move |window, cx| AddEmoji::open(account, window, cx));
    }

    fn confirm_remove(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PickerEvent::Close);
        let (core, account) = (core(cx), self.account);
        window.defer(cx, move |window, cx| {
            window.open_alert_dialog(cx, move |dialog, _, _| {
                let (core, name) = (core.clone(), name.clone());
                dialog
                    .confirm()
                    .title(format!("Remove :{name}:?"))
                    .description("Nobody can use it any more. Old messages keep it.")
                    .ok_text("Remove")
                    .ok_variant(ButtonVariant::Danger)
                    .on_ok(move |_, _, cx| {
                        let (core, name) = (core.clone(), name.clone());
                        cx.spawn(async move |cx| {
                            if let Err(e) = core.remove_emoji(account, name).await {
                                cx.update(|cx| Accounts::notify(&e, cx));
                            }
                        })
                        .detach();
                        true
                    })
            });
        });
    }

    fn tabs(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let now = self.open_tab();
        let titles = self.lines.iter().filter_map(|line| match line {
            Line::Title(category) => Some(*category),
            Line::Cells(_) => None,
        });
        let tab = |category: EmojiCategory| {
            Button::new(ElementId::Name(format!("tab-{category:?}").into()))
                .ghost()
                .small()
                .icon(icon(category))
                .selected(now == Some(category))
                .aria_selected(now == Some(category))
                .role(Role::Tab)
                .accessibility_label(category.title())
                .tooltip(category.title())
                .on_click(cx.listener(move |this, _, window, cx| this.go_to(category, window, cx)))
        };
        h_flex()
            .id("emoji-tabs")
            .role(Role::TabList)
            .aria_label("Categories")
            .justify_between()
            .children(titles.map(tab))
    }

    fn title(&self, category: EmojiCategory, cx: &Context<Self>) -> Div {
        div()
            .h(CELL)
            .w_full()
            .flex()
            .items_center()
            .px_1()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().muted_foreground)
            .child(category.title())
    }

    fn line(&self, index: usize, cx: &Context<Self>) -> Option<Div> {
        Some(match self.lines.get(index)? {
            Line::Title(category) => self.title(*category, cx),
            Line::Cells(cells) => div()
                .flex()
                .children(cells.clone().filter_map(|index| self.cell(index, cx))),
        })
    }

    fn cell(&self, index: usize, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = cx.theme();
        let row = self.emoji.get(index)?;
        Some(
            div()
                .id(("emoji", index))
                .test_support()
                .role(Role::Button)
                .aria_label(self.name(index)?.to_owned())
                .aria_selected(index == self.selected)
                .size(CELL)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .when(index == self.selected, |cell| cell.bg(theme.accent))
                .child(completion_image(self.account, row, px(24.)))
                // the one under the mouse is the one below in large
                .on_hover(cx.listener(move |this, is_over, _, cx| {
                    if *is_over {
                        this.select(index, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.pick(index, cx))),
        )
    }

    /// The selected emoji in large, which is what Enter picks.
    fn preview(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let row = self.emoji.get(self.selected);
        let name = self.name(self.selected).map(str::to_owned);
        let can_remove = name.as_deref().is_some_and(|name| {
            let can_remove = core(cx).can_remove_emoji(self.account, name);
            can_remove.unwrap_or_default()
        });
        let label = match &name {
            Some(name) => format!(":{name}:"),
            None => "No emoji has this name.".into(),
        };
        h_flex()
            .h(px(44.))
            .gap_2()
            .children(row.map(|row| completion_image(self.account, row, px(40.))))
            .child(
                div()
                    .id("emoji-name")
                    .test_support()
                    .aria_label(label.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .child(label),
            )
            .children(name.filter(|_| can_remove).map(|name| {
                Button::new("remove-emoji")
                    .ghost()
                    .small()
                    .icon(IconName::Trash)
                    .accessibility_label("Remove this emoji")
                    .tooltip("Remove this emoji")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.confirm_remove(name.clone(), window, cx);
                    }))
            }))
            .when(self.can_add, |bar| {
                bar.child(
                    Button::new("add-emoji")
                        .small()
                        .label("Add emoji")
                        .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                )
            })
    }
}

fn cells(emoji: Range<usize>) -> impl Iterator<Item = Line> {
    let starts = emoji.clone().step_by(COLUMNS);
    starts.map(move |start| Line::Cells(start..emoji.end.min(start + COLUMNS)))
}

fn lay_out(sections: Vec<EmojiSection>) -> (Vec<Completion>, Vec<Line>) {
    let (mut emoji, mut lines) = (vec![], vec![]);
    for section in sections {
        lines.push(Line::Title(section.category));
        lines.extend(cells(emoji.len()..emoji.len() + section.emoji.len()));
        emoji.extend(section.emoji);
    }
    (emoji, lines)
}

/// `None` in search results.
fn category_at(lines: &[Line], line: usize) -> Option<EmojiCategory> {
    let lines = &lines[..lines.len().min(line + 1)];
    lines.iter().rev().find_map(|line| match line {
        Line::Title(category) => Some(*category),
        Line::Cells(_) => None,
    })
}

fn line_of(lines: &[Line], index: usize) -> Option<usize> {
    let has_it = |line: &Line| matches!(line, Line::Cells(cells) if cells.contains(&index));
    lines.iter().position(has_it)
}

/// Where an arrow key leads: up and down stay in their column as far as the line has one.
/// `None` for other keys.
fn step(lines: &[Line], from: usize, key: &str) -> Option<usize> {
    let mut rows = lines.iter().filter_map(|line| match line {
        Line::Cells(cells) => Some(cells.clone()),
        Line::Title(_) => None,
    });
    let count = rows.clone().next_back().map_or(0, |cells| cells.end);
    let row = rows.clone().find(|cells| cells.contains(&from));
    let column = row.map_or(0, |cells| from - cells.start);
    let to = match key {
        "left" => return Some(from.saturating_sub(1)),
        "right" => return Some((from + 1).min(count.saturating_sub(1))),
        "up" => rows.take_while(|cells| cells.end <= from).last(),
        "down" => rows.find(|cells| cells.start > from),
        _ => return None,
    };
    Some(to.map_or(from, |cells| (cells.start + column).min(cells.end - 1)))
}

fn icon(category: EmojiCategory) -> IconName {
    match category {
        EmojiCategory::Frequent => IconName::Clock,
        EmojiCategory::Smileys => IconName::FaceSlightlySmiling,
        EmojiCategory::People => IconName::Hand,
        EmojiCategory::Nature => IconName::Leaf,
        EmojiCategory::Food => IconName::Apple,
        EmojiCategory::Activities => IconName::Volleyball,
        EmojiCategory::Travel => IconName::Plane,
        EmojiCategory::Objects => IconName::Lightbulb,
        EmojiCategory::Symbols => IconName::Shapes,
        EmojiCategory::Flags => IconName::Flag,
        EmojiCategory::Custom => IconName::Sparkles,
    }
}

/// Of a [`CompletionKind::Emoji`], as large as `size`.
pub(crate) fn completion_image(account: i64, row: &Completion, size: Pixels) -> Div {
    match &row.kind {
        CompletionKind::Emoji {
            emoji, image_url, ..
        } => emoji_image(account, emoji.as_deref(), image_url.as_deref(), size),
        _ => div(),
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
        let list = uniform_list(
            "emoji",
            self.lines.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                let lines = range.filter_map(|index| this.line(index, cx));
                lines.collect::<Vec<_>>()
            }),
        );
        let title = self.category().map(|category| {
            let title = self.title(category, cx).absolute().top_0().left_0();
            title.bg(cx.theme().popover)
        });
        v_flex()
            .id("emoji-picker")
            .test_support()
            .role(Role::Dialog)
            .aria_label("Emoji")
            .key_context("EmojiPicker")
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(PickerEvent::Close)))
            .capture_key_down(cx.listener(Self::key_down))
            .w(CELL * COLUMNS as f32)
            .gap_2()
            .child(self.tabs(cx))
            .child(Input::new(&self.input).aria_label("Search emoji"))
            .child(
                div()
                    .relative()
                    .overflow_hidden()
                    .child(list.track_scroll(&self.scroll).h(CELL * LINES))
                    .children(title),
            )
            .child(self.preview(cx))
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn arrows_follow_the_lines() {
        let section = |category, count| EmojiSection {
            category,
            emoji: vec![
                Completion {
                    kind: CompletionKind::Channelwide,
                    insert: String::new(),
                };
                count
            ],
        };
        // 0 to 8, 9 to 10 | 11 to 19, 20
        let (emoji, lines) = lay_out(vec![
            section(EmojiCategory::Frequent, COLUMNS + 2),
            section(EmojiCategory::Smileys, COLUMNS + 1),
        ]);
        assert_eq!((emoji.len(), lines.len()), (21, 6));
        assert!(matches!(lines[3], Line::Title(EmojiCategory::Smileys)));
        assert_eq!(
            [0, 10, 11, 20].map(|i| line_of(&lines, i)),
            [1, 2, 4, 5].map(Some)
        );
        for (from, key, to) in [
            (0, "left", 0),
            (8, "right", 9),
            (10, "right", 11),
            (11, "left", 10),
            (20, "right", 20),
            (1, "down", 10),
            (8, "down", 10),
            (10, "down", 12),
            (12, "up", 10),
            (19, "up", 10),
            (19, "down", 20),
            (20, "down", 20),
            (3, "up", 3),
        ] {
            assert_eq!(step(&lines, from, key), Some(to), "{from} {key}");
        }
        assert_eq!(category_at(&lines, 2), Some(EmojiCategory::Frequent));
        assert_eq!(category_at(&lines, 99), Some(EmojiCategory::Smileys));
        assert_eq!(category_at(&[], 0), None);
        assert_eq!(step(&lines, 0, "a"), None);
        for key in ["left", "right", "up", "down"] {
            assert_eq!(step(&[], 0, key), Some(0));
        }
    }
}
