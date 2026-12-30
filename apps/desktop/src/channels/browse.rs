//! All channels that the person may see.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Icon, Sizable,
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::vm::ChannelItem;

use super::create::Create;
use crate::{
    accounts::Accounts,
    core,
    dialog::{DialogEvent, Open, allowed, follow, show},
    icons::IconName,
    list_page::{nothing, request},
    switcher::{Next, Previous},
};

const ROW: Pixels = px(52.);
const HEIGHT: Pixels = px(416.);

pub(crate) struct Browse {
    account: i64,
    input: Entity<InputState>,
    rows: Vec<ChannelItem>,
    chosen: usize,
    scroll: UniformListScrollHandle,
    cannot_create: Option<String>,
    open: Open,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for Browse {}

impl Browse {
    pub fn show(account: i64, open: Open, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(account, open.clone(), window, cx));
        show(view, |_| "Channels".into(), open, window, cx);
    }

    fn new(account: i64, open: Open, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find a channel"));
        let events = cx.subscribe_in(&input, window, |this, _, event, _, cx| match event {
            InputEvent::Change => {
                this.chosen = 0;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                this.refresh(cx);
            }
            InputEvent::PressEnter { .. } => this.pick(this.chosen, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            input,
            rows: vec![],
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            cannot_create: None,
            open,
            _input: events,
            _changes: follow(account, Self::refresh, cx),
        };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let core = core(cx);
        let query = self.input.read(cx).value();
        match core.find_channels(self.account, &query) {
            Ok(rows) => self.rows = rows,
            Err(e) => Accounts::notify(&e, cx),
        }
        self.chosen = self.chosen.min(self.rows.len().saturating_sub(1));
        // one of the two kinds is enough
        let cannot = |is_private| {
            let refusal = core.cannot_create_channel(self.account, is_private);
            refusal.ok().flatten()
        };
        self.cannot_create = cannot(true).and_then(|_| cannot(false));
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

    fn pick(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(index) {
            cx.emit(DialogEvent::channel(row.id));
        }
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DialogEvent::Close);
        let (account, open) = (self.account, self.open.clone());
        window.defer(cx, move |window, cx| {
            Create::show(account, open, window, cx);
        });
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let row = &self.rows[index];
        let (account, id) = (self.account, row.id);
        let icon = match row.is_private {
            true => IconName::Lock,
            false => IconName::Hash,
        };
        let mut about = members(row.members);
        if row.is_joined {
            about = format!("Joined · {about}");
        }
        let mut label = format!("{}, {about}", row.name);
        if !row.description.is_empty() {
            about += &format!(" · {}", row.description);
        }
        if row.is_private {
            label += ", private";
        }
        let join = Button::new(("join", id))
            .small()
            .outline()
            .label("Join")
            .accessibility_label(format!("Join {}", row.name))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let core = core(cx);
                request(async move { core.join_channel(account, id).await }, cx);
            });
        h_flex()
            .id(("browse", id))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(index == self.chosen)
            .w_full()
            .h(ROW)
            .px_2()
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .when(index == self.chosen, |row| row.bg(theme.accent))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over && this.chosen != index {
                    this.chosen = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.pick(index, cx)))
            .child(Icon::new(icon).small())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::BOLD)
                            .child(row.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme.muted_foreground)
                            .child(about),
                    ),
            )
            .when(!row.is_joined, |line| {
                line.child(allowed(join, &row.cannot_join))
            })
    }
}

pub(crate) fn members(count: u32) -> String {
    match count {
        1 => "1 member".into(),
        _ => format!("{count} members"),
    }
}

impl Focusable for Browse {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Browse {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = uniform_list(
            "channels",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, _, cx| {
                range.map(|index| this.row(index, cx)).collect::<Vec<_>>()
            }),
        );
        let create = Button::new("create-channel")
            .icon(IconName::Plus)
            .label("Create a channel")
            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
        v_flex()
            .id("browse-channels")
            .test_support()
            // for the arrow keys
            .key_context("Switcher")
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.input).aria_label("Find a channel"))
                    .child(allowed(create, &self.cannot_create)),
            )
            .child(match self.rows.is_empty() {
                true => nothing("Nothing found.", cx).h(HEIGHT).into_any_element(),
                false => list.track_scroll(&self.scroll).h(HEIGHT).into_any_element(),
            })
    }
}
