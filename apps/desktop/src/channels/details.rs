//! What a channel is, who is in it, and what the person can do with it.

use std::{collections::HashSet, ops::Range, rc::Rc};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        radio::{Radio, RadioGroup},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    Core, Error, Result,
    content::local_day,
    vm::{ChannelDetails, ChannelLevel, PersonRow},
};

use super::{
    browse::members,
    create::{field, problem_line},
};
use crate::{
    accounts::Accounts,
    channel_tabs::{tab, tab_bar},
    content::{ContentEvent, message_content},
    core,
    dialog::{DialogEvent, Open, allowed, confirm, follow, show},
    icons::IconName,
    list_page::{nothing, request},
    people::{Profile, ShowPerson, person_line},
    timeline::open_link,
};

const HEIGHT: Pixels = px(400.);
const ROW: Pixels = px(40.);

const LEVELS: [(ChannelLevel, &str, &str); 3] = [
    (ChannelLevel::All, "level-all", "All new messages"),
    (ChannelLevel::Mentions, "level-mentions", "Mentions"),
    (ChannelLevel::Muted, "level-muted", "Nothing (mute channel)"),
];

#[derive(Clone, Copy, PartialEq)]
enum People {
    Members,
    /// Those who are not in it, to add them.
    Others,
}

pub(crate) struct Details {
    account: i64,
    channel: ChannelDetails,
    /// Or else what it is about.
    people: Option<People>,
    /// Name and description, while the person changes them.
    editing: Option<(Entity<InputState>, Entity<InputState>)>,
    is_busy: bool,
    /// `None` until the server told us.
    member_ids: Option<Vec<u64>>,
    filter: Entity<InputState>,
    rows: Vec<PersonRow>,
    open_spoilers: HashSet<SharedString>,
    focus: FocusHandle,
    open: Open,
    _filter: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for Details {}

impl Details {
    pub fn show(account: i64, channel_id: u64, open: Open, window: &mut Window, cx: &mut App) {
        let channel = match core(cx).channel_details(account, channel_id) {
            Ok(channel) => channel,
            Err(e) => return Accounts::notify(&e, cx),
        };
        let view = cx.new(|cx| Self::new(account, channel, open.clone(), window, cx));
        let title = |this: &Self| {
            let mark = if this.channel.is_private { "" } else { "#" };
            format!("{mark}{}", this.channel.name).into()
        };
        show(view, title, open, window, cx);
    }

    fn new(
        account: i64,
        channel: ChannelDetails,
        open: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Find people"));
        Self {
            account,
            channel,
            people: None,
            editing: None,
            is_busy: false,
            member_ids: None,
            rows: vec![],
            open_spoilers: HashSet::new(),
            focus: cx.focus_handle(),
            open,
            _filter: cx.subscribe(&filter, |this, _, event, cx| {
                if let InputEvent::Change = event {
                    this.find(cx);
                }
            }),
            filter,
            _changes: follow(account, Self::refresh, cx),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        match core(cx).channel_details(self.account, self.channel.id) {
            Ok(channel) => {
                let others = channel.members != self.channel.members;
                self.channel = channel;
                if others && self.people.is_some() {
                    self.load_members(cx);
                }
            }
            // archived, or no longer for us
            Err(Error::NoSuchChannel) => cx.emit(DialogEvent::Close),
            Err(e) => Accounts::notify(&e, cx),
        }
        self.find(cx);
    }

    fn load_members(&self, cx: &mut Context<Self>) {
        let (core, account, id) = (core(cx), self.account, self.channel.id);
        cx.spawn(async move |this, cx| {
            let ids = core.channel_members(account, id).await;
            let _ = this.update(cx, |this, cx| {
                match ids {
                    Ok(ids) => this.member_ids = Some(ids),
                    Err(e) => Accounts::notify(&e, cx),
                }
                this.find(cx);
            });
        })
        .detach();
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let (Some(people), Some(ids)) = (self.people, &self.member_ids) else {
            return;
        };
        let (core, query) = (core(cx), self.filter.read(cx).value());
        let rows = match people {
            People::Members => core.people_among(self.account, ids, &query),
            People::Others => core.people_beside(self.account, ids, &query),
        };
        self.rows = rows.unwrap_or_default();
    }

    fn show_people(&mut self, people: Option<People>, window: &mut Window, cx: &mut Context<Self>) {
        if people.is_some() && self.people.is_none() {
            self.load_members(cx);
        }
        self.people = people;
        self.filter
            .update(cx, |filter, cx| filter.set_value("", window, cx));
        self.focus_handle(cx).focus(window, cx);
        self.find(cx);
    }

    /// Something with this channel, in the core.
    fn act<F: Future<Output = Result<()>> + 'static>(
        &self,
        act: impl Fn(std::sync::Arc<Core>, i64, u64) -> F + 'static,
    ) -> impl Fn(&mut App) + 'static {
        let (account, id) = (self.account, self.channel.id);
        move |cx| request(act(core(cx), account, id), cx)
    }

    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut field = |value: String| {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(value));
            cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.save(window, cx),
                _ => {}
            })
            .detach();
            field
        };
        let name = field(self.channel.name.clone());
        let description = field(self.channel.description_source.clone());
        name.focus_handle(cx).focus(window, cx);
        self.editing = Some((name, description));
        cx.notify();
    }

    fn name_problem(&self, cx: &App) -> Option<String> {
        let (name, _) = self.editing.as_ref()?;
        let name = name.read(cx).value();
        let checked = core(cx).check_channel_name(self.account, Some(self.channel.id), &name);
        checked.err().map(|e| e.message())
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, description)) = &self.editing else {
            return;
        };
        if self.is_busy || self.name_problem(cx).is_some() {
            return;
        }
        let [name, description] = [name, description].map(|field| field.read(cx).value());
        let (core, account, id) = (core(cx), self.account, self.channel.id);
        self.is_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let saved = core.edit_channel(account, id, &name, &description).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_busy = false;
                match saved {
                    Ok(()) => this.stop_editing(window, cx),
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        let leave =
            self.act(|core, account, id| async move { core.leave_channel(account, id).await });
        if !self.channel.leaves_for_good {
            return leave(cx);
        }
        confirm(
            format!("Leave {}?", self.channel.name),
            "It is private: only someone in it can bring you back.",
            "Leave",
            true,
            leave,
            window,
            cx,
        );
    }

    fn change_privacy(&self, window: &mut Window, cx: &mut Context<Self>) {
        let to_private = !self.channel.is_private;
        let change = self.act(move |core, account, id| async move {
            core.set_channel_private(account, id, to_private).await
        });
        let name = &self.channel.name;
        let (title, text, ok) = match to_private {
            true => (
                format!("Make {name} private?"),
                "Only the people in it can then find and read it.",
                "Make private",
            ),
            false => (
                format!("Make {name} public?"),
                "Everyone in the organization except guests can then find, read and join it.",
                "Make public",
            ),
        };
        confirm(title, text, ok, false, change, window, cx);
    }

    fn archive(&self, window: &mut Window, cx: &mut Context<Self>) {
        let archive =
            self.act(|core, account, id| async move { core.archive_channel(account, id).await });
        confirm(
            format!("Archive {}?", self.channel.name),
            "It goes away for everyone, and nobody can write in it any more.",
            "Archive",
            true,
            archive,
            window,
            cx,
        );
    }

    fn content_event(&mut self, event: ContentEvent, cx: &mut Context<Self>) {
        match event {
            ContentEvent::OpenLink(url) => open_link(self.account, url, DialogEvent::Go, cx),
            ContentEvent::OpenImage(_) => {}
            ContentEvent::ToggleSpoiler(key) => {
                if !self.open_spoilers.remove(&key) {
                    self.open_spoilers.insert(key);
                }
            }
        }
        cx.notify();
    }

    fn about(&self, cx: &Context<Self>) -> Div {
        let (theme, channel) = (cx.theme(), &self.channel);
        let description = match channel.description.is_empty() {
            true => div()
                .text_color(theme.muted_foreground)
                .child("No description."),
            false => {
                let this = cx.entity();
                let handler = Rc::new(move |event, _: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| this.content_event(event, cx));
                });
                message_content(
                    "description",
                    &channel.description,
                    Some(self.account),
                    &self.open_spoilers,
                    handler,
                    cx,
                )
            }
        };
        let day = local_day(channel.created_at);
        let created = match &channel.creator {
            Some(name) => format!("Created by {name} · {day}"),
            None => format!("Created · {day}"),
        };
        let edit = Button::new("edit-channel")
            .small()
            .outline()
            .icon(IconName::Pencil)
            .label("Edit")
            .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx)));
        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(description))
                    .child(allowed(edit, &channel.cannot_edit)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(created),
            )
            .children(self.level(cx))
            .child(self.actions(cx))
    }

    fn level(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let level = self.channel.level?;
        let (account, id) = (self.account, self.channel.id);
        let radios = LEVELS.map(|(_, id, label)| Radio::new(id).label(label));
        Some(
            v_flex()
                .gap_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_4()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child("Notify me about"),
                )
                .child(
                    RadioGroup::vertical("level")
                        .gap_2()
                        .children(radios)
                        .selected_index(LEVELS.iter().position(|(l, ..)| *l == level))
                        .on_click(move |index, _, cx| {
                            let (core, level) = (core(cx), LEVELS[*index].0);
                            let set =
                                async move { core.set_channel_level(account, id, level).await };
                            request(set, cx);
                        }),
                ),
        )
    }

    fn actions(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let channel = &self.channel;
        let star_it = !channel.is_starred;
        let star = self.act(move |core, account, id| async move {
            core.star_channel(account, id, star_it).await
        });
        let join =
            self.act(|core, account, id| async move { core.join_channel(account, id).await });
        let membership = match channel.is_joined {
            true => Button::new("leave-channel")
                .label("Leave")
                .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx))),
            false => {
                let button = Button::new("join-channel").primary().label("Join");
                let button = button.on_click(move |_, _, cx| join(cx));
                allowed(button, &channel.cannot_join)
            }
        };
        let privacy = Button::new("change-privacy")
            .label(match channel.is_private {
                true => "Make public",
                false => "Make private",
            })
            .on_click(cx.listener(|this, _, window, cx| this.change_privacy(window, cx)));
        let archive = Button::new("archive-channel")
            .danger()
            .label("Archive")
            .on_click(cx.listener(|this, _, window, cx| this.archive(window, cx)));
        h_flex()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_4()
            .when(channel.is_joined, |row| {
                row.child(
                    Button::new("star-channel")
                        .label(if star_it { "Star" } else { "Unstar" })
                        .on_click(move |_, _, cx| star(cx)),
                )
            })
            .child(membership)
            .child(div().flex_1())
            .child(allowed(privacy, &channel.cannot_change_privacy))
            .child(allowed(archive, &channel.cannot_archive))
    }

    fn edit_form(
        &self,
        (name, description): &(Entity<InputState>, Entity<InputState>),
        cx: &Context<Self>,
    ) -> Div {
        let problem = self.name_problem(cx);
        v_flex()
            .gap_4()
            .child(field("channel-name", "Name", name))
            .child(field("channel-description", "Description", description))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(problem_line(problem.clone(), cx)),
                    )
                    .child(
                        Button::new("cancel-edit").label("Cancel").on_click(
                            cx.listener(|this, _, window, cx| this.stop_editing(window, cx)),
                        ),
                    )
                    .child(
                        Button::new("save-channel")
                            .primary()
                            .label("Save")
                            .loading(self.is_busy)
                            .disabled(self.is_busy || problem.is_some())
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }

    fn people(&self, people: People, cx: &Context<Self>) -> Div {
        let switch = match people {
            People::Members => {
                let add = Button::new("add-people")
                    .label("Add people")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_people(Some(People::Others), window, cx);
                    }));
                allowed(add, &self.channel.cannot_add)
            }
            People::Others => Button::new("done-adding")
                .label("Done")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.show_people(Some(People::Members), window, cx);
                })),
        };
        let label = match people {
            People::Members => "Find members",
            People::Others => "Find people to add",
        };
        let list = uniform_list(
            "people",
            self.rows.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let rows = this.rows[range].iter();
                rows.map(|row| this.person(row, people, cx))
                    .collect::<Vec<_>>()
            }),
        );
        let list = match (&self.member_ids, self.rows.is_empty()) {
            (None, _) => nothing("Loading…", cx).into_any_element(),
            (_, true) => nothing("Nobody found.", cx).into_any_element(),
            _ => list.size_full().into_any_element(),
        };
        v_flex()
            .size_full()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.filter).id("find-people").aria_label(label))
                    .child(switch),
            )
            .child(div().flex_1().min_h_0().child(list))
    }

    fn profile(&self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        Profile::show(self.account, id, self.open.clone(), window, cx);
        cx.emit(DialogEvent::Close);
    }

    fn person(
        &self,
        row: &PersonRow,
        people: People,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let user_id = row.id;
        let button = match people {
            People::Members => {
                let remove = self.act(move |core, account, id| async move {
                    core.remove_members(account, id, vec![user_id]).await
                });
                let button = Button::new(("remove", user_id))
                    .ghost()
                    .small()
                    .label("Remove")
                    .accessibility_label(format!("Remove {}", row.name))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        remove(cx);
                    });
                // the person leaves instead
                (!row.is_me).then(|| allowed(button, &self.channel.cannot_remove))
            }
            People::Others => {
                let add = self.act(move |core, account, id| async move {
                    core.add_members(account, id, vec![user_id]).await
                });
                let button = Button::new(("add", user_id))
                    .small()
                    .outline()
                    .label("Add")
                    .accessibility_label(format!("Add {}", row.name))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        add(cx);
                    });
                Some(allowed(button, &self.channel.cannot_add))
            }
        };
        h_flex()
            .id(("person", user_id))
            .test_support()
            .role(Role::ListItem)
            .aria_label(row.name.clone())
            .w_full()
            .h(ROW)
            .gap_2()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.profile(user_id, window, cx)))
            .children(person_line(self.account, row, cx))
            .children(button)
    }
}

impl Focusable for Details {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.people {
            Some(_) => self.filter.focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl Render for Details {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = members(self.channel.members);
        let content = match (self.people, &self.editing) {
            (Some(people), _) => self.people(people, cx),
            (None, Some(fields)) => self.edit_form(fields, cx),
            (None, None) => self.about(cx),
        };
        v_flex()
            .id("channel-details-view")
            .test_support()
            .role(Role::Group)
            .aria_label(format!("{}, {count}", self.channel.name))
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, ShowPerson(id): &ShowPerson, window, cx| {
                    this.profile(*id, window, cx);
                }),
            )
            .h(HEIGHT)
            .gap_4()
            .child(
                tab_bar(cx)
                    .px_0()
                    .child(
                        tab("tab-about", "About", self.people.is_none(), cx).on_click(
                            cx.listener(|this, _, window, cx| this.show_people(None, window, cx)),
                        ),
                    )
                    .child(
                        tab("tab-members", "Members", self.people.is_some(), cx).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.show_people(Some(People::Members), window, cx);
                            }),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(count),
                    ),
            )
            .child(
                div()
                    .id("channel-content")
                    .flex_1()
                    .min_h_0()
                    // people scroll in their own list, and this cuts off the ring of a field
                    .when(self.people.is_none() && self.editing.is_none(), |div| {
                        div.overflow_y_scroll()
                    })
                    .child(content),
            )
    }
}
