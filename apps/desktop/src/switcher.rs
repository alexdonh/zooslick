//! Finds a channel, person or thread by a few letters of its name.

use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable, WindowExt,
        dialog::DialogId,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::vm::{SwitcherRow, TimelineTarget};

use crate::{
    accounts::Accounts,
    core,
    icons::IconName,
    key,
    sidebar::{channel_content, dm_content},
};

actions!(switcher, [Previous, Next]);

const ROW: Pixels = px(36.);
const HEIGHT: Pixels = px(360.);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        key("up", Previous, Some("Switcher > Input"), cx),
        key("down", Next, Some("Switcher > Input"), cx),
    ]);
}

/// Which places are offered.
#[derive(Clone, Copy)]
pub struct Offer {
    pub placeholder: &'static str,
    /// Goes before what is typed: `@` finds only people.
    pub prefix: &'static str,
    pub is_wanted: fn(&SwitcherRow) -> bool,
}

const EVERYTHING: Offer = Offer {
    placeholder: "Find channels (#), people (@) and threads",
    prefix: "",
    is_wanted: |_| true,
};

type Open = Box<dyn Fn(TimelineTarget, &mut Window, &mut App)>;

pub struct Switcher {
    account: i64,
    offer: Offer,
    dialog: Option<DialogId>,
    input: Entity<InputState>,
    rows: Vec<SwitcherRow>,
    chosen: usize,
    scroll: UniformListScrollHandle,
    open: Open,
    _input: Subscription,
}

impl Switcher {
    pub fn show(
        account: i64,
        title: &'static str,
        open: impl Fn(TimelineTarget, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        Self::show_only(account, title, EVERYTHING, open, window, cx);
    }

    pub fn show_only(
        account: i64,
        title: &'static str,
        offer: Offer,
        open: impl Fn(TimelineTarget, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| Self::new(account, offer, Box::new(open), window, cx));
        let (content, is_new) = (view.clone(), std::cell::Cell::new(true));
        let dialog = window.open_dialog(cx, move |dialog, window, cx| {
            if is_new.replace(false) {
                window.focus(&content.focus_handle(cx), cx);
            }
            dialog
                .title(title)
                .w(px(560.))
                .margin_top(px(80.))
                .child(content.clone())
        });
        view.update(cx, |this, _| this.dialog = Some(dialog));
    }

    fn new(
        account: i64,
        offer: Offer,
        open: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(offer.placeholder));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.find(cx),
            InputEvent::PressEnter { .. } => this.pick(this.chosen, window, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            offer,
            dialog: None,
            input,
            rows: vec![],
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            open,
            _input: events,
        };
        this.find(cx);
        this
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let query = format!("{}{}", self.offer.prefix, self.input.read(cx).value());
        match core(cx).find_places(self.account, &query) {
            Ok(rows) => self.rows = rows.into_iter().filter(self.offer.is_wanted).collect(),
            Err(e) => Accounts::notify(&e, cx),
        }
        self.chosen = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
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

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(row), Some(dialog)) = (self.rows.get(index), self.dialog) else {
            return;
        };
        let target = row.target();
        // the dialog gives the focus back first, so that the conversation can take it
        window.close_dialog_by_id(dialog, cx);
        let this = cx.entity();
        window.defer(cx, move |window, cx| {
            let open = this.update(cx, |this, _| std::mem::replace(&mut this.open, closed()));
            open(target, window, cx);
        });
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let hint = |text: String| div().flex_none().text_color(muted).child(text);
        let (label, content) = match &self.rows[index] {
            SwitcherRow::Channel(row) => {
                let note = (!row.is_joined).then_some("Not joined");
                let label = match note {
                    Some(note) => format!("Channel {}, {note}", row.name),
                    None => format!("Channel {}", row.name),
                };
                let note = note.map(|note| hint(note.into()));
                (label, channel_content(row, theme.background).children(note))
            }
            SwitcherRow::Dm(row) => (
                row.name.clone(),
                dm_content(self.account, row, theme.accent, theme.background, cx),
            ),
            SwitcherRow::Topic {
                channel_name,
                topic,
                ..
            } => (
                format!("Thread {topic} in {channel_name}"),
                h_flex()
                    .size_full()
                    .gap_2()
                    .child(Icon::new(IconName::MessageSquareText).small())
                    .child(div().flex_1().min_w_0().truncate().child(topic.clone()))
                    .child(hint(format!("#{channel_name}"))),
            ),
        };
        let is_chosen = index == self.chosen;
        h_flex()
            .id(("place", index))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(is_chosen)
            .w_full()
            .h(ROW)
            .px_2()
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
            .child(content)
    }
}

fn closed() -> Open {
    Box::new(|_, _, _| {})
}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Switcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_query = !self.input.read(cx).value().trim().is_empty();
        let list = uniform_list(
            "places",
            self.rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.map(|index| this.row(index, cx)).collect::<Vec<_>>()
            }),
        );
        v_flex()
            .id("switcher")
            .test_support()
            .key_context("Switcher")
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .gap_2()
            .child(Input::new(&self.input).aria_label("Find a conversation"))
            .child(match self.rows.is_empty() {
                true => v_flex()
                    .h(HEIGHT)
                    .items_center()
                    .justify_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(match has_query {
                        true => "Nothing found.",
                        false => "Type a name.",
                    })
                    .into_any_element(),
                false => list.track_scroll(&self.scroll).h(HEIGHT).into_any_element(),
            })
    }
}
