//! Finds messages, in one conversation or everywhere.

use std::{collections::HashSet, rc::Rc};

use gpui_kit::{
    base::TextSelection,
    component::{
        ActiveTheme, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        menu::{DropdownMenu, PopupMenuItem},
        scroll::ScrollableElement,
        spinner::Spinner,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::vm::{
    SearchFilter, SearchFilterKind, SearchHit, SearchQuery, SwitcherRow, TimelineStart,
    TimelineTarget, search_filters, without_search_filter,
};

use crate::{
    accounts::Accounts,
    content::ContentEvent,
    core,
    icons::IconName,
    key,
    message_card::{Handler, message_card},
    settings::Settings,
    switcher::{Offer, Switcher},
    timeline::open_link,
};

actions!(search, [Previous, Next, Close]);

/// The filters that a click adds.
const KINDS: [(SearchFilterKind, &str, &str, IconName); 4] = [
    (
        SearchFilterKind::From,
        "filter-from",
        "From",
        IconName::User,
    ),
    (SearchFilterKind::In, "filter-in", "In", IconName::Hash),
    (
        SearchFilterKind::Has,
        "filter-has",
        "Has",
        IconName::Paperclip,
    ),
    (
        SearchFilterKind::Date,
        "filter-date",
        "Date",
        IconName::Calendar,
    ),
];

/// What the filters are for, and an example.
const FILTERS: [(&str, &str); 5] = [
    ("from:", "from:me or from:\"Full Name\""),
    ("in:", "in:#channel or in:@person"),
    ("has:", "has:link, has:file, has:image or has:reaction"),
    ("before:", "before:2026-12-24 or before:today"),
    ("after:", "after:2026-12-24 or after:yesterday"),
];

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        key("up", Previous, Some("Search > Input"), cx),
        key("down", Next, Some("Search > Input"), cx),
        key("escape", Close, Some("Search"), cx),
        key("escape", Close, Some("Search > Input"), cx),
    ]);
}

pub enum SearchEvent {
    Open(TimelineTarget, TimelineStart),
    Close,
}

enum State {
    /// Nothing was asked yet.
    New,
    Loading,
    Done,
    /// What is wrong, and whether trying again could help.
    Failed(SharedString, bool),
}

pub struct SearchView {
    account: i64,
    scope: Option<TimelineTarget>,
    input: Entity<InputState>,
    /// What `hits` are for.
    query: SearchQuery,
    hits: Vec<SearchHit>,
    next: Option<u64>,
    state: State,
    /// Where the arrow keys are.
    chosen: Option<usize>,
    list: ListState,
    open_spoilers: HashSet<SharedString>,
    /// What was asked before, the latest first.
    recents: Vec<String>,
    /// A new one takes the place of the old one, so that its answer cannot come later.
    _request: Task<()>,
    _input: Subscription,
    _settings: Subscription,
}

impl EventEmitter<SearchEvent> for SearchView {}

impl SearchView {
    pub fn new(
        account: i64,
        scope: Option<TimelineTarget>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search messages"));
        let events = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => {
                this.chosen = None;
                if this.input.read(cx).value().is_empty() {
                    this.search(cx);
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => match this.chosen {
                Some(index) => this.open(index, cx),
                None => this.search(cx),
            },
            _ => {}
        });
        Self {
            account,
            query: SearchQuery {
                text: String::new(),
                scope: scope.clone(),
            },
            scope,
            input,
            hits: vec![],
            next: None,
            state: State::New,
            chosen: None,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            _settings: cx.observe_global::<Settings>(|this: &mut Self, cx| {
                this.list.remeasure();
                cx.notify();
            }),
            open_spoilers: HashSet::new(),
            recents: core(cx).recent_searches(account).unwrap_or_default(),
            _request: Task::ready(()),
            _input: events,
        }
    }

    /// With the same words. `None` is everywhere.
    pub fn search_in(
        &mut self,
        scope: Option<TimelineTarget>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.focus_handle(cx).focus(window, cx);
        if self.scope != scope {
            self.scope = scope;
            self.search(cx);
        }
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.query = SearchQuery {
            text: self.input.read(cx).value().trim().to_owned(),
            scope: self.scope.clone(),
        };
        self.hits.clear();
        self.next = None;
        self.chosen = None;
        self.open_spoilers.clear();
        if self.query.text.is_empty() {
            self.state = State::New;
            self.recents = core(cx).recent_searches(self.account).unwrap_or_default();
            self._request = Task::ready(());
            self.count_rows();
            cx.notify();
        } else {
            self.load(cx);
        }
    }

    /// With another text.
    fn ask(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.input.focus_handle(cx).focus(window, cx);
        self.search(cx);
    }

    fn add(&mut self, filter: &SearchFilter, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        match core(cx).with_search_filter(self.account, &text, filter) {
            // ready for the next word
            Ok(text) => self.ask(text + " ", window, cx),
            Err(e) => Accounts::notify(&e, cx),
        }
    }

    /// For a person, or for a channel or person.
    fn pick(&mut self, kind: SearchFilterKind, window: &mut Window, cx: &mut Context<Self>) {
        fn is_person(row: &SwitcherRow) -> bool {
            matches!(row, SwitcherRow::Dm(row) if row.user_ids.len() == 1)
        }
        let is_from = kind == SearchFilterKind::From;
        let (title, offer) = match is_from {
            true => (
                "From",
                Offer {
                    placeholder: "Find a person",
                    prefix: "@",
                    is_wanted: is_person,
                },
            ),
            false => (
                "In",
                Offer {
                    placeholder: "Find a channel or person",
                    prefix: "",
                    is_wanted: |row| matches!(row, SwitcherRow::Channel(_)) || is_person(row),
                },
            ),
        };
        let this = cx.weak_entity();
        let add = move |target, window: &mut Window, cx: &mut App| {
            let filter = match target {
                TimelineTarget::Dm { user_ids } if is_from => match user_ids.first() {
                    Some(&user_id) => SearchFilter::From { user_id },
                    None => return,
                },
                target => SearchFilter::In { target },
            };
            let _ = this.update(cx, |this, cx| this.add(&filter, window, cx));
        };
        Switcher::show_only(self.account, title, offer, add, window, cx);
    }

    /// Adds a filter, or takes it away.
    fn filters(&self, cx: &Context<Self>) -> Div {
        let active = search_filters(&self.input.read(cx).value());
        let buttons = KINDS.map(|(kind, id, name, icon)| {
            let button = Button::new(id).small().label(name);
            if active.contains(&kind) {
                let remove = cx.listener(move |this, _, window, cx| {
                    let text = without_search_filter(&this.input.read(cx).value(), kind);
                    this.ask(text, window, cx);
                });
                return button
                    .primary()
                    .icon(IconName::Close)
                    .accessibility_label(format!("Remove the filter {name}"))
                    .on_click(remove)
                    .into_any_element();
            }
            let button = button.outline().icon(icon);
            let choices: Vec<(&str, SearchFilter)> = match kind {
                SearchFilterKind::From | SearchFilterKind::In => {
                    let pick = cx.listener(move |this, _, window, cx| this.pick(kind, window, cx));
                    return button.on_click(pick).into_any_element();
                }
                SearchFilterKind::Has => [
                    ("Link", "link"),
                    ("File", "file"),
                    ("Image", "image"),
                    ("Reaction", "reaction"),
                ]
                .map(|(name, what)| (name, SearchFilter::Has { what: what.into() }))
                .into(),
                SearchFilterKind::Date => [
                    ("Today", 1),
                    ("Past 7 days", 7),
                    ("Past 30 days", 30),
                    ("Past year", 365),
                ]
                .map(|(name, count)| (name, SearchFilter::Days { count }))
                .into(),
            };
            let this = cx.weak_entity();
            button
                .dropdown_menu(move |menu, _, _| {
                    choices.iter().fold(menu, |menu, (name, filter)| {
                        let (this, filter) = (this.clone(), filter.clone());
                        menu.item(PopupMenuItem::new(*name).on_click(move |_, window, cx| {
                            let _ = this.update(cx, |this, cx| this.add(&filter, window, cx));
                        }))
                    })
                })
                .into_any_element()
        });
        h_flex()
            .flex_none()
            .px_5()
            .py_2()
            .gap_2()
            .flex_wrap()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(buttons)
    }

    /// What was asked before, to ask it again.
    fn recents(&self, cx: &Context<Self>) -> Option<Div> {
        if self.recents.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let muted = theme.muted;
        let line = |(index, text): (usize, &String)| {
            let asked = text.clone();
            h_flex()
                .id(("recent-search", index))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Search again for {text}"))
                .tab_index(0)
                .w_full()
                .h(px(32.))
                .px_2()
                .gap_2()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(theme.foreground)
                .hover(move |style| style.bg(muted))
                .focus_visible(move |style| style.bg(muted))
                .child(
                    Icon::new(IconName::Clock)
                        .small()
                        .text_color(theme.muted_foreground),
                )
                .child(div().flex_1().min_w_0().truncate().child(text.clone()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask(asked.clone(), window, cx);
                }))
        };
        let clear = cx.listener(|this, _, window, cx| {
            if let Err(e) = core(cx).forget_searches(this.account) {
                Accounts::notify(&e, cx);
            }
            // the button goes away
            this.ask(String::new(), window, cx);
        });
        Some(
            v_flex()
                .w_full()
                .max_w(px(480.))
                .child(
                    h_flex()
                        .px_2()
                        .justify_between()
                        .child(div().font_weight(FontWeight::BOLD).child("Recent searches"))
                        .child(
                            Button::new("forget-searches")
                                .ghost()
                                .xsmall()
                                .label("Clear")
                                .on_click(clear),
                        ),
                )
                .children(self.recents.iter().enumerate().map(line)),
        )
    }

    /// The first page, or the next one.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.count_rows();
        let (core, account) = (core(cx), self.account);
        let (query, before) = (self.query.clone(), self.next);
        self._request = cx.spawn(async move |this, cx| {
            let page = core.search(account, &query, before).await;
            let _ = this.update(cx, |this, cx| {
                match page {
                    Ok(page) => {
                        this.hits.extend(page.hits);
                        this.next = page.next;
                        this.state = State::Done;
                    }
                    Err(e) => {
                        let is_mistake = matches!(e, zooslack_core::Error::Search(_));
                        this.state = State::Failed(e.message().into(), !is_mistake);
                    }
                }
                this.count_rows();
                cx.notify();
            });
        });
        cx.notify();
    }

    /// The button goes away, so the text field gets the focus.
    fn more(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.input.focus_handle(cx).focus(window, cx);
        self.load(cx);
    }

    fn has_end_row(&self) -> bool {
        !self.hits.is_empty() && (self.next.is_some() || !matches!(self.state, State::Done))
    }

    /// Rows are only added and removed at the end.
    fn count_rows(&mut self) {
        let count = self.hits.len() + usize::from(self.has_end_row());
        let old = self.list.item_count();
        // the last one may be another now
        match old.saturating_sub(1).min(count) {
            // splicing would keep the place, which is then after the new rows
            0 => self.list.reset(count),
            kept => self.list.splice(kept..old, count - kept),
        }
    }

    fn choose(&mut self, down: bool, cx: &mut Context<Self>) {
        let last = self.hits.len().checked_sub(1);
        let is_at_end = down && self.chosen.is_some() && self.chosen == last;
        if is_at_end && self.next.is_some() && !matches!(self.state, State::Loading) {
            return self.load(cx);
        }
        self.chosen = match (self.chosen, down) {
            (None, true) => last.map(|_| 0),
            (Some(i), true) => last.map(|last| (i + 1).min(last)),
            // back in the text field
            (chosen, false) => chosen.and_then(|i| i.checked_sub(1)),
        };
        if let Some(index) = self.chosen {
            self.list.scroll_to_reveal_item(index);
        }
        cx.notify();
    }

    fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(hit) = self.hits.get(index) {
            let start = TimelineStart::Message(hit.message_id);
            cx.emit(SearchEvent::Open(hit.target.clone(), start));
        }
    }

    fn content_event(&mut self, event: ContentEvent, cx: &mut Context<Self>) {
        match event {
            ContentEvent::OpenLink(url) => open_link(self.account, url, SearchEvent::Open, cx),
            // the click goes on to the message, which opens
            ContentEvent::OpenImage(_) => return,
            ContentEvent::ToggleSpoiler(key) => {
                if !self.open_spoilers.remove(&key) {
                    self.open_spoilers.insert(key);
                }
                self.list.remeasure();
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        match self.hits.get(index) {
            Some(hit) => self.hit(index, hit, cx).into_any_element(),
            None => self.end_row(cx).into_any_element(),
        }
    }

    fn end_row(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let place = h_flex().w_full().h(px(56.)).justify_center().gap_2();
        let (text, label) = match &self.state {
            State::Loading => return place.child(Spinner::new().small()),
            State::Failed(text, _) => (Some(text.clone()), "Try again"),
            _ => (None, "Load more"),
        };
        let more = Button::new("more-hits").small().label(label);
        place
            .children(text)
            .child(more.on_click(cx.listener(Self::more)))
    }

    fn hit(&self, index: usize, hit: &SearchHit, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let handler: Handler = Rc::new(move |event, _, cx| {
            this.update(cx, |this, cx| this.content_event(event, cx));
        });
        let is_chosen = self.chosen == Some(index);
        let spoilers = &self.open_spoilers;
        let card = message_card(self.account, hit, is_chosen, spoilers, &handler, cx).on_click(
            cx.listener(move |this, _, window, cx| {
                // the end of a drag that selects text is no click
                if !TextSelection::has_selection(window, cx) {
                    this.open(index, cx);
                }
            }),
        );
        div().w_full().px_5().pt_2().child(card)
    }

    fn scope(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let title = core(cx).title(self.account, self.scope.as_ref()?).ok()?;
        let name = match title.is_direct {
            true => title.name,
            false => format!("#{}", title.name),
        };
        let everywhere = cx.listener(|this, _, window, cx| this.search_in(None, window, cx));
        Some(
            h_flex()
                .id("search-scope")
                .test_support()
                .role(Role::Group)
                .aria_label(format!("Only in {name}"))
                .flex_none()
                .max_w(px(240.))
                .pl_2()
                .gap_1()
                .rounded(px(6.))
                .bg(cx.theme().muted)
                .child(div().min_w_0().truncate().child(format!("In {name}")))
                .child(
                    Button::new("search-everywhere")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .accessibility_label("Search everywhere")
                        .on_click(everywhere),
                ),
        )
    }

    /// In place of the list.
    fn message(&self, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let place = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .px_5()
            .text_color(muted);
        match &self.state {
            State::Loading => place.child(Spinner::new()),
            State::Failed(text, can_retry) => place
                .child(
                    div()
                        .id("search-problem")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(text.clone())
                        .child(text.clone()),
                )
                .when(*can_retry, |place| {
                    let again = Button::new("more-hits").small().label("Try again");
                    place.child(again.on_click(cx.listener(Self::more)))
                }),
            State::Done => place.child("Nothing found."),
            State::New => {
                let line = |(name, example): (&'static str, &'static str)| {
                    h_flex()
                        .gap_3()
                        .child(
                            div()
                                .w(px(64.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(cx.theme().foreground)
                                .child(name),
                        )
                        .child(example)
                };
                place
                    .children(self.recents(cx))
                    .child("Type words, then press Enter. Filters narrow it down:")
                    .child(v_flex().gap_1().children(FILTERS.map(line)))
            }
        }
    }
}

impl Focusable for SearchView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for SearchView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match self.hits.is_empty() {
            true => self.message(cx).into_any_element(),
            false => {
                let row = cx.processor(|this, index, _, cx| this.row(index, cx));
                list(self.list.clone(), row).size_full().into_any_element()
            }
        };
        v_flex()
            .id("search")
            .test_support()
            .key_context("Search")
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(SearchEvent::Close)))
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(48.))
                    .px_5()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .children(self.scope(cx))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.input)
                                .small()
                                .prefix(Icon::new(IconName::Search).small())
                                .aria_label("Search messages"),
                        ),
                    )
                    .child(
                        Button::new("close-search")
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .accessibility_label("Close search")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SearchEvent::Close))),
                    ),
            )
            .child(self.filters(cx))
            .child(
                div()
                    .id("hits")
                    .role(Role::ListBox)
                    .aria_label("Messages found")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .vertical_scrollbar(&self.list),
            )
    }
}
