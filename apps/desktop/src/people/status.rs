//! What we show next to our own name.

use std::rc::Rc;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        popover::Popover,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{
    Error,
    vm::{CompletionKind, MAX_STATUS, STATUS_CHOICES},
};

use crate::{
    accounts::Accounts,
    channels::problem_line,
    core,
    dialog::{DialogEvent, show},
    emoji_picker::{EmojiPicker, PickerEvent, completion_image},
    icons::IconName,
};

pub(crate) struct SetStatus {
    account: i64,
    text: Entity<InputState>,
    /// Its name.
    emoji: Option<String>,
    picker: Option<(Entity<EmojiPicker>, Subscription)>,
    is_busy: bool,
    _text: Subscription,
}

impl EventEmitter<DialogEvent> for SetStatus {}

impl SetStatus {
    pub fn show(account: i64, window: &mut Window, cx: &mut App) {
        let me = match core(cx).me(account) {
            Ok(me) => me,
            Err(e) => return Accounts::notify(&e, cx),
        };
        let view = cx.new(|cx| {
            let text = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("What is going on?")
                    .default_value(me.status_text.unwrap_or_default())
            });
            Self {
                account,
                _text: cx.subscribe(&text, |this: &mut Self, _, event, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.save(cx),
                    _ => {}
                }),
                text,
                emoji: me.status_emoji.map(|emoji| emoji.name),
                picker: None,
                is_busy: false,
            }
        });
        // it leads nowhere
        let open = Rc::new(|_, _, _: &mut Window, _: &mut App| {});
        show(view, |_| "Set a status".into(), open, window, cx);
    }

    fn show_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| EmojiPicker::new(self.account, window, cx));
        let picked = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            if let PickerEvent::Picked(name) = event {
                this.emoji = Some(name.clone());
            }
            this.picker = None;
            this.text.focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        EmojiPicker::focus_later(&view, window, cx);
        self.picker = Some((view, picked));
        cx.notify();
    }

    fn problem(&self, cx: &App) -> Option<String> {
        let count = self.text.read(cx).value().trim().chars().count();
        (count > MAX_STATUS).then(|| Error::TooLong(MAX_STATUS).message())
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_busy || self.problem(cx).is_some() {
            return;
        }
        let (core, account) = (core(cx), self.account);
        let (text, emoji) = (self.text.read(cx).value(), self.emoji.clone());
        self.is_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let saved = core.set_status(account, &text, emoji).await;
            let _ = this.update(cx, |this, cx| {
                this.is_busy = false;
                match saved {
                    Ok(()) => cx.emit(DialogEvent::Close),
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn set(
        &mut self,
        text: &'static str,
        emoji: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.emoji = emoji.map(str::to_owned);
        cx.notify();
    }

    /// `None` for one that is not there any more.
    fn image(&self, name: &str, cx: &App) -> Option<Div> {
        let found = core(cx).find_emoji(self.account, name, 10).ok()?;
        let is_it = |kind: &CompletionKind| matches!(kind, CompletionKind::Emoji { name: n, .. } if n == name);
        let found = found.iter().find(|found| is_it(&found.kind))?;
        Some(completion_image(self.account, found, px(18.)))
    }

    fn emoji_button(&self, cx: &Context<Self>) -> Popover {
        let image = self.emoji.as_ref().and_then(|name| self.image(name, cx));
        let label = match &self.emoji {
            Some(name) => format!("Emoji: {name}"),
            None => "Choose an emoji".into(),
        };
        let trigger = Button::new("status-emoji")
            .accessibility_label(label.clone())
            .tooltip(label);
        let trigger = match image {
            Some(image) => trigger.child(image),
            None => trigger.icon(IconName::FaceSlightlySmilingPlus),
        };
        let view = self.picker.as_ref().map(|(view, _)| view.clone());
        let popover = Popover::new("status-picker")
            .anchor(Anchor::TopLeft)
            .open(view.is_some())
            .on_open_change(cx.listener(|this, open, window, cx| match open {
                true => this.show_picker(window, cx),
                false => {
                    this.picker = None;
                    cx.notify();
                }
            }))
            .trigger(trigger);
        match view {
            Some(view) => popover.content(move |_, _, _| view.clone()),
            None => popover,
        }
    }
}

impl Focusable for SetStatus {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

impl Render for SetStatus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = cx.theme().muted;
        let choices = STATUS_CHOICES.iter().map(|(text, emoji)| {
            h_flex()
                .id(ElementId::Name(format!("status-{emoji}").into()))
                .test_support()
                .role(Role::Button)
                .aria_label(*text)
                .tab_index(0)
                .h(px(32.))
                .px_2()
                .gap_2()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| style.bg(hover))
                .children(self.image(emoji, cx))
                .child(*text)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set(text, Some(emoji), window, cx);
                }))
        });
        let choices: Vec<_> = choices.collect();
        let problem = self.problem(cx);
        let is_empty = self.text.read(cx).value().is_empty() && self.emoji.is_none();
        v_flex()
            .id("status-form")
            .test_support()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(self.emoji_button(cx))
                    .child(
                        Input::new(&self.text)
                            .id("status-text")
                            .aria_label("Status"),
                    )
                    .child(
                        Button::new("clear-status")
                            .ghost()
                            .small()
                            .label("Clear")
                            .disabled(is_empty)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set("", None, window, cx);
                            })),
                    ),
            )
            .child(v_flex().children(choices))
            .child(
                h_flex()
                    .child(div().flex_1().child(problem_line(problem.clone(), cx)))
                    .child(
                        Button::new("save-status")
                            .primary()
                            .label("Save")
                            .loading(self.is_busy)
                            .disabled(self.is_busy || problem.is_some())
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
    }
}
