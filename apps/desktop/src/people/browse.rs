//! Everyone in the organization, and their groups.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zoolip_core::vm::{GroupRow, PersonRow};

use super::{Profile, person_label, person_line};
use crate::{
    accounts::Accounts,
    channel_tabs::tab_bar,
    channels::members,
    core,
    dialog::{DialogEvent, Open, follow, show},
    icons::IconName,
    list_page::nothing,
    switcher::{Next, Previous},
};

const ROW: Pixels = px(40.);
const HEIGHT: Pixels = px(400.);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    People,
    Groups,
    /// Those in it.
    Group(u64),
}

enum Rows {
    People(Vec<PersonRow>),
    Groups(Vec<GroupRow>),
}

pub(crate) struct People {
    account: i64,
    tab: Tab,
    input: Entity<InputState>,
    rows: Rows,
    chosen: usize,
    scroll: UniformListScrollHandle,
    open: Open,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for People {}

impl People {
    pub fn show(account: i64, group: Option<u64>, open: Open, window: &mut Window, cx: &mut App) {
        let tab = group.map_or(Tab::People, Tab::Group);
        let view = cx.new(|cx| Self::new(account, tab, open.clone(), window, cx));
        show(view, |_| "People".into(), open, window, cx);
    }

    fn new(
        account: i64,
        tab: Tab,
        open: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find by name"));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.restart(cx),
            InputEvent::PressEnter { .. } => this.pick(this.chosen, window, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            tab,
            input,
            rows: Rows::People(vec![]),
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            open,
            _input: events,
            _changes: follow(account, Self::refresh, cx),
        };
        this.refresh(cx);
        this
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.chosen = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.refresh(cx);
    }

    /// Of the open tab. `None` if the group is gone.
    fn group(&self, cx: &App) -> Option<GroupRow> {
        let Tab::Group(id) = self.tab else {
            return None;
        };
        let groups = core(cx).find_groups(self.account, "").ok()?;
        groups.into_iter().find(|group| group.id == id)
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let core = core(cx);
        let query = self.input.read(cx).value();
        let rows = match self.tab {
            Tab::People => core
                .people_beside(self.account, &[], &query)
                .map(Rows::People),
            Tab::Groups => core.find_groups(self.account, &query).map(Rows::Groups),
            Tab::Group(_) => {
                let ids = self.group(cx).map(|group| group.members);
                core.people_among(self.account, &ids.unwrap_or_default(), &query)
                    .map(Rows::People)
            }
        };
        match rows {
            Ok(rows) => self.rows = rows,
            Err(e) => Accounts::notify(&e, cx),
        }
        self.chosen = self.chosen.min(self.count().saturating_sub(1));
        cx.notify();
    }

    fn count(&self) -> usize {
        match &self.rows {
            Rows::People(rows) => rows.len(),
            Rows::Groups(rows) => rows.len(),
        }
    }

    fn choose(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.count();
        if count > 0 {
            let by = if down { 1 } else { count - 1 };
            self.chosen = (self.chosen + by) % count;
            self.scroll
                .scroll_to_item(self.chosen, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn show_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.input.focus_handle(cx).focus(window, cx);
        self.restart(cx);
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match &self.rows {
            Rows::People(rows) => {
                if let Some(row) = rows.get(index) {
                    Profile::show(self.account, row.id, self.open.clone(), window, cx);
                    cx.emit(DialogEvent::Close);
                }
            }
            Rows::Groups(rows) => {
                if let Some(id) = rows.get(index).map(|group| group.id) {
                    self.show_tab(Tab::Group(id), window, cx);
                }
            }
        }
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let is_chosen = index == self.chosen;
        let (id, label, content) = match &self.rows {
            Rows::People(rows) => {
                let row = &rows[index];
                let line = person_line(self.account, row, cx);
                (("person", row.id), person_label(row), line)
            }
            Rows::Groups(rows) => {
                let row = &rows[index];
                let count = members(row.members.len() as u32);
                let label = format!("{}, {count}", row.name);
                let about = match row.description.is_empty() {
                    true => count,
                    false => format!("{count} · {}", row.description),
                };
                let line = [
                    div().child(Icon::new(IconName::AtSign).small()),
                    div().child(row.name.clone()),
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(about),
                ];
                (("group", row.id), label, line)
            }
        };
        h_flex()
            .id(id)
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(is_chosen)
            .w_full()
            .h(ROW)
            .px_2()
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .when(is_chosen, |row| row.bg(theme.accent))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over && this.chosen != index {
                    this.chosen = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
            .children(content)
    }
}

impl Focusable for People {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for People {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show = |id, text, tab: Tab, is_open: bool| {
            crate::channel_tabs::tab(id, text, is_open, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)))
        };
        let is_people = self.tab == Tab::People;
        let tabs = tab_bar(cx)
            .px_0()
            .child(show("tab-people", "People", Tab::People, is_people))
            .child(show("tab-groups", "Groups", Tab::Groups, !is_people));
        let group = self.group(cx).map(|group| {
            h_flex()
                .gap_2()
                .child(
                    Button::new("all-groups")
                        .ghost()
                        .small()
                        .icon(IconName::ArrowLeft)
                        .accessibility_label("All groups")
                        .tooltip("All groups")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_tab(Tab::Groups, window, cx);
                        })),
                )
                .child(div().font_weight(FontWeight::BOLD).child(group.name))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(cx.theme().muted_foreground)
                        .child(group.description),
                )
        });
        let list = uniform_list(
            "people",
            self.count(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|index| this.row(index, cx)).collect::<Vec<_>>()
            }),
        );
        v_flex()
            .id("people-view")
            .test_support()
            // for the arrow keys
            .key_context("Switcher")
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .h(HEIGHT)
            .gap_2()
            .child(tabs)
            .children(group)
            .child(
                Input::new(&self.input)
                    .id("find-people")
                    .aria_label("Find by name"),
            )
            .child(
                div().flex_1().min_h_0().child(match self.count() {
                    0 => nothing("Nothing found.", cx).into_any_element(),
                    _ => list
                        .track_scroll(&self.scroll)
                        .size_full()
                        .into_any_element(),
                }),
            )
    }
}
