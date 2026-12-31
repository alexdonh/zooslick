//! Where messages are written.

mod snippets;
mod widgets;

use std::{cell::Cell, collections::HashSet, path::PathBuf, rc::Rc, time::Duration};

use gpui_kit::{
    base::{ResizeHandleContext, ResizeHandleState},
    component::{
        ActiveTheme, Disableable, ElementExt, Icon, InteractiveElementExt, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Enter, InputEvent, Redo, Textarea, TextareaState, Undo},
        menu::DropdownMenu,
        popover::Popover,
        resizable::{HandleEdge, resize_handle},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    GifProvider, Result,
    content::Block,
    gif_markdown,
    vm::{
        self, Attachment, AttachmentState, Completion, CompletionKind, Completions, ComposerState,
        Format, TimelineTarget, global_time, html_to_markdown, link_over_selection, toggle_format,
    },
};

pub use crate::platform::HTML_METADATA_PREFIX;

use crate::{
    accounts::Accounts,
    content::{ContentEvent, Handler, message_content},
    core,
    emoji_picker::{EmojiPicker, PickerEvent, emoji_image},
    gif_picker::{GifPicker, GifPickerEvent},
    icons::IconName,
    image_loader::Picture,
    key, log_error,
    message_card::day_and_time,
    platform::clipboard_html,
    settings::Settings,
    when::{pick_time, time_menu},
};
use snippets::Snippets;
use widgets::{PollDialog, TodoDialog};

actions!(
    composer,
    [
        Previous,
        Next,
        Accept,
        Dismiss,
        ClosePreview,
        EditLast,
        Bold,
        Italic,
        Strike,
        Code,
        Upload
    ]
);

/// While completions are shown.
const COMPLETING: &str = "Completing > Input";
const PREVIEWING: &str = "Previewing";
/// Typing after a pause this long is a new step to undo.
const PAUSE: Duration = Duration::from_millis(400);
const COMPOSER_HEIGHT: &str = "composer_height";
const MIN_HEIGHT: Pixels = px(48.);

pub(crate) fn init(cx: &mut App) {
    // after those of the text field, so that ours win
    let keys = [
        key("up", Previous, Some(COMPLETING), cx),
        key("down", Next, Some(COMPLETING), cx),
        key("enter", Accept, Some(COMPLETING), cx),
        key("tab", Accept, Some(COMPLETING), cx),
        key("escape", Dismiss, Some(COMPLETING), cx),
        key("escape", ClosePreview, Some(PREVIEWING), cx),
    ];
    cx.bind_keys(keys);
}

pub enum ComposerEvent {
    /// A message is on its way.
    Sent,
    /// The person wants to change what they wrote last.
    EditLast,
}

enum Preview {
    Loading,
    Ready(Vec<Block>),
    Failed(String),
}

#[derive(Clone)]
struct ResizeComposer(EntityId);

impl Render for ResizeComposer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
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
    gif_picker: Option<(Entity<GifPicker>, Subscription)>,
    /// Rendered view of what would be sent now, when toggled on.
    preview: Option<Preview>,
    preview_task: Task<()>,
    open_spoilers: HashSet<SharedString>,
    /// Dragged height of the text area, or `None` to grow with the text.
    height: Option<Pixels>,
    /// Last painted height of the text area, so a drag starts from where it is.
    area_height: Rc<Cell<Pixels>>,
    /// Pointer y and area height at the start of a drag.
    drag_start: Option<(Pixels, Pixels)>,
    /// The server does not have the message yet that it sends later.
    is_scheduling: bool,
    /// Creating a video call link on the server.
    is_calling: bool,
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
        let height = saved_height(cx);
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
                gif_picker: None,
                preview: None,
                preview_task: Task::ready(()),
                open_spoilers: HashSet::new(),
                height,
                area_height: Rc::new(Cell::new(MIN_HEIGHT)),
                drag_start: None,
                is_scheduling: false,
                is_calling: false,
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
        self.close_preview(window, cx);
        self.new_undo_step(cx);
        self.complete(cx);
    }

    /// Puts a text back that was not sent.
    pub fn restore(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_preview(window, cx);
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
        let found = match has_selection || self.preview.is_some() {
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
        if self.preview.is_some() {
            self.close_preview(window, cx);
        }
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

    fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.is_some() {
            self.close_preview(window, cx);
            self.focus_handle(cx).focus(window, cx);
            return;
        }
        self.completions = None;
        self.open_spoilers.clear();
        self.preview = Some(Preview::Loading);
        let render = self.composer.preview();
        self.preview_task = cx.spawn(async move |this, cx| {
            let rendered = render.await;
            let _ = this.update(cx, |this, cx| {
                if this.preview.is_some() {
                    this.preview = Some(match rendered {
                        Ok(blocks) => Preview::Ready(blocks),
                        Err(e) => Preview::Failed(e.message()),
                    });
                    cx.notify();
                }
            });
        });
        cx.notify();
    }

    fn close_preview(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.take().is_some() {
            self.preview_task = Task::ready(());
            self.open_spoilers.clear();
            cx.notify();
        }
    }

    fn open_time_picker(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        pick_time(
            "Insert global time",
            true,
            move |at, window, cx| {
                let tag = format!("{} ", global_time(at));
                let _ = this.update(cx, |this, cx| this.insert(&tag, window, cx));
            },
            window,
            cx,
        );
    }

    fn open_snippets(&self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let value = input.value();
        let range = input.selected_range();
        let draft = match range.is_empty() {
            false => value[range].to_owned(),
            true => value.to_string(),
        };
        let this = cx.weak_entity();
        Snippets::show(
            self.account,
            draft,
            move |content, window, cx| {
                let _ = this.update(cx, |this, cx| this.insert(&content, window, cx));
            },
            window,
            cx,
        );
    }

    fn open_poll(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        PollDialog::show(
            move |markdown, window, cx| {
                let _ = this.update(cx, |this, cx| this.send_widget(&markdown, window, cx));
            },
            window,
            cx,
        );
    }

    fn open_todo(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        TodoDialog::show(
            move |markdown, window, cx| {
                let _ = this.update(cx, |this, cx| this.send_widget(&markdown, window, cx));
            },
            window,
            cx,
        );
    }

    fn send_widget(&mut self, markdown: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.composer.send_text(markdown, self.also_in_channel) {
            Ok(true) => {
                cx.emit(ComposerEvent::Sent);
                self.focus_handle(cx).focus(window, cx);
            }
            Ok(false) => {}
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    fn start_call(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_calling {
            return;
        }
        let room_name = self
            .state
            .as_ref()
            .and_then(|s| core(cx).title(self.account, &s.target).ok())
            .map(|t| match t.topic {
                Some(topic) => format!("{} > {topic}", t.name),
                None => t.name,
            })
            .unwrap_or_default();
        self.is_calling = true;
        let (core, account) = (core(cx), self.account);
        cx.spawn_in(window, async move |this, cx| {
            let result = core.create_call(account, room_name).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_calling = false;
                match result {
                    Ok(call) => {
                        let (text, cursor) = this.cursor(cx);
                        let needs_nl =
                            !text[..cursor].is_empty() && !text[..cursor].ends_with('\n');
                        let insert = match needs_nl {
                            true => format!("\n{}\n", call.markdown),
                            false => format!("{}\n", call.markdown),
                        };
                        this.insert(&insert, window, cx);
                        cx.open_url(&call.url);
                    }
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn begin_resize(&mut self, y: Pixels) {
        let current = self.height.unwrap_or_else(|| self.area_height.get());
        self.drag_start = Some((y, current.max(MIN_HEIGHT)));
    }

    fn resize_to(&mut self, y: Pixels, window: &Window, cx: &mut Context<Self>) {
        let Some((start_y, start_height)) = self.drag_start else {
            return;
        };
        let max_height = (window.viewport_size().height * 0.5).max(px(160.));
        let height = (start_height + (start_y - y)).clamp(MIN_HEIGHT, max_height);
        self.height = Some(height);
        log_error(core(cx).set_setting(COMPOSER_HEIGHT, &f32::from(height).to_string()));
        cx.notify();
    }

    fn reset_height(&mut self, cx: &mut Context<Self>) {
        self.height = None;
        self.drag_start = None;
        log_error(core(cx).set_setting(COMPOSER_HEIGHT, ""));
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_scheduling {
            return;
        }
        match self.composer.send(self.also_in_channel) {
            Ok(true) => {
                cx.emit(ComposerEvent::Sent);
                self.also_in_channel = false;
                self.close_preview(window, cx);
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

    /// Whether the paste was handled here instead of inserting plain text.
    fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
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
        if let Some(html) = clipboard_html(item)
            && let Some(markdown) = html_to_markdown(&html)
        {
            self.insert(&markdown, window, cx);
            return true;
        }
        if let Some(plain) = item.text().filter(|text| !text.is_empty()) {
            let input = self.input.read(cx);
            let (text, range) = (input.value(), input.selected_range());
            if let Some(edit) = link_over_selection(&text, range.start, range.end, &plain) {
                self.replace(edit.start..edit.end, &edit.insert, window, cx);
                return true;
            }
            // office programs add a picture of the text; keep plain text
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

    fn show_gif_picker(
        &mut self,
        providers: Vec<GifProvider>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| GifPicker::new(self.account, providers, window, cx));
        let picked = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            this.gif_picker = None;
            match event {
                GifPickerEvent::Picked(url) => {
                    let (text, cursor) = this.cursor(cx);
                    let needs_nl = !text[..cursor].is_empty() && !text[..cursor].ends_with('\n');
                    let markdown = gif_markdown(url);
                    let insert = match needs_nl {
                        true => format!("\n{markdown}\n"),
                        false => format!("{markdown}\n"),
                    };
                    this.insert(&insert, window, cx);
                }
                GifPickerEvent::Close => this.focus_handle(cx).focus(window, cx),
            }
            cx.notify();
        });
        GifPicker::focus_later(&view, window, cx);
        self.gif_picker = Some((view, picked));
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

    fn format_bar(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let disabled = self.preview.is_some();
        let sep = || div().w(px(1.)).h(px(14.)).mx_0p5().bg(cx.theme().border);
        let format = |id: &'static str, icon: IconName, label: &'static str, kind: Format| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(icon)
                .accessibility_label(label)
                .tooltip(label)
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.format(kind, window, cx);
                }))
        };
        h_flex()
            .flex_wrap()
            .gap_0p5()
            .pb_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(format("bold", IconName::Bold, "Bold", Format::Bold))
            .child(format("italic", IconName::Italic, "Italic", Format::Italic))
            .child(format(
                "strike",
                IconName::Strikethrough,
                "Strikethrough",
                Format::Strike,
            ))
            .child(sep())
            .child(format("link", IconName::Link, "Link", Format::Link))
            .child(format(
                "numbered-list",
                IconName::ListOrdered,
                "Numbered list",
                Format::NumberedList,
            ))
            .child(format(
                "bullet-list",
                IconName::List,
                "Bulleted list",
                Format::BulletList,
            ))
            .child(sep())
            .child(format("quote", IconName::TextQuote, "Quote", Format::Quote))
            .child(format("code", IconName::Code, "Code", Format::Code))
            .child(format(
                "code-block",
                IconName::SquareCode,
                "Code block",
                Format::CodeBlock,
            ))
            .child(format(
                "spoiler",
                IconName::EyeOff,
                "Spoiler",
                Format::Spoiler,
            ))
    }

    fn preview_box(&self, preview: &Preview, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let this = cx.weak_entity();
        let handler: Handler = Rc::new(move |event, _, cx| {
            if let ContentEvent::ToggleSpoiler(key) = event {
                let _ = this.update(cx, |this, cx| {
                    if !this.open_spoilers.remove(&key) {
                        this.open_spoilers.insert(key);
                    }
                    cx.notify();
                });
            }
        });
        let inner = match preview {
            Preview::Loading => div()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child("Rendering preview…")
                .into_any_element(),
            Preview::Failed(reason) => div()
                .text_size(px(13.))
                .text_color(theme.danger)
                .child(reason.clone())
                .into_any_element(),
            Preview::Ready(blocks) if blocks.is_empty() => div()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child("Nothing to preview.")
                .into_any_element(),
            Preview::Ready(blocks) => message_content(
                "composer-preview-content",
                blocks,
                Some(self.account),
                &self.open_spoilers,
                handler,
                cx,
            )
            .into_any_element(),
        };
        let box_el = div()
            .id("composer-preview")
            .test_support()
            .role(Role::Region)
            .aria_label("Message preview")
            .w_full()
            .min_h(MIN_HEIGHT)
            .max_h(px(280.))
            .when_some(self.height, |el, height| el.h(height).max_h(height))
            .overflow_y_scroll()
            .px_2()
            .py_1()
            .child(inner);
        box_el.into_any_element()
    }

    fn buttons(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let button = |id: &'static str, icon: IconName, label: &'static str| {
            let button = Button::new(id).ghost().small().icon(icon);
            button.accessibility_label(label).tooltip(label)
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
        let state = self.state.as_ref();
        let gif_providers = state.map(|s| s.gif_providers.clone()).unwrap_or_default();
        let gif = (!gif_providers.is_empty()).then(|| {
            let view = self.gif_picker.as_ref().map(|(view, _)| view.clone());
            Popover::new("composer-gif-picker")
                .anchor(Anchor::BottomLeft)
                .open(view.is_some())
                .on_open_change(cx.listener(move |this, open, window, cx| match open {
                    true => this.show_gif_picker(gif_providers.clone(), window, cx),
                    false => {
                        this.gif_picker = None;
                        cx.notify();
                    }
                }))
                .trigger(button("composer-gif", IconName::ImagePlay, "GIF"))
                .when_some(view, |popover, view| {
                    popover.content(move |_, _, _| view.clone())
                })
        });
        let can_send = state.is_some_and(|s| s.blocked.is_none()) && !self.is_scheduling;
        let can_write = state.is_some_and(|s| s.can_write);
        let call = state.and_then(|s| s.call_provider).map(|provider| {
            let tip = format!("Start a {} call", provider.name());
            Button::new("start-call")
                .ghost()
                .small()
                .icon(IconName::Video)
                .accessibility_label("Start a call")
                .tooltip(tip)
                .loading(self.is_calling)
                .disabled(!can_write || self.is_calling)
                .on_click(cx.listener(|this, _, window, cx| this.start_call(window, cx)))
        });
        let is_preview = self.preview.is_some();
        let preview_label = if is_preview {
            "Edit message"
        } else {
            "Preview"
        };
        let preview_btn = Button::new("composer-preview-toggle")
            .small()
            .map(|btn| match is_preview {
                true => btn.primary(),
                false => btn.ghost(),
            })
            .icon(IconName::Eye)
            .accessibility_label(preview_label)
            .tooltip(preview_label)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_preview(window, cx)));
        h_flex()
            .flex_wrap()
            .gap_1()
            .child(
                button("attach", IconName::Plus, "Attach files")
                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
            )
            .child(emoji)
            .children(gif)
            .child(
                button("mention", IconName::AtSign, "Mention someone")
                    .on_click(cx.listener(|this, _, window, cx| this.mention(window, cx))),
            )
            .child(
                button("insert-time", IconName::Clock, "Insert time")
                    .on_click(cx.listener(|this, _, window, cx| this.open_time_picker(window, cx))),
            )
            .child(
                button("snippets", IconName::StickyNote, "Saved snippets")
                    .on_click(cx.listener(|this, _, window, cx| this.open_snippets(window, cx))),
            )
            .child(
                button("poll", IconName::ChartBar, "Create a poll")
                    .disabled(!can_write)
                    .on_click(cx.listener(|this, _, window, cx| this.open_poll(window, cx))),
            )
            .child(
                button("todo", IconName::ListTodo, "Create a to-do list")
                    .disabled(!can_write)
                    .on_click(cx.listener(|this, _, window, cx| this.open_todo(window, cx))),
            )
            .children(call)
            .child(preview_btn)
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

fn saved_height(cx: &App) -> Option<Pixels> {
    let saved = core(cx).setting(COMPOSER_HEIGHT).ok().flatten()?;
    let height: f32 = saved.parse().ok()?;
    (height >= f32::from(MIN_HEIGHT)).then_some(px(height))
}

/// Leaves the composer's own border alone while idle, and shows a pill while hovered or dragged.
fn resize_pill(handle: &ResizeHandleContext, _: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (width, opacity) = match handle.state() {
        ResizeHandleState::Idle => return Some(div().into_any_element()),
        ResizeHandleState::Hovered => (px(24.), 0.45),
        ResizeHandleState::Pressed => (px(32.), 0.7),
        ResizeHandleState::Dragging => (px(44.), 0.9),
    };
    let pill = div()
        .h(px(3.))
        .w(width)
        .rounded_full()
        .bg(cx.theme().muted_foreground)
        .opacity(opacity);
    Some(
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(pill)
            .into_any_element(),
    )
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
            .when_some(self.height, |textarea, height| textarea.h(height))
            .on_paste(move |item, window, cx| {
                let Some(this) = this.upgrade() else {
                    return false;
                };
                this.update(cx, |this, cx| this.paste(item, window, cx))
            });
        let area_height = self.area_height.clone();
        let area = div()
            .w_full()
            .on_prepaint(move |bounds, _, _| area_height.set(bounds.size.height))
            .child(match &self.preview {
                Some(preview) => self.preview_box(preview, cx),
                None => field.into_any_element(),
            });
        let for_drag = cx.weak_entity();
        let handle = resize_handle("composer-resize", Axis::Vertical)
            .inside(HandleEdge::Leading)
            .with_appearance(Rc::new(resize_pill))
            .on_drag(
                ResizeComposer(cx.entity_id()),
                move |drag, _, window, cx| {
                    let y = window.mouse_position().y;
                    let _ = for_drag.update(cx, |this, _| this.begin_resize(y));
                    cx.new(|_| drag.clone())
                },
            )
            .on_double_click(cx.listener(|this, _, _, cx| this.reset_height(cx)));
        let context = match (&self.preview, &list) {
            (Some(_), _) => "Composer Previewing",
            (None, Some(_)) => "Composer Completing",
            // the picker has a text field and arrow keys of its own
            (None, None)
                if self.picker.is_none()
                    && self.gif_picker.is_none()
                    && self.input.read(cx).value().is_empty() =>
            {
                "Composer Empty"
            }
            (None, None) => "Composer",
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
            .on_action(cx.listener(|this, _: &ClosePreview, window, cx| {
                this.close_preview(window, cx);
                this.focus_handle(cx).focus(window, cx);
            }))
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
            .on_drag_move::<ResizeComposer>(cx.listener(
                |this, event: &DragMoveEvent<ResizeComposer>, window, cx| {
                    if event.drag(cx).0 == cx.entity_id() {
                        this.resize_to(event.event.position.y, window, cx);
                    }
                },
            ))
            .relative()
            .flex_none()
            .px_5()
            .pb_4()
            .children(list)
            .child(
                v_flex()
                    .id("composer-box")
                    .test_support()
                    .relative()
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
                    .child(handle)
                    .child(self.format_bar(cx))
                    .when(!files.is_empty(), |div| {
                        let files = files.iter().map(|file| self.attachment(file, cx));
                        div.child(h_flex().flex_wrap().gap_2().children(files))
                    })
                    .child(area)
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
