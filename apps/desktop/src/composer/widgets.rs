//! Dialogs that build `/poll` and `/todo` messages.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    component::{
        Disableable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogId,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::vm::{format_poll, format_todo};

use crate::icons::IconName;

type Send = Rc<dyn Fn(String, &mut Window, &mut App)>;

pub(crate) struct PollDialog {
    dialog: Option<DialogId>,
    question: Entity<InputState>,
    options: Vec<Entity<InputState>>,
    send: Send,
    _subs: Vec<Subscription>,
}

impl PollDialog {
    pub fn show(
        send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let send: Send = Rc::new(send);
        let view = cx.new(|cx| {
            let question =
                cx.new(|cx| InputState::new(window, cx).placeholder("What would you like to ask?"));
            let mut this = Self {
                dialog: None,
                question: question.clone(),
                options: vec![],
                send,
                _subs: vec![],
            };
            this.watch(&question, window, cx);
            this.add_option(false, window, cx);
            this.add_option(false, window, cx);
            this
        });
        open_widget_dialog(view, "Create a poll", window, cx, |this, id| {
            this.dialog = Some(id);
        });
    }

    fn watch(&mut self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            _ => {}
        });
        self._subs.push(sub);
    }

    fn add_option(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.options.len() + 1;
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(format!("Option {number}")));
        self.watch(&input, window, cx);
        if focus {
            input.focus_handle(cx).focus(window, cx);
        }
        self.options.push(input);
        cx.notify();
    }

    fn remove_option(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.options.len() > 2 && index < self.options.len() {
            self.options.remove(index);
            cx.notify();
        }
    }

    fn markdown(&self, cx: &App) -> Option<String> {
        let question = self.question.read(cx).value();
        let options: Vec<_> = self
            .options
            .iter()
            .map(|input| input.read(cx).value().to_string())
            .collect();
        format_poll(&question, &options)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(markdown) = self.markdown(cx) else {
            return;
        };
        if let Some(dialog) = self.dialog {
            window.close_dialog_by_id(dialog, cx);
        }
        let send = self.send.clone();
        window.defer(cx, move |window, cx| send(markdown, window, cx));
    }
}

impl Focusable for PollDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.question.focus_handle(cx)
    }
}

impl Render for PollDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_remove = self.options.len() > 2;
        let can_send = self.markdown(cx).is_some();
        v_flex()
            .id("poll-dialog")
            .test_support()
            .gap_3()
            .child(
                v_flex().gap_1().child("Question").child(
                    Input::new(&self.question)
                        .id("poll-question")
                        .aria_label("Poll question"),
                ),
            )
            .child(
                v_flex()
                    .id("poll-options")
                    .gap_2()
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .child("Options")
                    .children(self.options.iter().enumerate().map(|(index, option)| {
                        h_flex()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    Input::new(option)
                                        .id(("poll-option", index))
                                        .aria_label(format!("Option {}", index + 1)),
                                ),
                            )
                            .when(can_remove, |row| {
                                row.child(
                                    Button::new(("remove-poll-option", index))
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .accessibility_label(format!("Remove option {}", index + 1))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_option(index, cx);
                                        })),
                                )
                            })
                    })),
            )
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        Button::new("add-poll-option")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("Add option")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_option(true, window, cx);
                            })),
                    )
                    .child(
                        Button::new("create-poll")
                            .primary()
                            .label("Create poll")
                            .disabled(!can_send)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

pub(crate) struct TodoDialog {
    dialog: Option<DialogId>,
    title: Entity<InputState>,
    tasks: Vec<(Entity<InputState>, Entity<InputState>)>,
    send: Send,
    _subs: Vec<Subscription>,
}

impl TodoDialog {
    pub fn show(
        send: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let send: Send = Rc::new(send);
        let view = cx.new(|cx| {
            let title = cx.new(|cx| InputState::new(window, cx).placeholder("Task list title"));
            let mut this = Self {
                dialog: None,
                title: title.clone(),
                tasks: vec![],
                send,
                _subs: vec![],
            };
            this.watch(&title, window, cx);
            this.add_task(false, window, cx);
            this.add_task(false, window, cx);
            this
        });
        open_widget_dialog(view, "Create a to-do list", window, cx, |this, id| {
            this.dialog = Some(id);
        });
    }

    fn watch(&mut self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            _ => {}
        });
        self._subs.push(sub);
    }

    fn add_task(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.tasks.len() + 1;
        let task = cx.new(|cx| InputState::new(window, cx).placeholder(format!("Task {number}")));
        let desc = cx.new(|cx| InputState::new(window, cx).placeholder("Description (optional)"));
        self.watch(&task, window, cx);
        self.watch(&desc, window, cx);
        if focus {
            task.focus_handle(cx).focus(window, cx);
        }
        self.tasks.push((task, desc));
        cx.notify();
    }

    fn remove_task(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tasks.len() > 1 && index < self.tasks.len() {
            self.tasks.remove(index);
            cx.notify();
        }
    }

    fn markdown(&self, cx: &App) -> Option<String> {
        let title = self.title.read(cx).value();
        let tasks: Vec<_> = self
            .tasks
            .iter()
            .map(|(task, desc)| {
                (
                    task.read(cx).value().to_string(),
                    desc.read(cx).value().to_string(),
                )
            })
            .collect();
        format_todo(&title, &tasks)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(markdown) = self.markdown(cx) else {
            return;
        };
        if let Some(dialog) = self.dialog {
            window.close_dialog_by_id(dialog, cx);
        }
        let send = self.send.clone();
        window.defer(cx, move |window, cx| send(markdown, window, cx));
    }
}

impl Focusable for TodoDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.title.focus_handle(cx)
    }
}

impl Render for TodoDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_remove = self.tasks.len() > 1;
        let can_send = self.markdown(cx).is_some();
        v_flex()
            .id("todo-dialog")
            .test_support()
            .gap_3()
            .child(
                v_flex().gap_1().child("Title").child(
                    Input::new(&self.title)
                        .id("todo-title")
                        .aria_label("Task list title"),
                ),
            )
            .child(
                v_flex()
                    .id("todo-tasks")
                    .gap_2()
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .child("Tasks")
                    .children(self.tasks.iter().enumerate().map(|(index, (task, desc))| {
                        h_flex()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    Input::new(task)
                                        .id(("todo-task", index))
                                        .aria_label(format!("Task {}", index + 1)),
                                ),
                            )
                            .child(
                                div().flex_1().child(
                                    Input::new(desc)
                                        .id(("todo-desc", index))
                                        .aria_label(format!("Description {}", index + 1)),
                                ),
                            )
                            .when(can_remove, |row| {
                                row.child(
                                    Button::new(("remove-todo-task", index))
                                        .ghost()
                                        .small()
                                        .icon(IconName::Close)
                                        .accessibility_label(format!("Remove task {}", index + 1))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_task(index, cx);
                                        })),
                                )
                            })
                    })),
            )
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        Button::new("add-todo-task")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("Add task")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_task(true, window, cx);
                            })),
                    )
                    .child(
                        Button::new("create-todo")
                            .primary()
                            .label("Create to-do list")
                            .disabled(!can_send)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

fn open_widget_dialog<V: Render + Focusable>(
    view: Entity<V>,
    title: &'static str,
    window: &mut Window,
    cx: &mut App,
    set_id: impl FnOnce(&mut V, DialogId),
) {
    let (content, is_new) = (view.clone(), Cell::new(true));
    let dialog = window.open_dialog(cx, move |dialog, window, cx| {
        if is_new.replace(false) {
            content.focus_handle(cx).focus(window, cx);
        }
        dialog
            .title(title)
            .w(px(520.))
            .margin_top(px(80.))
            .on_ok(|_, _, _| false)
            .child(content.clone())
    });
    view.update(cx, |this, _| set_id(this, dialog));
}
