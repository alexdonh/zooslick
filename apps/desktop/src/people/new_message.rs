//! Whom to write to: one person or several.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::vm::{PersonRow, TimelineStart};

use super::{person_label, person_line};
use crate::{
    accounts::Accounts,
    core,
    dialog::{DialogEvent, Open, follow, show},
    icons::IconName,
    list_page::nothing,
    switcher::{Next, Previous},
};

const ROW: Pixels = px(40.);
const HEIGHT: Pixels = px(320.);

pub(crate) struct NewMessage {
    account: i64,
    input: Entity<InputState>,
    /// In the order they were chosen.
    to: Vec<PersonRow>,
    /// Those who can be added.
    rows: Vec<PersonRow>,
    chosen: usize,
    scroll: UniformListScrollHandle,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for NewMessage {}

impl NewMessage {
    pub fn show(account: i64, open: Open, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(account, window, cx));
        show(view, |_| "New message".into(), open, window, cx);
    }

    fn new(account: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Add people"));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.chosen = 0;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                this.refresh(cx);
            }
            // first those who are typed, then the message
            InputEvent::PressEnter { .. } => match this.input.read(cx).value().trim().is_empty() {
                true if !this.to.is_empty() => this.start(cx),
                _ => this.add(this.chosen, window, cx),
            },
            _ => {}
        });
        let mut this = Self {
            account,
            input,
            to: vec![],
            rows: vec![],
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            _input: events,
            _changes: follow(account, Self::refresh, cx),
        };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.to.iter().map(|row| row.id).collect();
        let query = self.input.read(cx).value();
        match core(cx).people_beside(self.account, &ids, &query) {
            Ok(rows) => self.rows = rows,
            Err(e) => Accounts::notify(&e, cx),
        }
        self.chosen = self.chosen.min(self.rows.len().saturating_sub(1));
        cx.notify();
    }

    fn choose(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.rows.len();
        if count > 0 {
            let by = if down { 1 } else { count - 1 };
            self.chosen = (self.chosen + by) % count;
            self.scroll
                .scroll_to_item(self.chosen, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn add(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        self.to.push(row.clone());
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.input.focus_handle(cx).focus(window, cx);
        self.chosen = 0;
        self.refresh(cx);
    }

    fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        self.to.retain(|row| row.id != id);
        self.refresh(cx);
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let ids = self.to.iter().map(|row| row.id).collect();
        match core(cx).dm_with(self.account, ids) {
            Ok(target) => cx.emit(DialogEvent::Go(target, TimelineStart::FirstUnread)),
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let row = &self.rows[index];
        h_flex()
            .id(("person", row.id))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(person_label(row))
            .aria_selected(index == self.chosen)
            .w_full()
            .h(ROW)
            .px_2()
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .when(index == self.chosen, |row| row.bg(cx.theme().accent))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over && this.chosen != index {
                    this.chosen = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.add(index, window, cx)))
            .children(person_line(self.account, row, cx))
    }
}

impl Focusable for NewMessage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for NewMessage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.to.iter().map(|row| {
            let id = row.id;
            Button::new(("chosen", id))
                .small()
                .accessibility_label(format!("Take {} out", row.name))
                .child(row.name.clone())
                .child(Icon::new(IconName::Close).xsmall())
                .on_click(cx.listener(move |this, _, _, cx| this.remove(id, cx)))
        });
        let chosen: Vec<_> = chosen.collect();
        let list = uniform_list(
            "people",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|index| this.row(index, cx)).collect::<Vec<_>>()
            }),
        );
        v_flex()
            .id("new-message-view")
            .test_support()
            // for the arrow keys
            .key_context("Switcher")
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .gap_2()
            .when(!chosen.is_empty(), |view| {
                view.child(h_flex().gap_1().flex_wrap().children(chosen))
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Input::new(&self.input)
                            .id("find-people")
                            .aria_label("Add people"),
                    )
                    .child(
                        Button::new("start-message")
                            .primary()
                            .label("Go")
                            .disabled(self.to.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                    ),
            )
            .child(match self.rows.is_empty() {
                true => nothing("Nobody found.", cx).h(HEIGHT).into_any_element(),
                false => list.track_scroll(&self.scroll).h(HEIGHT).into_any_element(),
            })
    }
}
