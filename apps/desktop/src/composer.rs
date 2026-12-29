//! Where messages are written.

use std::{path::PathBuf, time::Duration};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Enter, InputEvent, Redo, Textarea, TextareaState, Undo},
        menu::DropdownMenu,
        popover::Popover,
        v_flex,
    },
    prelude::*,
    *,
};
use zoolip_core::{
    Result,
    vm::{
        self, Attachment, AttachmentState, Completion, CompletionKind, Completions, ComposerState,
        Format, TimelineTarget, toggle_format,
    },
};

use crate::{
    accounts::Accounts,
    core,
    emoji_picker::{EmojiPicker, PickerEvent, emoji_image},
    icons::IconName,
    image_loader::Picture,
    key,
    message_card::day_and_time,
    settings::Settings,
    when::time_menu,
};

actions!(
    composer,
    [
        Previous, Next, Accept, Dismiss, EditLast, Bold, Italic, Strike, Code, Upload
    ]
);

/// While completions are shown.
const COMPLETING: &str = "Completing > Input";
/// `false`: Enter makes a line, and only Cmd or Ctrl with Enter sends.
/// Typing after a pause this long is a new step to undo.
const PAUSE: Duration = Duration::from_millis(400);

pub(crate) fn init(cx: &mut App) {
    // after those of the text field, so that ours win
    let keys = [
        key("up", Previous, Some(COMPLETING), cx),
        key("down", Next, Some(COMPLETING), cx),
        key("enter", Accept, Some(COMPLETING), cx),
        key("tab", Accept, Some(COMPLETING), cx),
        key("escape", Dismiss, Some(COMPLETING), cx),
    ];
    cx.bind_keys(keys);
}

pub enum ComposerEvent {
    /// A message is on its way.
    Sent,
    /// The person wants to change what they wrote last.
    EditLast,
}

pub struct Composer {
    account: i64,
    composer: vm::Composer,
    state: Option<ComposerState>,
    input: Entity<TextareaState>,
    placeholder: SharedString,
    /// A reply in a thread goes to the channel too.
    also_in_channel: bool,
    completions: Option<Completions>,
    /// Which completion is chosen.
    chosen: usize,
    /// Where the word starts whose completions the person closed.
    dismissed: Option<usize>,
    /// The text and the cursor that `completions` belong to.
    completed: (SharedString, usize),
    picker: Option<(Entity<EmojiPicker>, Subscription)>,
    /// The server does not have the message yet that it sends later.
    is_scheduling: bool,
    /// Ends the current step to undo.
    pause: Task<()>,
    _updates: Task<()>,
    _input: [Subscription; 2],
    _settings: Subscription,
}

impl Composer {
    pub fn new(
        account: i64,
        target: TimelineTarget,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let core = core(cx);
        let enter_sends = cx.global::<Settings>().enter_sends;
        let composer = core.composer(account, target)?;
        Ok(cx.new(|cx| {
            let text = SharedString::from(composer.text());
            let input = cx.new(|cx| {
                let mut state = TextareaState::new(window, cx)
                    .auto_grow(1, 12)
                    .submit_on_enter(enter_sends)
                    .default_value(text.clone());
                // see `new_undo_step`
                state.begin_undo_group();
                state
            });
            input.update(cx, |input, cx| {
                input.set_selected_range(text.len()..text.len(), cx);
            });
            let updates = composer.updates();
            Self {
                account,
                composer,
                state: None,
                placeholder: "".into(),
                also_in_channel: false,
                completions: None,
                chosen: 0,
                dismissed: None,
                completed: (text.clone(), text.len()),
                picker: None,
                is_scheduling: false,
                pause: Task::ready(()),
                _settings: cx.observe_global::<Settings>(|this: &mut Self, cx| {
                    let enter_sends = cx.global::<Settings>().enter_sends;
                    this.input
                        .update(cx, |input, cx| input.set_submit_on_enter(enter_sends, cx));
                }),
                _updates: cx.spawn_in(window, async move |this, cx| {
                    while let Ok(state) = updates.recv().await {
                        let update = |this: &mut Self,
                                      window: &mut Window,
                                      cx: &mut Context<Self>| {
                            let old = this.state.as_ref();
                            let has_new_names = old.is_some_and(|old| old.names != state.names);
                            let has_new_text = old.map_or(0, |old| old.revision) != state.revision;
                            this.state = Some(state);
                            if has_new_text {
                                this.show_text(window, cx);
                            }
                            if has_new_names && this.completions.is_none() {
                                this.look_up(cx);
                            }
                            cx.notify();
                        };
                        if this.update_in(cx, update).is_err() {
                            break;
                        }
                    }
                }),
                _input: [
                    cx.subscribe(&input, |this, _, event, cx| {
                        // not sent while an input method is composing
                        if let InputEvent::Change = event {
                            this.changed(cx);
                        }
                    }),
                    // also tells when only the cursor moved
                    cx.observe(&input, |this, _, cx| this.complete(cx)),
                ],
                input,
            }
        }))
    }

    pub fn text(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    pub fn set_thread_name(&self, name: &str) {
        self.composer.set_thread_name(name);
    }

    /// Keeps the draft at once.
    pub fn save(&self) {
        self.composer.save();
    }

    /// The draft was changed elsewhere, or the message is scheduled now.
    fn show_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.text();
        self.input.update(cx, |input, cx| {
            let end = text.len();
            input.set_value(text, window, cx);
            input.set_selected_range(end..end, cx);
        });
        self.new_undo_step(cx);
        self.complete(cx);
    }

    /// Puts a text back that was not sent.
    pub fn restore(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let before = input.value();
            let text = match before.trim().is_empty() {
                true => text.to_owned(),
                false => format!("{before}\n\n{text}"),
            };
            let end = text.len();
            input.set_selected_range(0..before.len(), cx);
            input.replace(text, window, cx);
            input.set_selected_range(end..end, cx);
        });
        self.changed(cx);
        self.focus_handle(cx).focus(window, cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let (text, cursor) = self.cursor(cx);
        // deleting back to a space is still the same step
        let longer = text.len() > self.composer.text().len();
        self.composer.edit(&text);
        // only these two: input methods for Vietnamese type other, invisible spaces
        if longer && text[..cursor].ends_with([' ', '\n']) {
            self.new_undo_step(cx);
        } else {
            self.pause = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let _ = this.update(cx, |this, cx| this.new_undo_step(cx));
            });
        }
        self.complete(cx);
    }

    /// Everything until the next call is undone at once. Input methods for Vietnamese type a
    /// word again and again with small changes, which nobody wants to see backwards.
    fn new_undo_step(&mut self, cx: &mut Context<Self>) {
        self.pause = Task::ready(());
        self.input.update(cx, |input, _| {
            input.end_undo_group();
            input.begin_undo_group();
        });
    }

    fn cursor(&self, cx: &App) -> (SharedString, usize) {
        let input = self.input.read(cx);
        (input.value(), input.cursor())
    }

    fn complete(&mut self, cx: &mut Context<Self>) {
        let now = self.cursor(cx);
        let has_selection = !self.input.read(cx).selected_range().is_empty();
        if now != self.completed || has_selection {
            self.look_up(cx);
        }
    }

    fn look_up(&mut self, cx: &mut Context<Self>) {
        let now = self.cursor(cx);
        let has_selection = !self.input.read(cx).selected_range().is_empty();
        let found = match has_selection {
            true => None,
            false => self.composer.complete(&now.0, now.1),
        };
        if self.dismissed != found.as_ref().map(|found| found.start) {
            self.dismissed = None;
        }
        self.completions = found.filter(|_| self.dismissed.is_none());
        self.chosen = 0;
        self.completed = now;
        cx.notify();
    }

    fn choose(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(found) = &self.completions {
            let count = found.rows.len() as isize;
            self.chosen = (self.chosen as isize + by).rem_euclid(count) as usize;
            cx.notify();
        }
    }

    fn accept(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.completions.take() else {
            return;
        };
        if let Some(row) = found.rows.get(index) {
            if let CompletionKind::Emoji { name, .. } = &row.kind {
                core(cx).emoji_picked(self.account, name);
            }
            self.replace(found.start..found.end, &row.insert, window, cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.dismissed = self.completions.take().map(|found| found.start);
        cx.notify();
    }

    /// Puts the cursor after the new text.
    fn replace(
        &mut self,
        range: std::ops::Range<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |input, cx| {
            input.set_selected_range(range, cx);
            input.replace(text.to_owned(), window, cx);
        });
        self.focus_handle(cx).focus(window, cx);
        self.changed(cx);
    }

    fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let range = self.input.read(cx).selected_range();
        self.replace(range, text, window, cx);
    }

    /// Starts a mention, which shows the people to choose from.
    fn mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, cursor) = self.cursor(cx);
        let needs_space = text[..cursor].ends_with(|c: char| !c.is_whitespace());
        self.insert(if needs_space { " @" } else { "@" }, window, cx);
    }

    fn format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let (text, range) = (input.value(), input.selected_range());
        let edit = toggle_format(&text, range.start, range.end, format);
        self.replace(edit.start..edit.end, &edit.insert, window, cx);
        self.input.update(cx, |input, cx| {
            input.set_selected_range(edit.select_start..edit.select_end, cx);
        });
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_scheduling {
            return;
        }
        match self.composer.send(self.also_in_channel) {
            Ok(true) => {
                cx.emit(ComposerEvent::Sent);
                self.also_in_channel = false;
                self.input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.new_undo_step(cx);
                self.complete(cx);
                self.focus_handle(cx).focus(window, cx);
            }
            Ok(false) => {}
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    fn schedule(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_scheduling {
            return;
        }
        self.is_scheduling = true;
        let scheduled = self.composer.schedule(at);
        cx.spawn_in(window, async move |this, cx| {
            // the answer matters even if the person is somewhere else by now
            let scheduled = scheduled.await;
            let _ = this.update(cx, |this, cx| {
                this.is_scheduling = false;
                cx.notify();
            });
            let _ = cx.update(|window, cx| match scheduled {
                Ok(true) => {
                    let text = format!("Your message will be sent: {}", day_and_time(at));
                    window.push_notification(text, cx);
                }
                Ok(false) => {}
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
        self.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// Beside Send. Says why it cannot be used, unless that is easy to see.
    fn schedule_button(&self, can_send: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let can_schedule = self.state.as_ref().is_some_and(|state| state.can_schedule);
        let label = match (can_schedule, self.also_in_channel) {
            (false, _) => "Only a thread that exists can get a message later",
            (_, true) => "A reply that also goes to the channel cannot be sent later",
            _ => "Send later",
        };
        let is_ready = can_send && can_schedule && !self.also_in_channel;
        let this = cx.weak_entity();
        let button = Button::new("schedule")
            .ghost()
            .small()
            .icon(IconName::CalendarClock)
            .accessibility_label(label)
            .tooltip(label)
            .disabled(!is_ready);
        button.dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
            let this = this.clone();
            time_menu(menu, "Send later", move |at, window, cx| {
                let _ = this.update(cx, |this, cx| this.schedule(at, window, cx));
            })
        })
    }

    fn attach_files(&self, paths: &[PathBuf]) {
        for path in paths {
            self.composer.attach_file(path);
        }
    }

    /// Whether there was something other than text.
    fn paste(&self, item: &ClipboardItem) -> bool {
        let entries = item.entries();
        let files = entries.iter().filter_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths()),
            _ => None,
        });
        let files = files.flatten().cloned().collect::<Vec<_>>();
        if !files.is_empty() {
            self.attach_files(&files);
            return true;
        }
        // office programs add a picture of the text
        if item.text().is_some_and(|text| !text.is_empty()) {
            return false;
        }
        let mut found = false;
        for entry in entries {
            if let ClipboardEntry::Image(image) = entry {
                let kind = image.format.mime_type();
                let ending = kind.split(['/', '+']).nth(1).unwrap_or("png");
                let name = format!("image.{ending}");
                self.composer.attach(&name, image.bytes.clone());
                found = true;
            }
        }
        found
    }

    fn pick_files(&self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let _ = this.update(cx, |this, _| this.attach_files(&paths));
            }
        })
        .detach();
    }

    fn show_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| EmojiPicker::new(self.account, window, cx));
        let picked = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            this.picker = None;
            match event {
                PickerEvent::Picked(name) => {
                    core(cx).emoji_picked(this.account, name);
                    this.insert(&format!(":{name}: "), window, cx);
                }
                PickerEvent::Close => this.focus_handle(cx).focus(window, cx),
            }
            cx.notify();
        });
        EmojiPicker::focus_later(&view, window, cx);
        self.picker = Some((view, picked));
        cx.notify();
    }

    fn find_placeholder(&self, cx: &App) -> String {
        let target = self.state.as_ref().map(|state| &state.target);
        let title = target.and_then(|target| core(cx).title(self.account, target).ok());
        match title {
            None => "Message".into(),
            Some(title) if title.is_direct => format!("Message {}", title.name),
            Some(title) => {
                let is_thread = matches!(target, Some(TimelineTarget::NewThread { .. }));
                match is_thread || title.topic.is_some() {
                    true => "Reply in thread".into(),
                    false => format!("Message #{}", title.name),
                }
            }
        }
    }

    fn completion_list(&self, found: &Completions, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let row = |(index, row): (usize, &Completion)| {
            let (picture, name, detail) = describe(self.account, &row.kind);
            let label = match detail.is_empty() {
                true => name.clone(),
                false => format!("{name}, {detail}"),
            };
            h_flex()
                .id(("completion", index))
                .test_support()
                .role(Role::ListBoxOption)
                .aria_label(label)
                .aria_selected(index == self.chosen)
                .h(px(30.))
                .px_3()
                .gap_2()
                .rounded(px(4.))
                .cursor_pointer()
                .when(index == self.chosen, |row| row.bg(theme.accent))
                .hover(|style| style.bg(theme.accent))
                .child(picture)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(detail),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.accept(index, window, cx)))
        };
        // keeps the chosen one in view without a scroll position of its own
        let shown = 8;
        let first = (self.chosen + 1).saturating_sub(shown);
        let rows = found.rows.iter().enumerate().skip(first).take(shown);
        v_flex()
            .id("completions")
            .test_support()
            .role(Role::ListBox)
            .aria_label("Suggestions")
            .occlude()
            .absolute()
            .bottom_full()
            .left_5()
            .right_5()
            .mb_1()
            .p_1()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_md()
            .children(rows.map(row))
    }

    fn attachment(&self, file: &Attachment, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (state, failed) = match &file.state {
            AttachmentState::Uploading { percent } => (format!("{percent}%"), false),
            AttachmentState::Done { .. } => (String::new(), false),
            AttachmentState::Failed(e) => (e.message(), true),
        };
        let id = file.id;
        h_flex()
            .id(("attachment", id))
            .test_support()
            .role(Role::Group)
            .aria_label(format!("{} {state}", file.name).trim_end().to_owned())
            .max_w(px(360.))
            .h(px(30.))
            .pl_2()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(if failed { theme.danger } else { theme.border })
            .child(Icon::new(IconName::File).small())
            .child(div().min_w_0().truncate().child(file.name.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(match failed {
                        true => theme.danger,
                        false => theme.muted_foreground,
                    })
                    .child(state),
            )
            .child(
                Button::new(("remove-attachment", id))
                    .ghost()
                    .small()
                    .icon(IconName::Close)
                    .accessibility_label(format!("Remove {}", file.name))
                    .on_click(
                        cx.listener(move |this, _, _, _| this.composer.remove_attachment(id)),
                    ),
            )
    }

    fn buttons(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let button = |id: &'static str, icon: IconName, label: &'static str| {
            let button = Button::new(id).ghost().small().icon(icon);
            button.accessibility_label(label).tooltip(label)
        };
        let format = |id, icon, label, format| {
            let toggle = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.format(format, window, cx);
            });
            button(id, icon, label).on_click(toggle)
        };
        let view = self.picker.as_ref().map(|(view, _)| view.clone());
        let emoji = Popover::new("composer-picker")
            .anchor(Anchor::BottomLeft)
            .open(view.is_some())
            .on_open_change(cx.listener(|this, open, window, cx| match open {
                true => this.show_picker(window, cx),
                false => {
                    this.picker = None;
                    cx.notify();
                }
            }))
            .trigger(button(
                "composer-emoji",
                IconName::FaceSlightlySmilingPlus,
                "Emoji",
            ))
            .when_some(view, |popover, view| {
                popover.content(move |_, _, _| view.clone())
            });
        let can_send = self.state.as_ref().is_some_and(|s| s.blocked.is_none());
        let can_send = can_send && !self.is_scheduling;
        h_flex()
            .gap_1()
            .child(
                button("attach", IconName::Plus, "Attach files")
                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
            )
            .child(emoji)
            .child(
                button("mention", IconName::AtSign, "Mention someone")
                    .on_click(cx.listener(|this, _, window, cx| this.mention(window, cx))),
            )
            .child(div().w(px(1.)).h(px(16.)).mx_1().bg(cx.theme().border))
            .child(format("bold", IconName::Bold, "Bold", Format::Bold))
            .child(format("italic", IconName::Italic, "Italic", Format::Italic))
            .child(format(
                "strike",
                IconName::Strikethrough,
                "Strikethrough",
                Format::Strike,
            ))
            .child(format("code", IconName::Code, "Code", Format::Code))
            .child(div().flex_1())
            .child(self.schedule_button(can_send, cx))
            .child(
                Button::new("send")
                    .primary()
                    .small()
                    .icon(IconName::SendHorizontal)
                    .accessibility_label("Send")
                    .disabled(!can_send)
                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
            )
    }
}

/// Picture, name and what tells it from others.
fn describe(account: i64, kind: &CompletionKind) -> (AnyElement, String, String) {
    let icon = |icon: IconName| Icon::new(icon).small().into_any_element();
    match kind {
        CompletionKind::Person {
            name,
            avatar_url,
            is_bot,
            ..
        } => (
            div()
                .size(px(20.))
                .child(Picture::new(account, avatar_url.clone()).round(px(4.)))
                .into_any_element(),
            name.clone(),
            if *is_bot { "Bot" } else { "" }.into(),
        ),
        CompletionKind::Group { name, description } => {
            (icon(IconName::AtSign), name.clone(), description.clone())
        }
        CompletionKind::Channelwide => (
            icon(IconName::AtSign),
            "channel".into(),
            "Everyone who can read this".into(),
        ),
        CompletionKind::Topicwide => (
            icon(IconName::AtSign),
            "here".into(),
            "Everyone who took part in this topic".into(),
        ),
        CompletionKind::Channel {
            name,
            is_private,
            is_joined,
            ..
        } => (
            icon(if *is_private {
                IconName::Lock
            } else {
                IconName::Hash
            }),
            name.clone(),
            if *is_joined { "" } else { "Not joined" }.into(),
        ),
        CompletionKind::Emoji {
            name,
            emoji,
            image_url,
        } => (
            emoji_image(account, emoji.as_deref(), image_url.as_deref(), px(20.))
                .into_any_element(),
            format!(":{name}:"),
            String::new(),
        ),
        CompletionKind::Command { name } => {
            (div().into_any_element(), format!("/{name}"), String::new())
        }
    }
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placeholder = self.find_placeholder(cx);
        if *self.placeholder != placeholder {
            self.placeholder = placeholder.clone().into();
            self.input.update(cx, |input, cx| {
                input.set_placeholder(placeholder.clone(), window, cx);
            });
        }
        let has_focus = self.focus_handle(cx).is_focused(window);
        let completions = self.completions.as_ref().filter(|_| has_focus);
        let list = completions.map(|found| self.completion_list(found, cx));
        let state = self.state.as_ref();
        let files = state
            .map(|state| &state.attachments[..])
            .unwrap_or_default();
        let problem = state.and_then(|state| state.blocked.as_ref()?.message());
        let this = cx.weak_entity();
        let theme = cx.theme();
        let field = Textarea::new(&self.input)
            .appearance(false)
            .aria_label(placeholder)
            .on_paste(move |item, _, cx| {
                let this = this.upgrade();
                this.is_some_and(|this| this.read(cx).paste(item))
            });
        let context = match list {
            Some(_) => "Composer Completing",
            // the picker has a text field and arrow keys of its own
            None if self.picker.is_none() && self.input.read(cx).value().is_empty() => {
                "Composer Empty"
            }
            None => "Composer",
        };
        v_flex()
            .id("composer")
            .test_support()
            .role(Role::Group)
            .aria_label("Write a message")
            .key_context(context)
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(-1, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(1, cx)))
            .on_action(cx.listener(|this, _: &Accept, window, cx| {
                this.accept(this.chosen, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.dismiss(cx)))
            .on_action(cx.listener(|_, _: &EditLast, _, cx| cx.emit(ComposerEvent::EditLast)))
            // the text field passes on only those that do not make a line
            .on_action(cx.listener(|this, _: &Enter, window, cx| this.send(window, cx)))
            .on_action(cx.listener(|this, _: &Bold, window, cx| {
                this.format(Format::Bold, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Italic, window, cx| {
                this.format(Format::Italic, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Strike, window, cx| {
                this.format(Format::Strike, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Code, window, cx| {
                this.format(Format::Code, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Upload, _, cx| this.pick_files(cx)))
            // both close the open undo step
            .capture_action(cx.listener(|this, _: &Undo, window, cx| {
                cx.defer_in(window, |this, _, cx| this.new_undo_step(cx));
                this.pause = Task::ready(());
            }))
            .capture_action(cx.listener(|this, _: &Redo, window, cx| {
                cx.defer_in(window, |this, _, cx| this.new_undo_step(cx));
                this.pause = Task::ready(());
            }))
            .relative()
            .flex_none()
            .px_5()
            .pb_4()
            .children(list)
            .child(
                v_flex()
                    .id("composer-box")
                    .test_support()
                    .p_2()
                    .gap_1()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if has_focus { theme.ring } else { theme.border })
                    .drag_over::<ExternalPaths>(|style, _, _, cx| {
                        style.border_color(cx.theme().link).bg(cx.theme().accent)
                    })
                    // after typing, GPUI hovers nothing until the mouse moves, and a file
                    // dragged in from outside does not count as that
                    .on_drag_move::<ExternalPaths>(|drag, window, cx| {
                        if window.last_input_was_keyboard() {
                            let moved = PlatformInput::MouseMove(drag.event.clone());
                            window.defer(cx, |window, cx| {
                                window.dispatch_event(moved, cx);
                            });
                        }
                    })
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                        this.attach_files(paths.paths());
                        this.focus_handle(cx).focus(window, cx);
                    }))
                    .when(!files.is_empty(), |div| {
                        let files = files.iter().map(|file| self.attachment(file, cx));
                        div.child(h_flex().flex_wrap().gap_2().children(files))
                    })
                    .child(field)
                    .children(problem.map(|text| {
                        div()
                            .id("composer-problem")
                            .test_support()
                            .role(Role::Status)
                            .aria_label(text.clone())
                            .px_2()
                            .text_size(px(13.))
                            .text_color(theme.danger)
                            .child(text)
                    }))
                    .child(self.buttons(cx)),
            )
            .when(
                state.is_some_and(|state| state.can_copy_to_channel),
                |view| {
                    let toggle = cx.listener(|this, checked: &bool, _, cx| {
                        this.also_in_channel = *checked;
                        cx.notify();
                    });
                    view.child(
                        div().pt_2().child(
                            Checkbox::new("also-in-channel")
                                .small()
                                .label("Also send to channel")
                                .checked(self.also_in_channel)
                                .on_change(toggle),
                        ),
                    )
                },
            )
    }
}
