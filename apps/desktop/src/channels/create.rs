//! Makes a channel, with the person in it.

use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};

use crate::{
    accounts::Accounts,
    core,
    dialog::{DialogEvent, Open, show},
};

pub(super) struct Create {
    account: i64,
    name: Entity<InputState>,
    description: Entity<InputState>,
    is_private: bool,
    is_busy: bool,
    _inputs: [Subscription; 2],
}

impl EventEmitter<DialogEvent> for Create {}

impl Create {
    pub fn show(account: i64, open: Open, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(account, window, cx));
        show(view, |_| "Create a channel".into(), open, window, cx);
    }

    fn new(account: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |placeholder: &'static str| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            let events = cx.subscribe_in(&field, window, |this, _, event, _, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.create(cx),
                _ => {}
            });
            (field, events)
        };
        let (name, on_name) = field("For example: marketing");
        let (description, on_description) = field("What is it about?");
        let cannot = |is_private| {
            let refusal = core(cx).cannot_create_channel(account, is_private);
            refusal.is_ok_and(|refusal| refusal.is_some())
        };
        Self {
            account,
            name,
            description,
            is_private: cannot(false) && !cannot(true),
            is_busy: false,
            _inputs: [on_name, on_description],
        }
    }

    /// What is in the way, but not that the name is still missing.
    fn problem(&self, cx: &App) -> Option<String> {
        let (core, name) = (core(cx), self.name.read(cx).value());
        let refusal = core.cannot_create_channel(self.account, self.is_private);
        if let Some(why) = refusal.ok().flatten() {
            return Some(why);
        }
        if name.trim().is_empty() {
            return None;
        }
        let name = core.check_channel_name(self.account, None, &name);
        name.err().map(|e| e.message())
    }

    fn can_create(&self, cx: &App) -> bool {
        let has_name = !self.name.read(cx).value().trim().is_empty();
        has_name && !self.is_busy && self.problem(cx).is_none()
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        if !self.can_create(cx) {
            return;
        }
        self.is_busy = true;
        cx.notify();
        let (core, account, is_private) = (core(cx), self.account, self.is_private);
        let [name, description] = [&self.name, &self.description].map(|f| f.read(cx).value());
        cx.spawn(async move |this, cx| {
            let made = core.create_channel(account, &name, &description, is_private);
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.is_busy = false;
                match made {
                    Ok(id) => cx.emit(DialogEvent::channel(id)),
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

pub(crate) fn field(
    id: &'static str,
    label: &'static str,
    state: &Entity<InputState>,
) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child(label),
        )
        .child(Input::new(state).id(id).aria_label(label))
}

pub(crate) fn problem_line(problem: Option<String>, cx: &App) -> impl IntoElement {
    let text = problem.unwrap_or_default();
    // always there, so that nothing moves
    div()
        .id("problem")
        .test_support()
        .role(Role::Alert)
        .aria_label(text.clone())
        .h(px(20.))
        .text_size(px(13.))
        .text_color(cx.theme().danger)
        .child(text)
}

impl Focusable for Create {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
    }
}

impl Render for Create {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("new-channel")
            .test_support()
            .gap_4()
            .child(field("channel-name", "Name", &self.name))
            .child(field(
                "channel-description",
                "Description",
                &self.description,
            ))
            .child(
                Checkbox::new("private")
                    .label("Private: only people who are added can find and read it")
                    .checked(self.is_private)
                    .on_click(cx.listener(|this, is_private: &bool, _, cx| {
                        this.is_private = *is_private;
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(problem_line(self.problem(cx), cx)),
                    )
                    .child(
                        Button::new("create")
                            .primary()
                            .label("Create")
                            .loading(self.is_busy)
                            .disabled(!self.can_create(cx))
                            .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                    ),
            )
    }
}
