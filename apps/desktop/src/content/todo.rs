//! Interactive to-do list widget (`/todo`) in a timeline.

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
use zooslack_core::vm::{Row, TodoList, TodoTask};

use crate::{icons::IconName, timeline::TimelineView};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum TodoChange {
    Title,
    NewTask,
}

/// Active text field(s) inside a to-do list widget. One at a time.
pub(crate) struct TodoInput {
    message_id: u64,
    change: TodoChange,
    primary: Entity<InputState>,
    description: Option<Entity<InputState>>,
    _events: Vec<Subscription>,
}

impl TimelineView {
    pub(crate) fn todo(&self, id: u64, todo: &TodoList, cx: &Context<Self>) -> Div {
        let input = self.todo_input.as_ref().filter(|i| i.message_id == id);
        let is_open = |change| input.is_some_and(|input| input.change == change);
        let button = |name: &str, label: &'static str, change| {
            Button::new(ElementId::Name(format!("{name}-{id}").into()))
                .ghost()
                .small()
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change_todo(id, change, window, cx);
                }))
        };
        let title = match &*todo.title {
            "" => "Task list",
            title => title,
        };
        let head = h_flex()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::BOLD)
                    .child(title.to_owned()),
            )
            .when(todo.is_ours, |head| {
                head.child(button("edit-todo-title", "Edit", TodoChange::Title))
            });
        let tasks = todo
            .tasks
            .iter()
            .enumerate()
            .map(|(index, task)| self.todo_task(id, index, task, cx));
        v_flex()
            .max_w(px(560.))
            .gap_1()
            .child(match is_open(TodoChange::Title) {
                true => self.todo_field(todo, cx),
                false => head,
            })
            .children(tasks)
            .child(match is_open(TodoChange::NewTask) {
                true => self.todo_field(todo, cx),
                false => h_flex().child(button("add-task", "Add a task", TodoChange::NewTask)),
            })
    }

    fn todo_task(
        &self,
        id: u64,
        index: usize,
        task: &TodoTask,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (border, background) = match task.completed {
            true => (theme.border, theme.muted.opacity(0.45)),
            false => (theme.border, transparent_black()),
        };
        let (hover, ring) = (theme.muted_foreground, theme.ring);
        let key = task.key.clone();
        let checkbox = div()
            .flex_none()
            .size(px(16.))
            .rounded(px(4.))
            .border_1()
            .border_color(if task.completed {
                theme.primary
            } else {
                theme.muted_foreground
            })
            .when(task.completed, |box_el| {
                box_el
                    .bg(theme.primary)
                    .text_color(theme.primary_foreground)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Check).xsmall())
            });
        let label = match task.completed {
            true => format!("{}, completed", task.task),
            false => task.task.clone(),
        };
        h_flex()
            .id(ElementId::Name(format!("todo-task-{id}-{index}").into()))
            .test_support()
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(match task.completed {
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
            .child(checkbox)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .when(task.completed, |el| {
                                el.line_through().text_color(theme.muted_foreground)
                            })
                            .child(task.task.clone()),
                    )
                    .when(!task.desc.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(theme.muted_foreground)
                                .child(task.desc.clone()),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let key = key.clone();
                this.perform(
                    async move |core, account| core.toggle_todo(account, id, key).await,
                    cx,
                );
            }))
    }

    fn todo_field(&self, todo: &TodoList, cx: &Context<Self>) -> Div {
        let Some(TodoInput {
            change,
            primary,
            description,
            ..
        }) = &self.todo_input
        else {
            return div();
        };
        let text = primary.read(cx).value();
        let (label, is_allowed) = match change {
            TodoChange::Title => ("Task list title", !text.trim().is_empty()),
            TodoChange::NewTask => ("New task", todo.accepts(&text)),
        };
        h_flex()
            .gap_2()
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.close_todo(window, cx)))
            .child(
                div().flex_1().child(
                    Input::new(primary)
                        .id("todo-input")
                        .small()
                        .aria_label(label),
                ),
            )
            .children(description.as_ref().map(|desc| {
                div().flex_1().child(
                    Input::new(desc)
                        .id("todo-desc-input")
                        .small()
                        .aria_label("Description (optional)"),
                )
            }))
            .child(
                Button::new("save-todo")
                    .primary()
                    .small()
                    .label("Save")
                    .disabled(!is_allowed)
                    .on_click(cx.listener(|this, _, window, cx| this.save_todo(window, cx))),
            )
            .child(
                Button::new("cancel-todo")
                    .small()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, window, cx| this.close_todo(window, cx))),
            )
    }

    fn todo_of(&self, message_id: u64) -> Option<&TodoList> {
        self.rows.iter().find_map(|row| match row {
            Row::Message(row) if row.id == message_id => row.todo.as_ref(),
            _ => None,
        })
    }

    fn change_todo(
        &mut self,
        message_id: u64,
        change: TodoChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let initial = match change {
            TodoChange::Title => self.todo_of(message_id).map(|t| t.title.clone()),
            TodoChange::NewTask => None,
        };
        let placeholder = match change {
            TodoChange::Title => "Task list title",
            TodoChange::NewTask => "New task",
        };
        let primary = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(initial.unwrap_or_default())
        });
        let description = (change == TodoChange::NewTask).then(|| {
            cx.new(|cx| InputState::new(window, cx).placeholder("Description (optional)"))
        });
        let mut events = vec![
            cx.subscribe_in(&primary, window, |this, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.save_todo(window, cx),
                _ => {}
            }),
        ];
        if let Some(desc) = &description {
            events.push(cx.subscribe_in(desc, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save_todo(window, cx);
                }
            }));
        }
        primary.focus_handle(cx).focus(window, cx);
        self.todo_input = Some(TodoInput {
            message_id,
            change,
            primary,
            description,
            _events: events,
        });
        cx.notify();
    }

    fn save_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(TodoInput {
            message_id,
            change,
            primary,
            description,
            ..
        }) = &self.todo_input
        else {
            return;
        };
        let (id, change) = (*message_id, *change);
        let text = primary.read(cx).value().to_string();
        let desc = description
            .as_ref()
            .map(|d| d.read(cx).value().to_string())
            .unwrap_or_default();
        match change {
            TodoChange::Title => {
                if text.trim().is_empty() {
                    return;
                }
                self.perform(
                    async move |core, account| core.change_todo_title(account, id, &text).await,
                    cx,
                );
            }
            TodoChange::NewTask => {
                let Some(todo) = self.todo_of(id).filter(|t| t.accepts(&text)).cloned() else {
                    return;
                };
                self.perform(
                    async move |core, account| {
                        core.add_todo_task(account, id, &todo, &text, &desc).await
                    },
                    cx,
                );
            }
        }
        self.close_todo(window, cx);
    }

    fn close_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.todo_input = None;
        self.focus_handle(cx).focus(window, cx);
        cx.notify();
    }
}
