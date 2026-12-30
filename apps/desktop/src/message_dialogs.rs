//! Asks for what is needed to forward, move or report a message, or for a day to go to.

use std::rc::Rc;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IndexPath, Sizable,
        button::{Button, ButtonVariants},
        date_picker::{DatePicker, DatePickerState},
        h_flex,
        input::{InputEvent, InputState, Textarea, TextareaState},
        radio::{Radio, RadioGroup},
        select::{Select, SelectEvent, SelectState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{
    Result,
    vm::{MoveOptions, MoveScope, ReportOption, TimelineStart, TimelineTarget, local_timestamp},
};

use crate::{
    accounts::Accounts,
    channels::field,
    core,
    dialog::{DialogEvent, Open, show},
    switcher::Switcher,
    timeline::TimelineView,
};

/// How many names of threads to propose.
const PROPOSALS: usize = 6;

fn title(text: &'static str, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .child(text)
}

fn nowhere() -> Open {
    Rc::new(|_, _, _: &mut Window, _: &mut App| {})
}

/// Closes the dialog with `done` if it works, else says why not.
fn run<V: EventEmitter<DialogEvent>>(
    work: impl Future<Output = Result<()>> + 'static,
    done: DialogEvent,
    is_busy: fn(&mut V) -> &mut bool,
    this: &mut V,
    cx: &mut Context<V>,
) {
    *is_busy(this) = true;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let result = work.await;
        let _ = this.update(cx, |this, cx| {
            *is_busy(this) = false;
            match result {
                Ok(()) => cx.emit(done),
                Err(e) => Accounts::notify(&e, cx),
            }
            cx.notify();
        });
    })
    .detach();
}

pub(crate) struct Forward {
    account: i64,
    message_id: u64,
    selection: Option<String>,
    /// What is forwarded, to recognize it.
    preview: String,
    to: TimelineTarget,
    comment: Entity<TextareaState>,
    is_busy: bool,
    _comment: Subscription,
}

impl EventEmitter<DialogEvent> for Forward {}

impl Forward {
    /// Asks first where to.
    pub fn show(
        account: i64,
        message_id: u64,
        selection: Option<String>,
        preview: String,
        open: Open,
        window: &mut Window,
        cx: &mut App,
    ) {
        let choose = move |to: TimelineTarget, window: &mut Window, cx: &mut App| {
            let place = match core(cx).title(account, &to) {
                Ok(place) => place,
                Err(e) => return Accounts::notify(&e, cx),
            };
            let name = match (place.is_direct, place.topic) {
                (true, _) => place.name,
                (false, None) => format!("#{}", place.name),
                (false, Some(topic)) => format!("{topic} in #{}", place.name),
            };
            let name = SharedString::from(format!("Forward to {name}"));
            let view = cx.new(|cx| {
                let comment = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(2, 8)
                        .submit_on_enter(true)
                        .placeholder("Add a comment, if you like")
                });
                Self {
                    account,
                    message_id,
                    selection: selection.clone(),
                    preview: preview.clone(),
                    to,
                    _comment: cx.subscribe(&comment, |this: &mut Self, _, event, cx| {
                        if let InputEvent::PressEnter { shift: false, .. } = event {
                            this.send(cx);
                        }
                    }),
                    comment,
                    is_busy: false,
                }
            });
            show(view, move |_| name.clone(), open.clone(), window, cx);
        };
        Switcher::show(account, "Forward to", choose, window, cx);
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let (core, account, id) = (core(cx), self.account, self.message_id);
        let (selection, to) = (self.selection.clone(), self.to.clone());
        let comment = self.comment.read(cx).value();
        let done = DialogEvent::Go(to.clone(), TimelineStart::Newest);
        let work = async move { core.forward(account, id, selection, &comment, to).await };
        run(work, done, |this| &mut this.is_busy, self, cx);
    }
}

impl Focusable for Forward {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.comment.focus_handle(cx)
    }
}

impl Render for Forward {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .id("forward")
            .test_support()
            .gap_4()
            .child(Textarea::new(&self.comment).aria_label("Comment"))
            .child(
                div()
                    .pl_3()
                    .border_l_4()
                    .border_color(theme.border)
                    .text_color(theme.muted_foreground)
                    .line_clamp(4)
                    .child(self.preview.clone()),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("send-forward")
                        .primary()
                        .label("Forward")
                        .loading(self.is_busy)
                        .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                ),
            )
    }
}

pub(crate) struct Move {
    account: i64,
    message_id: u64,
    options: MoveOptions,
    channel: Entity<SelectState<Vec<SharedString>>>,
    channel_id: u64,
    topic: Entity<InputState>,
    /// The threads of the chosen channel.
    names: Vec<String>,
    scope: MoveScope,
    is_busy: bool,
    _inputs: [Subscription; 2],
}

impl EventEmitter<DialogEvent> for Move {}

const SCOPES: [(MoveScope, &str, &str); 3] = [
    (MoveScope::Message, "move-one", "Only this message"),
    (
        MoveScope::Later,
        "move-later",
        "This message and all after it in the thread",
    ),
    (MoveScope::Thread, "move-all", "The whole thread"),
];

impl Move {
    pub fn show(
        account: i64,
        message_id: u64,
        options: MoveOptions,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| {
            let channels = options.channels.iter();
            let names: Vec<SharedString> = channels.map(|(_, name)| name.clone().into()).collect();
            let mut here = options.channels.iter();
            let here = here.position(|(id, _)| *id == options.channel_id);
            let channel = cx.new(|cx| {
                SelectState::new(names, here.map(IndexPath::new), window, cx).searchable(true)
            });
            let topic = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Empty: the main messages of the channel")
                    .default_value(options.topic.clone())
            });
            let mut this = Self {
                account,
                message_id,
                _inputs: [
                    cx.subscribe(&channel, |this: &mut Self, _, event, cx| {
                        let SelectEvent::Confirm(name) = event;
                        let mut channels = this.options.channels.iter();
                        let chosen = channels.find(|(_, known)| Some(&**known) == name.as_deref());
                        if let Some((id, _)) = chosen {
                            this.channel_id = *id;
                            this.load_names(cx);
                        }
                    }),
                    cx.subscribe(&topic, |this, _, event, cx| match event {
                        InputEvent::Change => cx.notify(),
                        InputEvent::PressEnter { .. } => this.save(cx),
                        _ => {}
                    }),
                ],
                channel,
                channel_id: options.channel_id,
                topic,
                names: vec![],
                scope: MoveScope::Message,
                is_busy: false,
                options,
            };
            this.load_names(cx);
            this
        });
        show(view, |_| "Move to".into(), nowhere(), window, cx);
    }

    fn load_names(&mut self, cx: &mut Context<Self>) {
        self.names.clear();
        cx.notify();
        let (core, account, channel) = (core(cx), self.account, self.channel_id);
        cx.spawn(async move |this, cx| {
            // they are only proposals
            let names = core.thread_names(account, channel).await;
            let _ = this.update(cx, |this, cx| {
                if this.channel_id == channel {
                    this.names = names.unwrap_or_default();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether it goes anywhere.
    fn has_changed(&self, cx: &App) -> bool {
        self.channel_id != self.options.channel_id
            || self.topic.read(cx).value().trim() != self.options.topic
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_busy || !self.has_changed(cx) {
            return;
        }
        let (core, account, id) = (core(cx), self.account, self.message_id);
        let (channel, scope) = (self.channel_id, self.scope);
        let topic = self.topic.read(cx).value().to_string();
        let work = async move { core.move_message(account, id, channel, topic, scope).await };
        let done = DialogEvent::Close;
        run(work, done, |this| &mut this.is_busy, self, cx);
    }

    fn proposals(&self, cx: &Context<Self>) -> Div {
        let typed = self.topic.read(cx).value().trim().to_lowercase();
        let names = self.names.iter().enumerate().filter(|(_, name)| {
            let name = name.to_lowercase();
            name.contains(&typed) && name != typed
        });
        let buttons = names.take(PROPOSALS).map(|(i, name)| {
            let chosen = name.clone();
            Button::new(("thread-name", i))
                .outline()
                .small()
                .label(name.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let chosen = chosen.clone();
                    this.topic
                        .update(cx, |topic, cx| topic.set_value(chosen, window, cx));
                    cx.notify();
                }))
        });
        h_flex().flex_wrap().gap_1().children(buttons)
    }
}

impl Focusable for Move {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.topic.focus_handle(cx)
    }
}

impl Render for Move {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scopes = SCOPES.map(|(_, id, label)| Radio::new(id).label(label));
        let chosen = SCOPES.iter().position(|(scope, ..)| *scope == self.scope);
        v_flex()
            .id("move")
            .test_support()
            .gap_4()
            .child(
                v_flex().gap_1().child(title("Channel", cx)).child(
                    Select::new(&self.channel)
                        .id("move-channel")
                        .accessibility_label("Channel")
                        .disabled(self.options.channels.len() < 2),
                ),
            )
            .child(field("move-topic", "Thread", &self.topic))
            .child(self.proposals(cx))
            // the main messages do not move all at once
            .when(!self.options.topic.is_empty(), |form| {
                form.child(
                    RadioGroup::vertical("move-scope")
                        .children(scopes)
                        .selected_index(chosen)
                        .on_change(cx.listener(|this, index: &usize, _, cx| {
                            this.scope = SCOPES[*index].0;
                            cx.notify();
                        })),
                )
            })
            .child(
                h_flex().justify_end().child(
                    Button::new("save-move")
                        .primary()
                        .label("Move")
                        .loading(self.is_busy)
                        .disabled(self.is_busy || !self.has_changed(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                ),
            )
    }
}

pub(crate) struct Report {
    account: i64,
    message_id: u64,
    options: Vec<ReportOption>,
    chosen: Option<usize>,
    text: Entity<TextareaState>,
    is_busy: bool,
    focus: FocusHandle,
    _text: Subscription,
}

impl EventEmitter<DialogEvent> for Report {}

impl Report {
    pub fn show(account: i64, message_id: u64, window: &mut Window, cx: &mut App) {
        let options = match core(cx).report_options(account) {
            Ok(options) => options,
            Err(e) => return Accounts::notify(&e, cx),
        };
        let view = cx.new(|cx| {
            let text = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(3, 8)
                    .placeholder("What should the moderators know?")
            });
            Self {
                account,
                message_id,
                options,
                chosen: None,
                _text: cx.subscribe(&text, |_: &mut Self, _, _: &InputEvent, cx| cx.notify()),
                text,
                is_busy: false,
                focus: cx.focus_handle(),
            }
        });
        show(
            view,
            |_| "Report this message".into(),
            nowhere(),
            window,
            cx,
        );
    }

    /// The key of the reason, once everything is there.
    fn reason(&self, cx: &App) -> Option<&str> {
        let reason = self.options.get(self.chosen?)?;
        let has_text = !self.text.read(cx).value().trim().is_empty();
        (has_text || !reason.needs_text).then_some(&reason.key)
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let Some(reason) = self.reason(cx).map(str::to_owned) else {
            return;
        };
        let (core, account, id) = (core(cx), self.account, self.message_id);
        let text = self.text.read(cx).value().to_string();
        let work = async move { core.report_message(account, id, reason, text).await };
        let done = DialogEvent::Close;
        run(work, done, |this| &mut this.is_busy, self, cx);
    }
}

impl Focusable for Report {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Report {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reasons = self.options.iter().map(|option| {
            let id = SharedString::from(format!("reason-{}", option.key));
            Radio::new(ElementId::Name(id)).label(option.name.clone())
        });
        let needs_text = self.chosen.is_some_and(|i| self.options[i].needs_text);
        v_flex()
            .id("report")
            .test_support()
            .track_focus(&self.focus)
            .gap_4()
            .child("The moderators of this organization see your report and the message.")
            .child(
                RadioGroup::vertical("reasons")
                    .children(reasons)
                    .selected_index(self.chosen)
                    .on_change(cx.listener(|this, index: &usize, _, cx| {
                        this.chosen = Some(*index);
                        cx.notify();
                    })),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(title(
                        match needs_text {
                            true => "Explain why (needed)",
                            false => "Explain why",
                        },
                        cx,
                    ))
                    .child(Textarea::new(&self.text).aria_label("Explain why")),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("send-report")
                        .primary()
                        .label("Report")
                        .loading(self.is_busy)
                        .disabled(self.is_busy || self.reason(cx).is_none())
                        .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
                ),
            )
    }
}

/// A day of a conversation to go to.
pub(crate) struct ChooseDay {
    timeline: Entity<TimelineView>,
    day: Entity<DatePickerState>,
    _day: Subscription,
}

impl EventEmitter<DialogEvent> for ChooseDay {}

impl ChooseDay {
    pub fn show(timeline: Entity<TimelineView>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let day = cx.new(|cx| DatePickerState::new(window, cx).date_format("%A, %B %-d, %Y"));
            Self {
                timeline,
                _day: cx.observe(&day, |_, _, cx| cx.notify()),
                day,
            }
        });
        show(view, |_| "Jump to a day".into(), nowhere(), window, cx);
    }

    fn chosen(&self, cx: &App) -> Option<i64> {
        let day = self.day.read(cx).date_time().start()?;
        let part = |part: i8| part.unsigned_abs().into();
        local_timestamp(day.year().into(), part(day.month()), part(day.day()), 0, 0)
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        if let Some(time) = self.chosen(cx) {
            self.timeline
                .update(cx, |timeline, cx| timeline.jump_to(Some(time), cx));
            cx.emit(DialogEvent::Close);
        }
    }
}

impl Focusable for ChooseDay {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.day.focus_handle(cx)
    }
}

impl Render for ChooseDay {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("choose-day")
            .test_support()
            .gap_4()
            .child(
                DatePicker::new(&self.day)
                    .placeholder("Day")
                    .accessibility_label("Day"),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("go-to-day")
                        .primary()
                        .label("Go")
                        .disabled(self.chosen(cx).is_none())
                        .on_click(cx.listener(|this, _, _, cx| this.go(cx))),
                ),
            )
    }
}
