//! The messages of one conversation.

use std::{collections::HashSet, rc::Rc, sync::Arc};

use async_channel::Receiver;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable, WindowExt,
        button::{Button, ButtonRounded, ButtonVariant, ButtonVariants},
        h_flex,
        input::{InputEvent, TextareaState},
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
        spinner::Spinner,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Core, Result,
    content::local_day,
    vm::{
        self, Allowed, Completion, ListDiff, MoveOptions, Opening, Row, Timeline, TimelineStart,
        TimelineTarget, TimelineUpdate,
    },
};

use crate::{
    accounts::Accounts,
    content::ContentEvent,
    content::poll::PollInput,
    content::todo::TodoInput,
    core,
    dialog::{Open, follow},
    emoji_picker::{EmojiPicker, PickerEvent, watch_emoji},
    files::ConversationFilesView,
    icons::IconName,
    key,
    keymap::SearchHere,
    lightbox::{Lightbox, LightboxEvent},
    message_details::MessageDetails,
    message_dialogs::ChooseDay,
    people::ShowPerson,
    settings::Settings,
    threads_view::ThreadsView,
};

actions!(
    timeline,
    [
        Previous, Next, PageUp, PageDown, Newest, Reply, React, ToggleSave
    ]
);

const CONTEXT: &str = "Timeline";
/// Not while somebody types, as in the editor of a message.
const LETTERS: &str = "Timeline && !Input";
const QUICK_REACTIONS: u32 = 3;
/// Drawn ahead, so that older messages are asked for before the end is in view.
const OVERDRAW: Pixels = px(800.);
/// What stays in view above a message that the timeline opens at.
const ABOVE: Pixels = px(120.);

pub(crate) fn init(cx: &mut App) {
    let keys = [
        key("up", Previous, Some(CONTEXT), cx),
        key("down", Next, Some(CONTEXT), cx),
        key("pageup", PageUp, Some(CONTEXT), cx),
        key("pagedown", PageDown, Some(CONTEXT), cx),
        key("end", Newest, Some(CONTEXT), cx),
        key("r", Reply, Some(LETTERS), cx),
        key("e", React, Some(LETTERS), cx),
        key("+", React, Some(LETTERS), cx),
        key("s", ToggleSave, Some(LETTERS), cx),
    ];
    cx.bind_keys(keys);
}

pub enum TimelineEvent {
    /// The whole topic has another name or channel now.
    Moved(TimelineTarget),
    /// For the text field: a quote, or a message that was not sent.
    Write(String),
    /// A link leads there.
    Open(TimelineTarget, TimelineStart),
    /// To read or start the thread of a message.
    OpenThread(TimelineTarget),
    /// Move keyboard focus to the composer.
    FocusComposer,
    /// The threads or files tab takes the place of the messages, or the other way round.
    Tab,
    /// Open a message by id.
    OpenMessage(u64),
    /// Open the user's uploaded files.
    OpenMyFiles,
    /// Of the channel with this id.
    Details(u64),
}

pub(crate) enum TimelineTab {
    Messages,
    Threads(Entity<ThreadsView>, #[expect(dead_code)] Subscription),
    Files(
        Entity<ConversationFilesView>,
        #[expect(dead_code)] Subscription,
    ),
}

pub struct TimelineView {
    pub(crate) account: i64,
    target: TimelineTarget,
    /// Missing in tests that make up the rows.
    timeline: Option<Timeline>,
    pub(crate) rows: Vec<Row>,
    list: ListState,
    /// Where to go as soon as there are messages.
    start: Option<TimelineStart>,
    /// Go to the end as soon as the newest messages are there.
    to_newest: bool,
    /// The place of the rows is known only after they are drawn, so draw twice.
    has_moved: bool,
    /// A row that the list has to put below others that it did not measure yet.
    gap: Option<(usize, Pixels)>,
    typing: Vec<String>,
    /// The message under the mouse, or chosen with the keyboard: it shows its buttons.
    pub(crate) active: Option<u64>,
    /// The message with an open menu.
    pub(crate) menu: Option<u64>,
    pub(crate) picker: Option<Picker>,
    /// Emoji to react with in one click.
    pub(crate) quick: Vec<Completion>,
    pub(crate) editing: Option<Editing>,
    pub(crate) poll_input: Option<PollInput>,
    pub(crate) todo_input: Option<TodoInput>,
    /// Gets the focus back after editing.
    before_edit: Option<FocusHandle>,
    pub(crate) open_spoilers: HashSet<SharedString>,
    /// Messages of muted people that are shown anyway.
    pub(crate) revealed: HashSet<u64>,
    /// Messages that are too tall to show in full unasked.
    pub(crate) tall: HashSet<u64>,
    /// Those of them that are shown in full.
    pub(crate) expanded: HashSet<u64>,
    /// Go to this message as soon as it is there.
    wanted: Option<u64>,
    /// The message a link led to.
    pub(crate) linked: Option<u64>,
    /// Beside the channel, where a thread needs no title of its own.
    pub(crate) is_pane: bool,
    /// The thread was made with a quote.
    pub(crate) is_linked: bool,
    pub(crate) new_replies: u32,
    /// Saved messages, until the server answers.
    is_outdated: bool,
    /// Shown in place of the messages.
    pub(crate) tab: TimelineTab,
    lightbox: Option<(Entity<Lightbox>, Subscription)>,
    is_calling: bool,
    focus: FocusHandle,
    _tasks: [Task<()>; 2],
    _emoji: Task<()>,
    _changes: Task<()>,
    _activation: Subscription,
    _settings: Subscription,
}

pub(crate) struct Picker {
    pub message_id: u64,
    pub view: Entity<EmojiPicker>,
    _picked: Subscription,
}

pub(crate) struct Editing {
    pub message_id: u64,
    pub input: Entity<TextareaState>,
    pub saving: bool,
    before: SharedString,
    _events: Subscription,
}

impl EventEmitter<TimelineEvent> for TimelineView {}

impl TimelineView {
    /// Fails until the account is connected.
    pub fn open(
        account: i64,
        target: TimelineTarget,
        start: TimelineStart,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>> {
        let timeline = core(cx).timeline(account, target.clone(), start)?;
        Ok(cx.new(|cx| {
            let (updates, typing) = (timeline.updates(), timeline.typing());
            let mut this = Self::new(account, target, start, updates, typing, window, cx);
            this.timeline = Some(timeline);
            this.load_quick(cx);
            this._emoji = watch_emoji(account, cx, Self::load_quick);
            this._changes = follow(account, |_, cx| cx.notify(), cx);
            this
        }))
    }

    pub fn new(
        account: i64,
        target: TimelineTarget,
        start: TimelineStart,
        updates: Receiver<TimelineUpdate>,
        typing: Receiver<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let rows = cx.spawn(async move |this, cx| {
            while let Ok(update) = updates.recv().await {
                let apply = |this: &mut Self, cx: &mut Context<Self>| this.apply(update, cx);
                if this.update(cx, apply).is_err() {
                    break;
                }
            }
        });
        let names = cx.spawn(async move |this, cx| {
            while let Ok(names) = typing.recv().await {
                let update = |this: &mut Self, cx: &mut Context<Self>| {
                    this.typing = names;
                    cx.notify();
                };
                if this.update(cx, update).is_err() {
                    break;
                }
            }
        });
        let list = ListState::new(0, ListAlignment::Bottom, OVERDRAW);
        // a popup goes with its message, which may no longer be drawn
        let this = cx.weak_entity();
        list.set_scroll_handler(move |_, _, cx| {
            let this = this.clone();
            cx.defer(move |cx| {
                let _ = this.update(cx, |this, _| this.close_popups());
            });
        });
        Self {
            account,
            target,
            timeline: None,
            rows: vec![],
            list,
            start: Some(start),
            to_newest: false,
            has_moved: false,
            gap: None,
            typing: vec![],
            active: None,
            menu: None,
            picker: None,
            quick: vec![],
            editing: None,
            poll_input: None,
            todo_input: None,
            before_edit: None,
            open_spoilers: HashSet::new(),
            revealed: HashSet::new(),
            tall: HashSet::new(),
            expanded: HashSet::new(),
            wanted: None,
            linked: match start {
                TimelineStart::Message(id) => Some(id),
                _ => None,
            },
            is_pane: false,
            is_linked: false,
            new_replies: 0,
            is_outdated: false,
            tab: TimelineTab::Messages,
            lightbox: None,
            is_calling: false,
            focus: cx.focus_handle(),
            _tasks: [rows, names],
            _emoji: Task::ready(()),
            _changes: Task::ready(()),
            // messages in view become read when the person is back
            _activation: cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            _settings: cx.observe_global::<Settings>(|this: &mut Self, cx| {
                this.list.remeasure();
                cx.notify();
            }),
        }
    }

    pub(crate) fn shows_messages(&self) -> bool {
        matches!(self.tab, TimelineTab::Messages)
    }

    pub(crate) fn tab_focus(&self, cx: &App) -> Option<FocusHandle> {
        match &self.tab {
            TimelineTab::Messages => None,
            TimelineTab::Threads(view, _) => Some(view.focus_handle(cx)),
            TimelineTab::Files(view, _) => Some(view.focus_handle(cx)),
        }
    }

    pub fn target(&self) -> &TimelineTarget {
        &self.target
    }

    fn apply(&mut self, update: TimelineUpdate, cx: &mut Context<Self>) {
        let place = self.place();
        let mut sent = false;
        for diff in &update.diffs {
            match diff {
                ListDiff::Reset(items) => self.list.reset(items.len()),
                ListDiff::Insert { index, items } => {
                    let index = *index as usize;
                    self.list.splice(index..index, items.len());
                    sent |= items.iter().any(|row| matches!(row, Row::Outbox(_)));
                }
                ListDiff::Remove { index, count } => {
                    let index = *index as usize;
                    self.list.splice(index..index + *count as usize, 0);
                }
                ListDiff::Update { index, .. } => {
                    let index = *index as usize;
                    self.list.remeasure_items(index..index + 1);
                }
            }
        }
        vm::apply(&mut self.rows, update.diffs);
        if self
            .with_buttons()
            .is_some_and(|id| self.index(id).is_none())
        {
            self.close_popups();
        }
        self.is_linked = update.is_linked;
        self.new_replies = update.new_replies;
        let was_outdated = std::mem::replace(&mut self.is_outdated, update.is_outdated);
        if update.target != self.target {
            self.target = update.target.clone();
            cx.emit(TimelineEvent::Moved(update.target));
        }

        let has_newest = !matches!(self.rows.last(), Some(Row::LoadNewer { .. }));
        // saved messages leave the person where they are, until the real ones come
        let start = self.start.filter(|_| !(was_outdated && self.is_outdated));
        if let Some(start) = start {
            if self.rows.iter().any(|row| matches!(row, Row::Message(_))) {
                if !self.is_outdated {
                    self.start = None;
                }
                self.go_to_start(start);
                self.to_newest &= !has_newest;
            }
        } else if let Some(index) = self.wanted.and_then(|id| self.index(id)) {
            self.wanted = None;
            self.go_to(index, -ABOVE);
        } else if self.to_newest || sent {
            self.to_newest = !has_newest;
            self.list.scroll_to_end();
        } else if let Some((id, offset)) = place
            && let Some(index) = self.index(id)
        {
            self.go_to(index, offset);
        }
        self.has_moved = true;
        cx.notify();
    }

    /// The message that shows its buttons. An open menu keeps the mouse away from it.
    pub(crate) fn with_buttons(&self) -> Option<u64> {
        let picker = self.picker.as_ref().map(|picker| picker.message_id);
        self.menu.or(picker).or(self.active)
    }

    fn close_popups(&mut self) {
        self.menu = None;
        self.picker = None;
    }

    fn start_dm_call(&mut self, room_name: String, cx: &mut Context<Self>) {
        if self.is_calling {
            return;
        }
        self.is_calling = true;
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |this, cx| {
            let result = core.create_call(account, room_name).await;
            let _ = this.update(cx, |this, cx| {
                this.is_calling = false;
                match result {
                    Ok(call) => {
                        cx.emit(TimelineEvent::Write(call.markdown));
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

    /// The first message in view, and how far it is above the top edge; `None` at the end, where
    /// the list stays by itself.
    fn place(&self) -> Option<(u64, Pixels)> {
        if self.is_at_end() {
            return None;
        }
        let top = self.list.viewport_bounds().top();
        let first = self.list.logical_scroll_top().item_ix;
        let mut rows = self.rows.iter().enumerate().skip(first);
        rows.find_map(|(index, row)| match row {
            Row::Message(row) => {
                let bounds = self.list.bounds_for_item(index)?;
                Some((row.id, top - bounds.top()))
            }
            _ => None,
        })
    }

    pub(crate) fn index(&self, message_id: u64) -> Option<usize> {
        let is_it = |row: &Row| matches!(row, Row::Message(row) if row.id == message_id);
        self.rows.iter().position(is_it)
    }

    fn go_to_start(&mut self, start: TimelineStart) {
        let index = match start {
            TimelineStart::Newest => None,
            TimelineStart::FirstUnread => {
                let mut rows = self.rows.iter();
                rows.position(|row| matches!(row, Row::UnreadMarker))
            }
            TimelineStart::Message(id) => self.index(id),
        };
        match index {
            Some(index) => self.go_to(index, -ABOVE),
            None => self.list.scroll_to_end(),
        }
    }

    /// Puts a row at the top edge, or `offset` above it.
    fn go_to(&mut self, index: usize, offset: Pixels) {
        self.list.scroll_to(ListOffset {
            item_ix: index,
            offset_in_item: offset,
        });
        self.gap = (offset < px(0.)).then_some((index, offset));
    }

    /// Once the rows are in place.
    fn drawn(&mut self, cx: &mut Context<Self>) {
        // The list knows the heights of the rows above a message only after it drew them, and
        // leaves a gap until then.
        if let Some((index, offset)) = self.gap.take() {
            let top = self.list.logical_scroll_top();
            if (top.item_ix, top.offset_in_item) == (index, offset) {
                self.list.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
                self.list.scroll_by(offset);
            }
        }
        cx.notify();
    }

    fn is_at_end(&self) -> bool {
        let count = self.rows.len();
        if self.list.logical_scroll_top().item_ix >= count {
            return true;
        }
        let end = self.list.viewport_bounds().bottom() + px(1.);
        let last = self.list.bounds_for_item(count - 1);
        last.is_some_and(|last| last.bottom() <= end)
    }

    pub(crate) fn go_to_newest(&mut self, cx: &mut Context<Self>) {
        self.linked = None;
        self.wanted = None;
        // also before the first messages are here, which may be old ones
        let is_opening = self.start.is_some();
        if is_opening {
            self.start = Some(TimelineStart::Newest);
        }
        if is_opening || matches!(self.rows.last(), Some(Row::LoadNewer { .. })) {
            self.to_newest = true;
            if let Some(timeline) = &self.timeline {
                timeline.go_to_newest();
            }
        }
        self.list.scroll_to_end();
        self.has_moved = true;
        cx.notify();
    }

    /// To the first message since then, or for `None` to the very first one.
    pub(crate) fn jump_to(&self, time: Option<i64>, cx: &mut Context<Self>) {
        let (core, account, target) = (core(cx), self.account, self.target.clone());
        cx.spawn(async move |this, cx| {
            let found = core.message_at(account, &target, time).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(Some(id)) => this.go_to_message(id, cx),
                Ok(None) => {}
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
    }

    fn go_to_message(&mut self, id: u64, cx: &mut Context<Self>) {
        self.linked = Some(id);
        self.to_newest = false;
        match (self.index(id), &self.timeline) {
            (Some(index), _) => self.go_to(index, -ABOVE),
            (None, Some(timeline)) => {
                self.wanted = Some(id);
                timeline.go_to(id);
            }
            (None, None) => {}
        }
        self.has_moved = true;
        cx.notify();
    }

    /// To the next message in the list, with the keyboard.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let mut messages = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match row {
                Row::Message(row) => Some((i, row.id)),
                _ => None,
            });
        let active = self.active;
        let next = match (active.and_then(|id| self.index(id)), down) {
            (None, _) => messages.next_back(),
            (Some(at), true) => messages.find(|(i, _)| *i > at),
            (Some(at), false) => messages.rfind(|(i, _)| *i < at),
        };
        if let Some((index, id)) = next {
            self.active = Some(id);
            self.list.scroll_to_reveal_item(index);
        }
        cx.notify();
    }

    fn page(&mut self, down: bool, cx: &mut Context<Self>) {
        let height = self.list.viewport_bounds().size.height;
        // at the end, the list counts from its bottom edge
        let is_at_end = self.list.logical_scroll_top().item_ix >= self.rows.len();
        self.list.scroll_by(match (down, is_at_end) {
            (true, _) => height * 0.9,
            (false, false) => height * -0.9,
            (false, true) => height * -1.9,
        });
        self.has_moved = true;
        cx.notify();
    }

    fn active_or_last(&mut self) -> Option<u64> {
        if let Some(id) = self.active.filter(|id| self.index(*id).is_some()) {
            return Some(id);
        }
        let last = self.rows.iter().rev().find_map(|row| match row {
            Row::Message(row) => Some(row.id),
            _ => None,
        });
        if let Some(id) = last {
            self.active = Some(id);
        }
        last
    }

    fn reply_active(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_or_last()
            && self.thread(id).is_some()
        {
            self.open_thread(id, cx);
        } else {
            cx.emit(TimelineEvent::FocusComposer);
        }
    }

    fn react_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_or_last() {
            if let Some(index) = self.index(id) {
                self.list.scroll_to_reveal_item(index);
            }
            self.show_picker(id, window, cx);
        }
    }

    fn toggle_save_active(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_or_last()
            && let Some(row) = self.row_of(id)
        {
            let starred = !row.starred;
            self.star(id, starred, cx);
        }
    }

    /// Tells the core which messages the person sees.
    pub(crate) fn seen(&self, message_id: u64) {
        if let Some(timeline) = &self.timeline {
            timeline.seen([message_id]);
        }
    }

    /// Where to answer a message in a thread. `None` where that is not offered.
    pub(crate) fn thread(&self, message_id: u64) -> Option<TimelineTarget> {
        let is_channel =
            matches!(&self.target, TimelineTarget::Topic { topic, .. } if topic.is_empty());
        let timeline = self.timeline.as_ref().filter(|_| is_channel);
        timeline?.thread(message_id)
    }

    pub(crate) fn new_thread_name(&self) -> Option<String> {
        self.timeline.as_ref()?.new_thread_name()
    }

    pub(crate) fn allowed(&self, message_id: u64) -> Allowed {
        let timeline = self.timeline.as_ref();
        timeline.map_or(Allowed::default(), |timeline| timeline.allowed(message_id))
    }

    pub(crate) fn move_options(&self, message_id: u64) -> Option<MoveOptions> {
        self.timeline.as_ref()?.move_options(message_id)
    }

    /// Puts a message, or what is selected of it, into the text field.
    pub(crate) fn quote(&self, id: u64, selection: Option<String>, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |this, cx| {
            let quote = core.quote(account, id, selection).await;
            let _ = this.update(cx, |_, cx| match quote {
                Ok(text) => cx.emit(TimelineEvent::Write(text)),
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
    }

    /// Remembers whether a message has more than there is room for.
    pub(crate) fn measured(&mut self, id: u64, is_tall: bool, cx: &mut Context<Self>) {
        let has_changed = match is_tall {
            true => self.tall.insert(id),
            false => self.tall.remove(&id),
        };
        if has_changed {
            self.redraw(id, cx);
        }
    }

    /// Its height changes.
    pub(crate) fn redraw(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(index) = self.index(id) {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
    }

    /// Does something on the server and says when that fails.
    pub(crate) fn perform<F: Future<Output = Result<()>> + 'static>(
        &self,
        work: impl FnOnce(Arc<Core>, i64) -> F,
        cx: &mut App,
    ) {
        let work = work(core(cx), self.account);
        cx.spawn(async move |cx| {
            if let Err(e) = work.await {
                cx.update(|cx| Accounts::notify(&e, cx));
            }
        })
        .detach();
    }

    fn load_quick(&mut self, cx: &mut Context<Self>) {
        let most_used = core(cx).frequent_emoji(self.account, QUICK_REACTIONS);
        self.quick = most_used.unwrap_or_default();
        cx.notify();
    }

    pub(crate) fn react(&self, message_id: u64, name: String, cx: &mut App) {
        let work = async move |core: Arc<Core>, account| {
            core.add_reaction(account, message_id, name).await
        };
        self.perform(work, cx);
    }

    pub(crate) fn show_picker(
        &mut self,
        message_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| EmojiPicker::new(self.account, window, cx));
        let picked = cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
            if let PickerEvent::Picked(name) = event {
                this.react(message_id, name.clone(), cx);
            }
            this.picker = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        EmojiPicker::focus_later(&view, window, cx);
        self.picker = Some(Picker {
            message_id,
            view,
            _picked: picked,
        });
        cx.notify();
    }

    pub(crate) fn star(&self, message_id: u64, star: bool, cx: &mut App) {
        self.perform(
            async move |core, account| core.star_message(account, message_id, star).await,
            cx,
        );
    }

    pub(crate) fn mark_unread_from(&self, message_id: u64, cx: &mut App) {
        let target = self.target.clone();
        self.perform(
            async move |core, account| core.mark_unread_from(account, target, message_id).await,
            cx,
        );
    }

    pub(crate) fn copy_link(&self, message_id: u64, cx: &mut App) {
        match core(cx).message_link(self.account, &self.target, message_id) {
            Ok(link) => cx.write_to_clipboard(ClipboardItem::new_string(link)),
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    /// As it was written, so that it can be sent again.
    pub(crate) fn copy_text(&self, message_id: u64, cx: &mut App) {
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |cx| {
            let text = core.message_source(account, message_id).await;
            cx.update(|cx| match text {
                Ok(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
    }

    pub(crate) fn confirm_delete(&self, message_id: u64, window: &mut Window, cx: &mut App) {
        let (core, account) = (core(cx), self.account);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let core = core.clone();
            dialog
                .confirm()
                .title("Delete this message?")
                .description("It is deleted for everyone. This cannot be undone.")
                .ok_text("Delete")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let core = core.clone();
                    cx.spawn(async move |cx| {
                        if let Err(e) = core.delete_message(account, message_id).await {
                            cx.update(|cx| Accounts::notify(&e, cx));
                        }
                    })
                    .detach();
                    true
                })
        });
    }

    /// The last one that the person wrote here, if it can still be changed.
    pub(crate) fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = &self.editing {
            return editing
                .input
                .update(cx, |input, cx| input.focus(window, cx));
        }
        if matches!(self.rows.last(), Some(Row::LoadNewer { .. })) {
            return self.go_to_newest(cx);
        }
        let Some(timeline) = &self.timeline else {
            return;
        };
        let rows = self.rows.iter().enumerate().rev();
        // one that is still being sent is the last one, but cannot be changed yet
        let mut rows = rows.take_while(|(_, row)| !matches!(row, Row::Outbox(_)));
        let last = rows.find_map(|(index, row)| match row {
            Row::Message(row) if timeline.allowed(row.id).edit => Some((index, row.id)),
            _ => None,
        });
        if let Some((index, id)) = last {
            self.list.scroll_to_reveal_item(index);
            self.before_edit = window.focused(cx);
            self.edit(id, window, cx);
        }
    }

    pub(crate) fn edit(&self, message_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        cx.spawn_in(window, async move |this, cx| {
            let source = core.message_source(account, message_id).await;
            let _ = this.update_in(cx, |this, window, cx| match source {
                Ok(text) => this.start_edit(message_id, text.into(), window, cx),
                Err(e) => Accounts::notify(&e, cx),
            });
        })
        .detach();
    }

    pub fn start_edit(
        &mut self,
        message_id: u64,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 12)
                .submit_on_enter(true)
                .default_value(text.clone())
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.save_edit(window, cx);
            }
        });
        self.editing = Some(Editing {
            message_id,
            input,
            saving: false,
            before: text,
            _events: events,
        });
        if let Some(index) = self.index(message_id) {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
    }

    /// Whether there was something to cancel.
    pub(crate) fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_editing = self.editing.is_some();
        if is_editing {
            self.stop_edit(window, cx);
        }
        is_editing
    }

    pub(crate) fn stop_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        let before = self.before_edit.take();
        window.focus(before.as_ref().unwrap_or(&self.focus), cx);
        cx.notify();
    }

    pub(crate) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let text = editing.input.read(cx).value();
        // without text it would stay as an empty message, which is not what deleting does
        if editing.saving || text.trim().is_empty() {
            return;
        }
        if text == editing.before {
            return self.stop_edit(window, cx);
        }
        editing.saving = true;
        let (core, account, message_id) = (core(cx), self.account, editing.message_id);
        cx.spawn_in(window, async move |this, cx| {
            let result = core.edit_message(account, message_id, text.into()).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => this.stop_edit(window, cx),
                    Err(e) => {
                        // the text stays, to try again
                        if let Some(editing) = &mut this.editing {
                            editing.saving = false;
                        }
                        Accounts::notify(&e, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn content_event(
        &mut self,
        event: ContentEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ContentEvent::OpenLink(url) => self.follow(url, cx),
            ContentEvent::OpenImage(album) => {
                let account = Some(self.account);
                let lightbox = cx.new(|cx| Lightbox::new(account, album, window, cx));
                let events = cx.subscribe(&lightbox, |this, _, event, cx| {
                    match event {
                        LightboxEvent::OpenLink(url) => this.follow(url.clone(), cx),
                        LightboxEvent::Close => this.lightbox = None,
                    }
                    cx.notify();
                });
                self.lightbox = Some((lightbox, events));
            }
            ContentEvent::ToggleSpoiler(key) => {
                if !self.open_spoilers.remove(&key) {
                    self.open_spoilers.insert(key);
                }
            }
        }
        cx.notify();
    }

    /// For dialogs that can lead elsewhere.
    pub(crate) fn opener(&self, cx: &Context<Self>) -> Open {
        let this = cx.weak_entity();
        Rc::new(move |target, start, _, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(TimelineEvent::Open(target, start)));
        })
    }

    fn follow(&self, url: String, cx: &mut Context<Self>) {
        open_link(self.account, url, TimelineEvent::Open, cx);
    }

    fn row(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        match &self.rows[index] {
            Row::Loading => h_flex()
                .w_full()
                .h(px(40.))
                .justify_center()
                .child(Spinner::new())
                .into_any_element(),
            &Row::LoadOlder { failed, paused } if failed || paused => {
                ask_row("load-older", failed, Timeline::load_older, cx)
            }
            &Row::LoadNewer { failed, paused } if failed || paused => {
                ask_row("load-newer", failed, Timeline::load_newer, cx)
            }
            // drawn because it comes into view
            row @ (Row::LoadOlder { .. } | Row::LoadNewer { .. }) => {
                if let Some(timeline) = &self.timeline {
                    match row {
                        Row::LoadOlder { .. } => timeline.load_older(),
                        _ => timeline.load_newer(),
                    }
                }
                div().w_full().h(px(40.)).into_any_element()
            }
            Row::DateSeparator { timestamp } => {
                let day = local_day(*timestamp);
                let line = || div().flex_1().h(px(1.)).bg(theme.border);
                h_flex()
                    .id(("day", *timestamp as u64))
                    .test_support()
                    .role(Role::Splitter)
                    .aria_label(day.clone())
                    .w_full()
                    .px_5()
                    .py_2()
                    .gap_3()
                    .child(line())
                    .child(self.day_button(*timestamp, day, cx))
                    .child(line())
                    .into_any_element()
            }
            Row::UnreadMarker => h_flex()
                .id("unread-marker")
                .test_support()
                .role(Role::Splitter)
                .aria_label("New messages")
                .w_full()
                .px_5()
                .gap_2()
                .text_color(theme.danger)
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child(div().flex_1().h(px(1.)).bg(theme.danger))
                .child("New")
                .into_any_element(),
            Row::Message(row) => self.message(row, window, cx),
            Row::Outbox(row) => self.unsent(row, cx),
        }
    }

    /// Leads to other days.
    fn day_button(
        &self,
        timestamp: i64,
        day: String,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.entity();
        Button::new(("jump", timestamp as u64))
            .outline()
            .small()
            .rounded(ButtonRounded::Size(px(14.)))
            .label(day)
            .tooltip("Jump to another day")
            .dropdown_menu_with_anchor(Anchor::TopCenter, move |menu, _, _| {
                let item = |label: &'static str, days: Option<i64>| {
                    let this = this.clone();
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let time = days.map(|days| now() - days * 86_400);
                        this.update(cx, |this, cx| this.jump_to(time, cx));
                    })
                };
                let (newest, other) = (this.clone(), this.clone());
                menu.item(PopupMenuItem::new("Most recent").on_click(move |_, _, cx| {
                    newest.update(cx, |this, cx| this.go_to_newest(cx));
                }))
                .item(item("Last week", Some(7)))
                .item(item("Last month", Some(30)))
                .item(item("The very beginning", None))
                .separator()
                .item(
                    PopupMenuItem::new("Choose a day…")
                        .on_click(move |_, window, cx| ChooseDay::show(other.clone(), window, cx)),
                )
            })
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let channel = match self.target {
            TimelineTarget::Topic { channel_id, .. }
            | TimelineTarget::NewThread { channel_id, .. } => Some(channel_id),
            TimelineTarget::Dm { .. } => None,
        };
        let title = core(cx).title(self.account, &self.target).ok();
        let icon = title.as_ref().filter(|title| !title.is_direct);
        let icon = icon.map(|title| match title.is_private {
            true => IconName::Lock,
            false => IconName::Hash,
        });
        let person = title.as_ref().and_then(|title| title.person);
        let is_dm = matches!(self.target, TimelineTarget::Dm { .. });
        let call = is_dm
            .then(|| core(cx).call_provider(self.account).ok().flatten())
            .flatten();
        let summarize = match &self.target {
            TimelineTarget::Topic { channel_id, topic }
                if !topic.is_empty()
                    && core(cx).can_summarize_topics(self.account).unwrap_or(false) =>
            {
                Some((*channel_id, topic.clone()))
            }
            _ => None,
        };
        // what someone says in their status has the place of a topic
        let title = title.map(|title| (title.name, title.topic.or(title.status)));
        let (name, topic) = title.unwrap_or_default();
        let room_name = name.clone();
        let label = match &topic {
            Some(topic) => format!("{name}, {topic}"),
            None => name.clone(),
        };
        h_flex()
            .id("timeline-header")
            .test_support()
            .role(Role::Heading)
            .aria_label(label)
            .flex_none()
            .h(px(48.))
            .px_5()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .children(icon.map(|icon| Icon::new(icon).small()))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .children(topic),
            )
            .children(call.map(|provider| {
                let tip = format!("Start a {} call", provider.name());
                let room = room_name.clone();
                Button::new("dm-start-call")
                    .ghost()
                    .small()
                    .icon(IconName::Video)
                    .accessibility_label("Start a call")
                    .tooltip(tip)
                    .loading(self.is_calling)
                    .disabled(self.is_calling)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_dm_call(room.clone(), cx);
                    }))
            }))
            .children(summarize.map(|(channel_id, topic)| {
                Button::new("summarize-topic")
                    .ghost()
                    .small()
                    .icon(IconName::Sparkles)
                    .accessibility_label("Summarize thread")
                    .tooltip("Summarize thread")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        MessageDetails::summary(
                            this.account,
                            channel_id,
                            topic.clone(),
                            this.opener(cx),
                            window,
                            cx,
                        );
                    }))
            }))
            .children(person.map(|id| {
                Button::new("show-profile")
                    .ghost()
                    .small()
                    .icon(IconName::Info)
                    .accessibility_label("Profile")
                    .tooltip("Profile")
                    .on_click(move |_, window, cx| {
                        window.dispatch_action(Box::new(ShowPerson(id)), cx);
                    })
            }))
            .children(channel.map(|id| {
                Button::new("channel-details")
                    .ghost()
                    .small()
                    .icon(IconName::Info)
                    .accessibility_label("Channel details")
                    .tooltip("Channel details")
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(TimelineEvent::Details(id))))
            }))
            .child(
                Button::new("search-here")
                    .ghost()
                    .small()
                    .icon(IconName::Search)
                    .accessibility_label("Search this conversation")
                    .tooltip("Search this conversation")
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(SearchHere), cx)),
            )
    }

    /// Always there, so that the messages do not move when someone types.
    fn typing(&self, cx: &App) -> impl IntoElement + use<> {
        let text = match &self.typing[..] {
            [] => String::new(),
            [one] => format!("{one} is typing…"),
            [one, two] => format!("{one} and {two} are typing…"),
            _ => "Several people are typing…".into(),
        };
        div()
            .id("typing")
            .test_support()
            .role(Role::Status)
            .aria_label(text.clone())
            .flex_none()
            .h(px(22.))
            .px_5()
            .truncate()
            .text_size(px(12.))
            .text_color(cx.theme().muted_foreground)
            .child(text)
    }
}

/// In the browser, or with an event for the conversation it leads to.
pub(crate) fn open_link<V: EventEmitter<E>, E: 'static>(
    account: i64,
    url: String,
    event: fn(TimelineTarget, TimelineStart) -> E,
    cx: &mut Context<V>,
) {
    let core = core(cx);
    cx.spawn(async move |this, cx| {
        let opening = core.open_link(account, url).await;
        let _ = this.update(cx, |_, cx| match opening {
            Ok(Opening::Browser(url)) => cx.open_url(&url),
            Ok(Opening::File(path)) => open_file(&path, cx),
            Ok(Opening::Timeline { target, near }) => {
                let start = near.map_or(TimelineStart::FirstUnread, TimelineStart::Message);
                cx.emit(event(target, start));
            }
            Err(e) => Accounts::notify(&e, cx),
        });
    })
    .detach();
}

/// Videos play here where we can, all else in the player of the system.
fn open_file(path: &std::path::Path, cx: &mut App) {
    // ponytail: GPUI draws video frames on macOS only; Windows and Linux need a player library
    #[cfg(target_os = "macos")]
    if crate::video::open(path, cx) {
        return;
    }
    cx.open_with_system(path);
}

/// Seconds since 1970.
fn now() -> i64 {
    let now = std::time::UNIX_EPOCH.elapsed();
    now.map_or(0, |now| now.as_secs() as i64)
}

/// Loads only when the person asks.
fn ask_row(
    id: &'static str,
    failed: bool,
    load: fn(&Timeline),
    cx: &Context<TimelineView>,
) -> AnyElement {
    let (text, label) = if failed {
        ("Cannot load messages.", "Try again")
    } else {
        ("Only replies in threads here.", "Load more")
    };
    let retry = cx.listener(move |this, _, _, _| {
        if let Some(timeline) = &this.timeline {
            load(timeline);
        }
    });
    h_flex()
        .w_full()
        .h(px(40.))
        .justify_center()
        .gap_2()
        .child(text)
        .child(Button::new(id).small().label(label).on_click(retry))
        .into_any_element()
}

impl Focusable for TimelineView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TimelineView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.has_moved) {
            // runs after this frame
            cx.defer_in(window, |this, _, cx| this.drawn(cx));
        }
        let is_at_end =
            self.is_at_end() && !matches!(self.rows.last(), Some(Row::LoadNewer { .. }));
        let theme = cx.theme();
        let newest = div()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow_md()
            .child(
                Button::new("newest")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowDown)
                    .label("Jump to latest")
                    .on_click(cx.listener(|this, _, _, cx| this.go_to_newest(cx))),
            );
        let content = if self.rows.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .child("No messages yet.")
                .into_any_element()
        } else {
            let row = cx.processor(|this, index, window, cx| this.row(index, window, cx));
            list(self.list.clone(), row).size_full().into_any_element()
        };
        let view = v_flex()
            .id("timeline")
            .test_support()
            .key_context(CONTEXT)
            .role(Role::List)
            .aria_label("Messages")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.page(false, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.page(true, cx)))
            .on_action(cx.listener(|this, _: &Newest, _, cx| this.go_to_newest(cx)))
            .on_action(cx.listener(|this, _: &Reply, _, cx| this.reply_active(cx)))
            .on_action(cx.listener(|this, _: &React, window, cx| this.react_active(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSave, _, cx| this.toggle_save_active(cx)))
            .size_full()
            .children(self.lightbox.as_ref().map(|(lightbox, _)| lightbox.clone()))
            .when(!self.is_pane, |view| {
                view.child(self.header(cx))
                    .children(self.tabs(cx))
                    .children(self.new_replies_bar(cx))
            });
        match &self.tab {
            TimelineTab::Threads(threads, _) => {
                return view.child(div().flex_1().min_h_0().child(threads.clone()));
            }
            TimelineTab::Files(files, _) => {
                return view.child(div().flex_1().min_h_0().child(files.clone()));
            }
            TimelineTab::Messages => {}
        }
        let theme = cx.theme();
        let outdated = self.is_outdated.then(|| {
            let notice = "Saved messages, which may be outdated.";
            div()
                .id("outdated")
                .test_support()
                .role(Role::Status)
                .aria_label(notice)
                .flex_none()
                .px_5()
                .py_2()
                .text_size(px(13.))
                .bg(theme.muted)
                .child(notice)
        });
        view.children(outdated)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .vertical_scrollbar(&self.list)
                    .when(!is_at_end, |div| {
                        let place = h_flex().absolute().bottom_3().left_0().w_full();
                        div.child(place.justify_center().child(newest))
                    }),
            )
            .child(self.typing(cx))
    }
}
