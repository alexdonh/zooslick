//! One message in a timeline, with everything a person can do to it.

use std::rc::Rc;

use gpui_kit::{
    base::{ElementExt, TextSelection},
    component::{
        ActiveTheme, Disableable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Escape, Textarea},
        menu::{DropdownMenu, PopupMenuItem},
        popover::Popover,
        tooltip::Tooltip,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{
    content::{Block, Inline, local_clock, local_time, plain_text},
    vm::{CompletionKind, MessageRow, OutboxRow, OutboxState, ReactionRow, Row},
};

use crate::{
    accounts::Accounts,
    content::message_content,
    core,
    emoji_picker::{completion_image, emoji_image},
    icons::IconName,
    image_loader::Picture,
    key,
    message_card::day_and_time,
    message_details::MessageDetails,
    message_dialogs::{Forward, Move, Report},
    people::{ShowPerson, bot_badge, status_image},
    settings::Density,
    theme,
    timeline::{Editing, TimelineEvent, TimelineView},
    when::time_menu,
};

impl TimelineView {
    pub(crate) fn message(
        &self,
        row: &MessageRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let theme = cx.theme();
        let is_active = self.with_buttons() == Some(id);
        let density = Density::of(cx);
        let is_hidden = row.sender_muted && !self.revealed.contains(&id);
        let editing = self.editing.as_ref().filter(|e| e.message_id == id);

        let content = if is_hidden {
            let show = cx.listener(move |this, _, _, cx| {
                this.revealed.insert(id);
                cx.notify();
            });
            h_flex()
                .gap_2()
                .text_color(theme.muted_foreground)
                .child("You muted this person.")
                .child(
                    Button::new(("reveal", id))
                        .link()
                        .label("Show message")
                        .on_click(show),
                )
        } else if let Some(editing) = editing {
            editor(editing, cx)
        } else {
            let content = self.content(row, cx);
            self.shortened(row, content, window, cx)
        };

        let highlight = if row.mentions_us {
            Some(theme::mention_row(theme.mode.is_dark()))
        } else if self.linked == Some(id) {
            Some(theme.accent)
        } else if is_active {
            Some(theme.muted)
        } else {
            None
        };
        let side = match row.show_header && !is_hidden {
            true => avatar(self.account, &row.sender_name, &row.avatar_url, cx)
                .id(("sender-picture", id))
                .cursor_pointer()
                .on_click(show_sender(row))
                .into_any_element(),
            false => clock(row, is_active, cx).into_any_element(),
        };
        let is_plain = !is_hidden && editing.is_none();
        let has_keyboard_focus = is_active && self.focus_handle(cx).is_focused(window);
        h_flex()
            .id(("message", id))
            .test_support()
            .role(Role::ListItem)
            .aria_label(label(row, is_hidden))
            .aria_selected(is_active)
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if *hovered {
                    this.active = Some(id);
                } else if this.active == Some(id) {
                    this.active = None;
                }
                cx.notify();
            }))
            .relative()
            .w_full()
            .items_start()
            .gap_2()
            .px_5()
            .py(density.space(row.show_header))
            .when_some(highlight, |div, color| div.bg(color))
            .when(has_keyboard_focus, |div| {
                div.border_y_1().border_color(theme.ring)
            })
            .when(row.mentions_us, |div| {
                let bar = gpui_kit::div().absolute().left_0().top_0().bottom_0();
                div.child(bar.w(px(3.)).bg(theme::mention_bar()))
            })
            .when(row.unread, |div| div.child(self.watch(id, cx)))
            .child(side)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(row.show_header && !is_hidden, |div| {
                        div.child(self.sender(row, cx))
                    })
                    .child(content)
                    .when(is_plain && !row.reactions.is_empty(), |div| {
                        div.child(self.reactions(row, cx))
                    })
                    .children(
                        row.thread
                            .as_ref()
                            .map(|thread| self.thread_footer(id, thread, cx)),
                    ),
            )
            .when(is_active && is_plain, |div| {
                div.child(self.toolbar(row, cx))
            })
            .into_any_element()
    }

    fn sender(&self, row: &MessageRow, cx: &Context<Self>) -> Div {
        let name = div()
            .id(("sender", row.id))
            .test_support()
            .role(Role::Button)
            .aria_label(row.sender_name.clone())
            .truncate()
            .cursor_pointer()
            .hover(|style| style.underline())
            .font_weight(FontWeight::BOLD)
            .child(row.sender_name.clone())
            .on_click(show_sender(row));
        let status = row.sender_status.as_ref().map(|status| {
            let tooltip = SharedString::from(format!(":{}:", status.name));
            status_image(self.account, status, px(16.))
                .id(("sender-status", row.id))
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        });
        h_flex()
            .gap_2()
            .child(name)
            .when(row.sender_is_bot, |line| line.child(bot_badge(cx)))
            .children(status)
            .child(time(row.timestamp, row.id, cx))
    }

    /// Reports the message when its end comes into view, or it fills the view.
    fn watch(&self, id: u64, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let watch = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let view = window.content_mask().bounds;
            let is_in_view = bounds.intersects(&view)
                && (bounds.bottom() <= view.bottom() || bounds.top() <= view.top());
            if is_in_view && window.is_window_active() {
                this.read(cx).seen(id);
            }
        };
        canvas(watch, |_, _, _, _| {}).absolute().inset_0()
    }

    fn content(&self, row: &MessageRow, cx: &Context<Self>) -> Div {
        let this = cx.entity();
        let handler = Rc::new(move |event, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.content_event(event, window, cx));
        });
        let me;
        if let Some(poll) = &row.poll {
            return self.poll(row.id, poll, cx);
        }
        if let Some(todo) = &row.todo {
            return self.todo(row.id, todo, cx);
        }
        let blocks = if row.is_me_message {
            me = with_name(&row.sender_name, &row.content);
            &me
        } else {
            &row.content
        };
        let id = format!("message-{}", row.id);
        let content = message_content(
            id,
            blocks,
            Some(self.account),
            &self.open_spoilers,
            handler,
            cx,
        );
        content.when(row.edited, |content| {
            content.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(cx.theme().muted_foreground)
                    .child("(edited)"),
            )
        })
    }

    /// Shows only a part of what is too tall, or what the person collapsed.
    fn shortened(
        &self,
        row: &MessageRow,
        content: Div,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let (id, is_collapsed) = (row.id, row.collapsed);
        let room = window.viewport_size().height * 0.65;
        let this = cx.entity();
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let is_tall = bounds.size.height > room;
            if this.read(cx).tall.contains(&id) != is_tall {
                let this = this.clone();
                // while drawing, it could not ask to be drawn again
                window.defer(cx, move |_, cx| {
                    this.update(cx, |this, cx| this.measured(id, is_tall, cx));
                });
            }
        };
        let (is_tall, is_expanded) = (self.tall.contains(&id), self.expanded.contains(&id));
        let content = content
            .relative()
            .child(canvas(measure, |_, _, _, _| {}).absolute().inset_0());
        let limit = match (is_collapsed, is_expanded) {
            (true, _) => Some(Density::of(cx).text().1),
            (false, false) => Some(room),
            (false, true) => None,
        };
        let turn = cx.listener(move |this, _, _, cx| {
            if is_collapsed {
                return this.collapse(id, false, cx);
            }
            if !this.expanded.remove(&id) {
                this.expanded.insert(id);
            }
            this.redraw(id, cx);
        });
        v_flex()
            .w_full()
            .items_start()
            .child(
                div()
                    .w_full()
                    .when_some(limit, |div, limit| div.max_h(limit).overflow_hidden())
                    .child(content),
            )
            .when(is_collapsed || is_tall, |content| {
                content.child(
                    Button::new(("show-more", id))
                        .link()
                        .small()
                        .label(match is_expanded && !is_collapsed {
                            true => "Show less",
                            false => "Show more",
                        })
                        .on_click(turn),
                )
            })
    }

    fn collapse(&self, id: u64, collapse: bool, cx: &mut App) {
        self.perform(
            async move |core, account| core.collapse_message(account, id, collapse).await,
            cx,
        );
    }

    fn hide_previews(&self, id: u64, hide: bool, cx: &mut App) {
        self.perform(
            async move |core, account| core.hide_previews(account, id, hide).await,
            cx,
        );
    }

    pub(crate) fn row_of(&self, id: u64) -> Option<&MessageRow> {
        match self.rows.get(self.index(id)?) {
            Some(Row::Message(row)) => Some(row),
            _ => None,
        }
    }

    fn reactions(&self, row: &MessageRow, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let pill = |(i, reaction): (usize, &ReactionRow)| {
            let (id, count) = (row.id, reaction.user_ids.len());
            let who = format!("{} reacted with :{}:", names(reaction), reaction.name);
            let label = format!("{}, {count}", reaction.name);
            let (tooltip, reaction) = (SharedString::from(who), reaction.clone());
            h_flex()
                .id(ElementId::Name(format!("reaction-{id}-{i}").into()))
                .test_support()
                .role(Role::Button)
                .aria_label(label)
                .aria_selected(reaction.mine)
                .tab_index(0)
                .h(px(24.))
                .px_2()
                .gap_1()
                .rounded_full()
                .border_1()
                .cursor_pointer()
                .text_size(px(12.))
                .map(|pill| match reaction.mine {
                    true => pill.border_color(theme.link).bg(theme.link.opacity(0.12)),
                    false => pill.border_color(transparent_black()).bg(theme.muted),
                })
                .hover(|style| style.border_color(theme.muted_foreground))
                .focus_visible(|style| style.border_color(theme.ring))
                .child(emoji_image(
                    self.account,
                    reaction.emoji.as_deref(),
                    reaction.image_url.as_deref(),
                    px(16.),
                ))
                .child(count.to_string())
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let reaction = reaction.clone();
                    this.perform(
                        async move |core, account| {
                            core.toggle_reaction(account, id, reaction).await
                        },
                        cx,
                    );
                }))
        };
        h_flex()
            .pt_1()
            .gap_1()
            .flex_wrap()
            .children(row.reactions.iter().enumerate().map(pill))
    }

    fn toolbar(&self, row: &MessageRow, cx: &Context<Self>) -> Div {
        let (id, starred) = (row.id, row.starred);
        let theme = cx.theme();
        let quick = self.quick.iter().cloned().enumerate();
        let quick = quick.filter_map(|(i, found)| {
            let CompletionKind::Emoji { name, .. } = &found.kind else {
                return None;
            };
            let button = Button::new(ElementId::Name(format!("quick-{i}-{id}").into()))
                .ghost()
                .small()
                .accessibility_label(format!("React with {name}"))
                .tooltip(format!(":{name}:"))
                .child(completion_image(self.account, &found, px(18.)));
            let name = name.clone();
            Some(button.on_click(cx.listener(move |this, _, _, cx| {
                this.react(id, name.clone(), cx);
            })))
        });
        let star = Button::new(("star", id))
            .ghost()
            .small()
            .icon(match starred {
                true => IconName::BookmarkCheck,
                false => IconName::Bookmark,
            })
            .accessibility_label(if starred { "Remove from saved" } else { "Save" })
            .tooltip(if starred { "Remove from saved" } else { "Save" })
            .on_click(cx.listener(move |this, _, _, cx| this.star(id, !starred, cx)));
        // no `occlude`: the mouse has to stay on the message
        h_flex()
            .absolute()
            .top_0()
            .right_4()
            .p(px(1.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow_sm()
            .children(quick)
            .child(self.picker_button(id, cx))
            .when(self.thread(id).is_some(), |bar| {
                bar.child(
                    Button::new(("reply", id))
                        .ghost()
                        .small()
                        .icon(IconName::MessageSquareText)
                        .accessibility_label("Reply in thread")
                        .tooltip("Reply in thread")
                        .on_click(cx.listener(move |this, _, _, cx| this.open_thread(id, cx))),
                )
            })
            .child(star)
            .child(self.menu_button(id, cx))
            // for "Quote selection"
            .keep_text_selection("keep-selection")
    }

    fn picker_button(&self, id: u64, cx: &Context<Self>) -> Popover {
        let picker = self.picker.as_ref().filter(|p| p.message_id == id);
        let view = picker.map(|picker| picker.view.clone());
        let trigger = Button::new(("react", id))
            .ghost()
            .small()
            .icon(IconName::FaceSlightlySmilingPlus)
            .accessibility_label("Add reaction")
            .tooltip("Add reaction");
        let popover = Popover::new(("picker", id))
            .anchor(Anchor::TopRight)
            .open(view.is_some())
            .on_open_change(cx.listener(move |this, open, window, cx| match open {
                true => this.show_picker(id, window, cx),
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

    fn remind(&self, id: u64, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        cx.spawn_in(window, async move |_, cx| {
            let result = core.remind(account, id, at).await;
            let _ = cx.update(|window, cx| match result {
                Ok(()) => {
                    let text = format!("Zulip will remind you: {}", day_and_time(at));
                    window.push_notification(text, cx);
                }
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
    }

    fn menu_button(&self, id: u64, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let button = Button::new(("more", id))
            .ghost()
            .small()
            .icon(IconName::Ellipsis)
            .accessibility_label("More")
            .tooltip("More");
        button
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                let selected = TextSelection::selected_text(window, cx);
                let view = this.read(cx);
                let allowed = view.allowed(id);
                let Some(row) = view.row_of(id) else {
                    return menu;
                };
                let text = plain_text(&row.content);
                let (is_collapsed, hides_previews) = (row.collapsed, row.hides_previews);
                let selection = is_part(&selected, &text).then_some(selected);
                let [quote, forward] = match &selection {
                    Some(_) => ["Quote selection", "Forward selection…"],
                    None => ["Quote", "Forward…"],
                };
                let preview = selection.clone().unwrap_or(text);
                type Act = fn(&mut TimelineView, u64, &mut Window, &mut Context<TimelineView>);
                let item = |label: &'static str, act: Act| {
                    let this = this.clone();
                    PopupMenuItem::new(label).on_click(move |_, window, cx| {
                        this.update(cx, |this, cx| {
                            // the button may go before it can say that its menu is closed
                            this.menu = None;
                            act(this, id, window, cx);
                        });
                    })
                };
                let with_selection = {
                    let this = this.clone();
                    move |label: &'static str,
                          act: fn(
                        &mut TimelineView,
                        u64,
                        Option<String>,
                        String,
                        &mut Window,
                        &mut Context<TimelineView>,
                    )| {
                        let (this, selection, preview) =
                            (this.clone(), selection.clone(), preview.clone());
                        PopupMenuItem::new(label).on_click(move |_, window, cx| {
                            let (selection, preview) = (selection.clone(), preview.clone());
                            this.update(cx, |this, cx| {
                                this.menu = None;
                                act(this, id, selection, preview, window, cx);
                            });
                        })
                    }
                };
                menu.when(allowed.edit, |menu| {
                    menu.item(item("Edit message", |this, id, window, cx| {
                        this.edit(id, window, cx);
                    }))
                })
                .item(with_selection(quote, |this, id, selection, _, _, cx| {
                    this.quote(id, selection, cx);
                }))
                .item(with_selection(
                    forward,
                    |this, id, selection, preview, window, cx| {
                        let open = this.opener(cx);
                        Forward::show(this.account, id, selection, preview, open, window, cx);
                    },
                ))
                .when(allowed.relocate, |menu| {
                    menu.item(item("Move to…", |this, id, window, cx| {
                        if let Some(options) = this.move_options(id) {
                            Move::show(this.account, id, options, window, cx);
                        }
                    }))
                })
                .separator()
                .item(item("Copy text", |this, id, _, cx| this.copy_text(id, cx)))
                .item(item("Copy link", |this, id, _, cx| this.copy_link(id, cx)))
                .item(item("View source…", |this, id, window, cx| {
                    MessageDetails::source(this.account, id, this.opener(cx), window, cx);
                }))
                .when(allowed.mark_unread, |menu| {
                    menu.item(item("Mark unread from here", |this, id, _, cx| {
                        this.mark_unread_from(id, cx);
                    }))
                })
                .when(allowed.collapse, |menu| {
                    menu.item(match is_collapsed {
                        true => item("Show in full", |this, id, _, cx| {
                            this.collapse(id, false, cx);
                        }),
                        false => item("Collapse", |this, id, _, cx| {
                            this.collapse(id, true, cx);
                        }),
                    })
                })
                .when(allowed.previews, |menu| {
                    menu.item(match hides_previews {
                        true => item("Show link previews", |this, id, _, cx| {
                            this.hide_previews(id, false, cx);
                        }),
                        false => item("Hide link previews", |this, id, _, cx| {
                            this.hide_previews(id, true, cx);
                        }),
                    })
                })
                .when(allowed.readers, |menu| {
                    menu.item(item("Read by…", |this, id, window, cx| {
                        MessageDetails::readers(this.account, id, this.opener(cx), window, cx);
                    }))
                })
                .when(allowed.versions, |menu| {
                    menu.item(item("Edit history…", |this, id, window, cx| {
                        MessageDetails::versions(this.account, id, this.opener(cx), window, cx);
                    }))
                })
                .submenu("Remind me about this", window, cx, {
                    let this = this.clone();
                    move |menu, _, _| {
                        let this = this.clone();
                        time_menu(menu, "Remind me at", move |at, window, cx| {
                            this.update(cx, |this, cx| {
                                this.menu = None;
                                this.remind(id, at, window, cx);
                            });
                        })
                    }
                })
                .when(allowed.report, |menu| {
                    menu.separator()
                        .item(item("Report…", |this, id, window, cx| {
                            Report::show(this.account, id, window, cx);
                        }))
                })
                .when(allowed.delete, |menu| {
                    let delete = item("Delete message…", |this, id, window, cx| {
                        this.confirm_delete(id, window, cx);
                    });
                    menu.separator().item(delete.danger())
                })
            })
            .on_open_change(cx.listener(move |this, open: &bool, _, cx| {
                this.menu = open.then_some(id);
                cx.notify();
            }))
    }

    /// Our own message that the server does not have yet.
    pub(crate) fn unsent(&self, row: &OutboxRow, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (id, density) = (row.local_id, Density::of(cx));
        let problem = match &row.state {
            OutboxState::Sending => None,
            OutboxState::Failed(reason) => Some(format!("Not sent: {reason}")),
            OutboxState::Unclear => Some(
                "The connection was lost, so this may have been sent. \
                 If you send it again, it may be there twice."
                    .into(),
            ),
        };
        let state = problem.as_deref().unwrap_or("Sending");
        let label = format!("{}: {}. {state}", row.sender_name, row.text);
        let account = self.account;
        let can_go_to_channel = row.can_go_to_channel;
        let buttons = |problem: String| {
            let to_channel = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                if let Err(e) = core(cx).send_in_channel(account, id) {
                    Accounts::notify(&e, cx);
                }
            };
            let resend = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                if let Err(e) = core(cx).resend_message(account, id) {
                    Accounts::notify(&e, cx);
                }
            };
            let discard = cx.listener(move |_, _: &ClickEvent, _, cx| {
                match core(cx).discard_message(account, id) {
                    Ok(Some(text)) => cx.emit(TimelineEvent::Write(text)),
                    // sent or gone meanwhile
                    Ok(None) => {}
                    Err(e) => Accounts::notify(&e, cx),
                }
            });
            v_flex()
                .gap_1()
                .child(div().text_color(theme.danger).child(problem))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .when(can_go_to_channel, |buttons| {
                            buttons.child(
                                Button::new(("to-channel", id as u64))
                                    .small()
                                    .label("Send in channel")
                                    .on_click(to_channel),
                            )
                        })
                        .child(
                            Button::new(("resend", id as u64))
                                .small()
                                .label("Send again")
                                .on_click(resend),
                        )
                        .child(
                            Button::new(("discard", id as u64))
                                .small()
                                .label("Edit")
                                .on_click(discard),
                        ),
                )
        };
        let side = match row.show_header {
            true => avatar(account, &row.sender_name, &row.avatar_url, cx),
            false => div().w(density.avatar()).flex_none(),
        };
        h_flex()
            .id(("unsent", id as u64))
            .test_support()
            .role(Role::ListItem)
            .aria_label(label)
            .w_full()
            .items_start()
            .gap_2()
            .px_5()
            .py(density.space(row.show_header))
            .child(side)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(row.show_header, |div| {
                        div.child(header(&row.sender_name, row.timestamp, id as u64, cx))
                    })
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(row.text.clone()),
                    )
                    .children(problem.map(buttons)),
            )
            .into_any_element()
    }
}

/// Whether something is selected, and only in this message. Lines break at other places in a
/// selection.
fn is_part(selected: &str, text: &str) -> bool {
    let [selected, text] = [selected, text]
        .map(|text| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() });
    !selected.is_empty() && text.contains(&selected)
}

actions!(message, [StopEdit]);

const EDITOR: &str = "MessageEditor";

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([key("escape", StopEdit, Some(EDITOR), cx)]);
}

fn editor(editing: &Editing, cx: &Context<TimelineView>) -> Div {
    let is_empty = editing.input.read(cx).value().trim().is_empty();
    v_flex()
        .w_full()
        .gap_2()
        .key_context(EDITOR)
        // from the text field, and from the buttons
        .on_action(cx.listener(|this, _: &Escape, window, cx| this.stop_edit(window, cx)))
        .on_action(cx.listener(|this, _: &StopEdit, window, cx| this.stop_edit(window, cx)))
        .child(Textarea::new(&editing.input).aria_label("Edit message"))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("save-edit")
                        .primary()
                        .small()
                        .label("Save")
                        .loading(editing.saving)
                        .disabled(is_empty)
                        .on_click(cx.listener(|this, _, window, cx| this.save_edit(window, cx))),
                )
                .child(
                    Button::new("cancel-edit")
                        .small()
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, window, cx| this.stop_edit(window, cx))),
                ),
        )
}

pub(crate) fn avatar(account: i64, name: &str, url: &str, cx: &App) -> Div {
    let side = Density::of(cx).avatar();
    let initial = name.chars().take(1).collect::<String>().to_uppercase();
    let initial = div()
        .size_full()
        .text_center()
        .line_height(side)
        .font_weight(FontWeight::BOLD)
        .child(initial);
    div()
        .size(side)
        .flex_none()
        .mt(px(2.))
        .rounded(px(6.))
        .bg(cx.theme().muted)
        .child(
            Picture::new(account, url.to_owned())
                .round(px(6.))
                .fallback(initial),
        )
}

/// In place of the picture when a message continues the one above.
fn clock(row: &MessageRow, is_active: bool, cx: &App) -> Div {
    let clock = local_clock(row.timestamp);
    // there is no room for more
    let short = clock.split(' ').next().unwrap_or_default().to_owned();
    div()
        .w(Density::of(cx).avatar())
        .flex_none()
        .text_right()
        .text_size(px(11.))
        .text_color(cx.theme().muted_foreground)
        .when(is_active, |div| div.child(short))
}

fn show_sender(row: &MessageRow) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let id = row.sender_id;
    move |_, window, cx| window.dispatch_action(Box::new(ShowPerson(id)), cx)
}

fn time(timestamp: i64, id: u64, cx: &App) -> impl IntoElement + use<> {
    let full = SharedString::from(local_time(timestamp));
    div()
        .id(("time", id))
        .flex_none()
        .text_size(px(12.))
        .text_color(cx.theme().muted_foreground)
        .child(local_clock(timestamp))
        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
}

fn header(name: &str, timestamp: i64, id: u64, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::BOLD)
                .child(name.to_owned()),
        )
        .child(time(timestamp, id, cx))
}

/// `/me waves` reads as "Bob waves".
pub(crate) fn with_name(name: &str, content: &[Block]) -> Vec<Block> {
    let name = Inline::Bold(vec![Inline::Text {
        text: format!("{name} "),
        mark: None,
    }]);
    let mut blocks = content.to_vec();
    match blocks.first_mut() {
        Some(Block::Paragraph(content)) => content.insert(0, name),
        _ => blocks.insert(0, Block::Paragraph(vec![name])),
    }
    blocks
}

fn names(reaction: &ReactionRow) -> String {
    match &reaction.names[..] {
        [] => String::new(),
        [one] => one.clone(),
        [others @ .., last] => format!("{} and {last}", others.join(", ")),
    }
}

/// What a screen reader says.
fn label(row: &MessageRow, is_hidden: bool) -> String {
    let text = match is_hidden {
        true => "a message of a person you muted".into(),
        false => plain_text(&row.content),
    };
    let mut label = match is_hidden {
        true => format!("{}: {text}", local_clock(row.timestamp)),
        false => format!(
            "{}{}, {}: {text}",
            row.sender_name,
            if row.sender_is_bot { ", bot" } else { "" },
            local_clock(row.timestamp)
        ),
    };
    if !is_hidden && !row.reactions.is_empty() {
        let list: Vec<_> = row
            .reactions
            .iter()
            .map(|r| format!("{} {}", r.name, r.user_ids.len()))
            .collect();
        label += &format!(", reactions: {}", list.join(", "));
    }
    if row.edited {
        label += ", edited";
    }
    if row.unread {
        label += ", unread";
    }
    label
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn a_selection_belongs_to_one_message() {
        assert!(is_part("one\n\ntwo", "zero one\ntwo"));
        assert!(!is_part("", "a"));
        assert!(!is_part(" ", "a"));
        assert!(!is_part("two\nthree", "one two"));
    }
}
