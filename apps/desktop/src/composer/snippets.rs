//! Saved snippets: pick one to insert, or create, edit and delete them.

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogId,
        h_flex,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Error,
    vm::{MAX_SNIPPET_TITLE, SnippetRow},
};

use crate::{
    accounts::Accounts,
    channels::problem_line,
    core,
    dialog::{confirm, follow},
    icons::IconName,
};

type Insert = Rc<dyn Fn(String, &mut Window, &mut App)>;

enum Mode {
    List {
        filter: Entity<InputState>,
        selected: usize,
        _filter: Subscription,
    },
    Edit {
        /// `None` for a new snippet.
        id: Option<u64>,
        title: Entity<InputState>,
        content: Entity<TextareaState>,
        is_saving: bool,
        _inputs: [Subscription; 2],
    },
}

pub(crate) struct Snippets {
    account: i64,
    dialog: Option<DialogId>,
    /// Text taken from the composer when opening, used to prefill a new snippet.
    draft: String,
    insert: Insert,
    rows: Vec<SnippetRow>,
    mode: Mode,
    _changes: Task<()>,
}

impl Snippets {
    pub fn show(
        account: i64,
        draft: String,
        insert: impl Fn(String, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let insert: Insert = Rc::new(insert);
        let view = cx.new(|cx| {
            let mode = Self::list_mode(window, cx);
            let mut this = Self {
                account,
                dialog: None,
                draft,
                insert,
                rows: vec![],
                mode,
                _changes: follow(account, Self::reload, cx),
            };
            this.reload(cx);
            this
        });
        let (content, is_new) = (view.clone(), Cell::new(true));
        let dialog = window.open_dialog(cx, move |dialog, window, cx| {
            if is_new.replace(false) {
                content.focus_handle(cx).focus(window, cx);
            }
            dialog
                .title("Saved snippets")
                .w(px(560.))
                .margin_top(px(80.))
                .on_ok(|_, _, _| false)
                .child(content.clone())
        });
        view.update(cx, |this, _| this.dialog = Some(dialog));
    }

    fn list_mode(window: &mut Window, cx: &mut Context<Self>) -> Mode {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Search snippets"));
        let sub = cx.subscribe_in(&filter, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                if let Mode::List { selected, .. } = &mut this.mode {
                    *selected = 0;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.pick_selected(window, cx),
            _ => {}
        });
        Mode::List {
            filter,
            selected: 0,
            _filter: sub,
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.rows = core(cx).saved_snippets(self.account).unwrap_or_default();
        let max = self.filtered(cx).len().saturating_sub(1);
        if let Mode::List { selected, .. } = &mut self.mode {
            *selected = (*selected).min(max);
        }
        cx.notify();
    }

    fn filtered(&self, cx: &App) -> Vec<&SnippetRow> {
        let query = match &self.mode {
            Mode::List { filter, .. } => filter.read(cx).value().trim().to_lowercase(),
            Mode::Edit { .. } => String::new(),
        };
        if query.is_empty() {
            return self.rows.iter().collect();
        }
        self.rows
            .iter()
            .filter(|row| {
                row.title.to_lowercase().contains(&query)
                    || row.content.to_lowercase().contains(&query)
            })
            .collect()
    }

    fn pick(&mut self, content: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog {
            window.close_dialog_by_id(dialog, cx);
        }
        let insert = self.insert.clone();
        window.defer(cx, move |window, cx| insert(content, window, cx));
    }

    fn pick_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Mode::List { selected, .. } = &self.mode else {
            return;
        };
        let picked = self
            .filtered(cx)
            .get(*selected)
            .map(|row| row.content.clone());
        if let Some(content) = picked {
            self.pick(content, window, cx);
        }
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.filtered(cx).len() as isize;
        if count == 0 {
            return;
        }
        if let Mode::List { selected, .. } = &mut self.mode {
            *selected = (*selected as isize + delta).rem_euclid(count) as usize;
            cx.notify();
        }
    }

    fn start_edit(
        &mut self,
        id: Option<u64>,
        initial_title: String,
        initial_content: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Snippet title")
                .default_value(initial_title)
        });
        let content = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 10)
                .placeholder("Snippet text")
                .default_value(initial_content)
        });
        let inputs = [
            cx.subscribe_in(&title, window, |this, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.save(window, cx),
                _ => {}
            }),
            cx.subscribe(&content, |_, _, event, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }),
        ];
        title.focus_handle(cx).focus(window, cx);
        self.mode = Mode::Edit {
            id,
            title,
            content,
            is_saving: false,
            _inputs: inputs,
        };
        cx.notify();
    }

    fn back_to_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = Self::list_mode(window, cx);
        if let Mode::List { filter, .. } = &mode {
            filter.focus_handle(cx).focus(window, cx);
        }
        self.mode = mode;
        self.reload(cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Mode::Edit {
            id,
            title,
            content,
            is_saving,
            ..
        } = &mut self.mode
        else {
            return;
        };
        if *is_saving {
            return;
        }
        let title_text = title.read(cx).value().trim().to_owned();
        let content_text = content.read(cx).value().trim().to_owned();
        if title_text.is_empty()
            || content_text.is_empty()
            || title_text.chars().count() > MAX_SNIPPET_TITLE
        {
            return;
        }
        let (id, core, account) = (*id, core(cx), self.account);
        *is_saving = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = match id {
                Some(id) => {
                    core.edit_saved_snippet(account, id, &title_text, &content_text)
                        .await
                }
                None => core
                    .create_saved_snippet(account, &title_text, &content_text)
                    .await
                    .map(drop),
            };
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => this.back_to_list(window, cx),
                Err(e) => {
                    if let Mode::Edit { is_saving, .. } = &mut this.mode {
                        *is_saving = false;
                    }
                    Accounts::notify(&e, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn delete(&self, row: &SnippetRow, window: &mut Window, cx: &mut Context<Self>) {
        let (account, id) = (self.account, row.id);
        confirm(
            format!("Delete \"{}\"?", row.title),
            "This removes the saved snippet from your account.",
            "Delete",
            true,
            move |cx| {
                let core = core(cx);
                cx.spawn(async move |cx| {
                    if let Err(e) = core.delete_saved_snippet(account, id).await {
                        cx.update(|cx| Accounts::notify(&e, cx));
                    }
                })
                .detach();
            },
            window,
            cx,
        );
    }
}

impl Focusable for Snippets {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.mode {
            Mode::List { filter, .. } => filter.focus_handle(cx),
            Mode::Edit { title, .. } => title.focus_handle(cx),
        }
    }
}

impl Render for Snippets {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        match &self.mode {
            Mode::List {
                filter, selected, ..
            } => {
                let selected = *selected;
                let has_query = !filter.read(cx).value().trim().is_empty();
                let rows: Vec<_> = self.filtered(cx).into_iter().cloned().collect();
                let draft = self.draft.clone();
                let list = if rows.is_empty() {
                    div()
                        .py_6()
                        .text_center()
                        .text_color(theme.muted_foreground)
                        .child(if has_query {
                            "No snippets match."
                        } else {
                            "Save text you send often to reuse it with one click."
                        })
                        .into_any_element()
                } else {
                    let accent = theme.accent;
                    let muted = theme.muted_foreground;
                    let border = theme.border;
                    v_flex()
                        .id("snippets-list")
                        .test_support()
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .gap_2()
                        .children(rows.into_iter().enumerate().map(|(index, row)| {
                            let content_for_pick = row.content.clone();
                            let edit_row = row.clone();
                            let delete_row = row.clone();
                            h_flex()
                                .id(("snippet", row.id))
                                .test_support()
                                .role(Role::Button)
                                .aria_label(format!("{}: {}", row.title, row.content))
                                .items_start()
                                .gap_2()
                                .p_2()
                                .rounded(px(6.))
                                .border_1()
                                .border_color(border)
                                .when(index == selected, |el| el.bg(accent))
                                .hover(move |style| style.bg(accent))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.pick(content_for_pick.clone(), window, cx);
                                }))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(row.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(muted)
                                                .line_clamp(2)
                                                .child(row.content.clone()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .flex_none()
                                        .gap_1()
                                        .child(
                                            Button::new(("edit-snippet", row.id))
                                                .ghost()
                                                .small()
                                                .icon(IconName::Pencil)
                                                .accessibility_label(format!("Edit {}", row.title))
                                                .tooltip("Edit")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.start_edit(
                                                            Some(edit_row.id),
                                                            edit_row.title.clone(),
                                                            edit_row.content.clone(),
                                                            window,
                                                            cx,
                                                        );
                                                    },
                                                )),
                                        )
                                        .child(
                                            Button::new(("delete-snippet", row.id))
                                                .ghost()
                                                .small()
                                                .icon(IconName::Trash)
                                                .accessibility_label(format!(
                                                    "Delete {}",
                                                    row.title
                                                ))
                                                .tooltip("Delete")
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.delete(&delete_row, window, cx);
                                                    },
                                                )),
                                        ),
                                )
                        }))
                        .into_any_element()
                };
                v_flex()
                    .id("snippets-dialog")
                    .test_support()
                    .gap_3()
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        match &*event.keystroke.key {
                            "up" => {
                                this.step(-1, cx);
                                cx.stop_propagation();
                            }
                            "down" => {
                                this.step(1, cx);
                                cx.stop_propagation();
                            }
                            _ => {}
                        }
                    }))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    Input::new(filter)
                                        .id("snippets-filter")
                                        .aria_label("Search snippets"),
                                ),
                            )
                            .child(
                                Button::new("new-snippet")
                                    .primary()
                                    .label("New snippet")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_edit(
                                            None,
                                            String::new(),
                                            draft.clone(),
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .child(list)
                    .into_any_element()
            }
            Mode::Edit {
                id,
                title,
                content,
                is_saving,
                ..
            } => {
                let title_text = title.read(cx).value();
                let content_text = content.read(cx).value();
                let too_long = title_text.trim().chars().count() > MAX_SNIPPET_TITLE;
                let problem = too_long.then(|| Error::TooLong(MAX_SNIPPET_TITLE).message());
                let can_save = !*is_saving
                    && !title_text.trim().is_empty()
                    && !content_text.trim().is_empty()
                    && !too_long;
                let label = match (*id, *is_saving) {
                    (Some(_), false) => "Save",
                    (Some(_), true) => "Saving…",
                    (None, false) => "Create",
                    (None, true) => "Creating…",
                };
                v_flex()
                    .id("snippet-form")
                    .test_support()
                    .gap_3()
                    .child(
                        v_flex().gap_1().child("Title").child(
                            Input::new(title)
                                .id("snippet-title")
                                .aria_label("Snippet title"),
                        ),
                    )
                    .child(
                        v_flex().gap_1().child("Content").child(
                            div().id("snippet-content").test_support().child(
                                Textarea::new(content)
                                    .accessibility_id("snippet-content")
                                    .aria_label("Snippet content"),
                            ),
                        ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(problem_line(problem, cx)))
                            .child(Button::new("cancel-snippet").label("Back").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.back_to_list(window, cx);
                                }),
                            ))
                            .child(
                                Button::new("save-snippet")
                                    .primary()
                                    .label(label)
                                    .loading(*is_saving)
                                    .disabled(!can_save)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save(window, cx);
                                    })),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}
