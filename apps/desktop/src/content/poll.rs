//! A poll in a timeline, with everything that a person can do to it.

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Escape, Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::vm::{Poll, PollOption, Row};

use crate::{icons::IconName, timeline::TimelineView};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PollChange {
    Question,
    NewOption,
}

/// The text field in a poll. There is one at a time.
pub(crate) struct PollInput {
    message_id: u64,
    change: PollChange,
    input: Entity<InputState>,
    _events: Subscription,
}

impl TimelineView {
    pub(crate) fn poll(&self, id: u64, poll: &Poll, cx: &Context<Self>) -> Div {
        let input = self.poll_input.as_ref().filter(|i| i.message_id == id);
        let is_open = |change| input.is_some_and(|input| input.change == change);
        let button = |name: &str, label: &'static str, change| {
            Button::new(ElementId::Name(format!("{name}-{id}").into()))
                .ghost()
                .small()
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change_poll(id, change, window, cx);
                }))
        };
        let question = match &*poll.question {
            "" => "Poll without a question",
            question => question,
        };
        let head = h_flex()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::BOLD)
                    .child(question.to_owned()),
            )
            .when(poll.is_ours, |head| {
                head.child(button("edit-question", "Edit", PollChange::Question))
            });
        let options = poll.options.iter().enumerate();
        let options = options.map(|(index, option)| self.poll_option(id, index, option, cx));
        v_flex()
            .max_w(px(560.))
            .gap_1()
            .child(match is_open(PollChange::Question) {
                true => self.poll_field(poll, cx),
                false => head,
            })
            .children(options)
            .child(match is_open(PollChange::NewOption) {
                true => self.poll_field(poll, cx),
                false => {
                    h_flex().child(button("add-option", "Add an option", PollChange::NewOption))
                }
            })
    }

    fn poll_option(
        &self,
        id: u64,
        index: usize,
        option: &PollOption,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (count, voters) = (option.voters.len(), option.voters.join(", "));
        let (border, background) = match option.mine {
            true => (theme.link, theme.link.opacity(0.12)),
            false => (theme.border, transparent_black()),
        };
        let (hover, ring) = (theme.muted_foreground, theme.ring);
        let chosen = option.clone();
        h_flex()
            .id(ElementId::Name(format!("vote-{id}-{index}").into()))
            .test_support()
            .role(Role::CheckBox)
            .aria_label(format!("{}, {count}", option.text))
            .aria_toggled(match option.mine {
                true => Toggled::True,
                false => Toggled::False,
            })
            .tab_index(0)
            .min_h(px(34.))
            .px_3()
            .py_1()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(border)
            .bg(background)
            .cursor_pointer()
            .hover(move |style| style.border_color(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(div().size(px(16.)).flex_none().when(option.mine, |mark| {
                mark.child(Icon::new(IconName::Check).small())
            }))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(option.text.clone())
                    .when(count > 0, |text| {
                        text.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(theme.muted_foreground)
                                .child(voters),
                        )
                    }),
            )
            .child(div().font_weight(FontWeight::BOLD).child(count.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| {
                let option = chosen.clone();
                this.perform(
                    async move |core, account| core.vote(account, id, option).await,
                    cx,
                );
            }))
    }

    fn poll_field(&self, poll: &Poll, cx: &Context<Self>) -> Div {
        let Some(PollInput { change, input, .. }) = &self.poll_input else {
            return div();
        };
        let text = input.read(cx).value();
        let (label, is_allowed) = match change {
            PollChange::Question => ("Question", !text.trim().is_empty()),
            PollChange::NewOption => ("New option", poll.accepts(&text)),
        };
        h_flex()
            .gap_2()
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.close_poll(window, cx)))
            .child(Input::new(input).id("poll-input").small().aria_label(label))
            .child(
                Button::new("save-poll")
                    .primary()
                    .small()
                    .label("Save")
                    .disabled(!is_allowed)
                    .on_click(cx.listener(|this, _, window, cx| this.save_poll(window, cx))),
            )
            .child(
                Button::new("cancel-poll")
                    .small()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.close_poll(window, cx))),
            )
    }

    fn poll_of(&self, message_id: u64) -> Option<&Poll> {
        self.rows.iter().find_map(|row| match row {
            Row::Message(row) if row.id == message_id => row.poll.as_ref(),
            _ => None,
        })
    }

    fn change_poll(
        &mut self,
        message_id: u64,
        change: PollChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = match change {
            PollChange::Question => self.poll_of(message_id).map(|poll| poll.question.clone()),
            PollChange::NewOption => None,
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Write here")
                .default_value(question.unwrap_or_default())
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.save_poll(window, cx),
            _ => {}
        });
        input.focus_handle(cx).focus(window, cx);
        self.poll_input = Some(PollInput {
            message_id,
            change,
            input,
            _events: events,
        });
        cx.notify();
    }

    fn close_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.poll_input = None;
        self.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn save_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.poll_input else {
            return;
        };
        let (id, text) = (input.message_id, input.input.read(cx).value());
        let Some(poll) = self.poll_of(id).cloned() else {
            return self.close_poll(window, cx);
        };
        match input.change {
            PollChange::Question if !text.trim().is_empty() => self.perform(
                async move |core, account| core.change_poll_question(account, id, &text).await,
                cx,
            ),
            PollChange::NewOption if poll.accepts(&text) => self.perform(
                async move |core, account| core.add_poll_option(account, id, &poll, &text).await,
                cx,
            ),
            _ => return,
        }
        self.close_poll(window, cx);
    }
}
