//! Everyone in the organization, and their groups.

use std::ops::Range;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::vm::{GroupRow, PersonRow};

use super::{InviteDialog, Profile, person_label, person_line};
use crate::{
    accounts::Accounts,
    channel_tabs::tab_bar,
    channels::members,
    core,
    dialog::{DialogEvent, Open, allowed, confirm, follow, show},
    icons::IconName,
    list_page::{nothing, request},
    switcher::{Next, Previous},
};

const ROW: Pixels = px(40.);
const HEIGHT: Pixels = px(420.);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    People,
    Groups,
    /// Those in it, or adding people to it.
    Group {
        id: u64,
        adding: bool,
    },
}

enum Rows {
    People(Vec<PersonRow>),
    Groups(Vec<GroupRow>),
}

/// Inline form for creating a new group or editing an existing one.
struct GroupForm {
    /// `None` when creating; `Some(id)` when editing.
    group_id: Option<u64>,
    name: Entity<InputState>,
    description: Entity<InputState>,
}

pub(crate) struct People {
    account: i64,
    tab: Tab,
    input: Entity<InputState>,
    rows: Rows,
    chosen: usize,
    scroll: UniformListScrollHandle,
    form: Option<GroupForm>,
    /// Made here; opens when the server has told us about it.
    created: Option<u64>,
    is_busy: bool,
    open: Open,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<DialogEvent> for People {}

impl People {
    pub fn show(account: i64, group: Option<u64>, open: Open, window: &mut Window, cx: &mut App) {
        let tab = group.map_or(Tab::People, |id| Tab::Group { id, adding: false });
        let view = cx.new(|cx| Self::new(account, tab, open.clone(), window, cx));
        show(view, |_| "People".into(), open, window, cx);
    }

    fn new(
        account: i64,
        tab: Tab,
        open: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Find by name"));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.restart(cx),
            InputEvent::PressEnter { .. } => this.pick(this.chosen, window, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            tab,
            input,
            rows: Rows::People(vec![]),
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            form: None,
            created: None,
            is_busy: false,
            open,
            _input: events,
            _changes: follow(account, Self::refresh, cx),
        };
        this.refresh(cx);
        this
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.chosen = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.refresh(cx);
    }

    /// Of the open tab. `None` if the group is gone.
    fn group(&self, cx: &App) -> Option<GroupRow> {
        match self.tab {
            Tab::Group { id, .. } => self.find_group(id, cx),
            _ => None,
        }
    }

    fn find_group(&self, id: u64, cx: &App) -> Option<GroupRow> {
        let groups = core(cx).find_groups(self.account, "").ok()?;
        groups.into_iter().find(|group| group.id == id)
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.created
            && self.form.is_none()
            && self.find_group(id, cx).is_some()
        {
            self.created = None;
            self.tab = Tab::Group { id, adding: false };
        }
        let core = core(cx);
        let query = self.input.read(cx).value();
        let rows = match self.tab {
            Tab::People => core
                .people_beside(self.account, &[], &query)
                .map(Rows::People),
            Tab::Groups => core.find_groups(self.account, &query).map(Rows::Groups),
            Tab::Group { adding, .. } => {
                let Some(group) = self.group(cx) else {
                    self.tab = Tab::Groups;
                    self.form = None;
                    return self.refresh(cx);
                };
                match adding {
                    false => core
                        .people_among(self.account, &group.members, &query)
                        .map(Rows::People),
                    true => core
                        .people_beside(self.account, &group.direct_members, &query)
                        .map(Rows::People),
                }
            }
        };
        match rows {
            Ok(rows) => self.rows = rows,
            Err(e) => Accounts::notify(&e, cx),
        }
        self.chosen = self.chosen.min(self.count().saturating_sub(1));
        cx.notify();
    }

    fn count(&self) -> usize {
        match &self.rows {
            Rows::People(rows) => rows.len(),
            Rows::Groups(rows) => rows.len(),
        }
    }

    fn choose(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.form.is_some() {
            return;
        }
        let count = self.count();
        if count > 0 {
            let by = if down { 1 } else { count - 1 };
            self.chosen = (self.chosen + by) % count;
            self.scroll
                .scroll_to_item(self.chosen, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn show_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.form = None;
        self.created = None;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.input.focus_handle(cx).focus(window, cx);
        self.restart(cx);
    }

    fn start_form(
        &mut self,
        group: Option<&GroupRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut make_field = |placeholder: &'static str, initial: String| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(initial)
            });
            cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.submit_form(window, cx),
                _ => {}
            })
            .detach();
            field
        };
        let (group_id, name_val, desc_val) = match group {
            Some(g) => (Some(g.id), g.name.clone(), g.description.clone()),
            None => (None, String::new(), String::new()),
        };
        let name = make_field("Group name", name_val);
        let description = make_field("Description (optional)", desc_val);
        name.focus_handle(cx).focus(window, cx);
        self.form = Some(GroupForm {
            group_id,
            name,
            description,
        });
        cx.notify();
    }

    fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form = None;
        self.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn form_problem(&self, cx: &App) -> Option<String> {
        let form = self.form.as_ref()?;
        let name = form.name.read(cx).value();
        core(cx)
            .check_group_name(self.account, form.group_id, &name)
            .err()
            .map(|e| e.message())
    }

    fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        if self.is_busy || self.form_problem(cx).is_some() {
            return;
        }
        let group_id = form.group_id;
        let name = form.name.read(cx).value().to_string();
        let description = form.description.read(cx).value().to_string();
        let (core, account) = (core(cx), self.account);
        self.is_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = match group_id {
                Some(id) => core
                    .edit_group(account, id, &name, &description)
                    .await
                    .map(|()| id),
                None => {
                    core.create_group(account, &name, &description, vec![])
                        .await
                }
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_busy = false;
                match result {
                    Ok(id) => {
                        this.show_tab(Tab::Groups, window, cx);
                        this.created = Some(id);
                        this.refresh(cx);
                    }
                    Err(e) => {
                        Accounts::notify(&e, cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn toggle_membership(&self, group: &GroupRow, cx: &mut Context<Self>) {
        let (core, account, id) = (core(cx), self.account, group.id);
        let leave = group.is_direct_member;
        request(
            async move {
                match leave {
                    true => core.leave_group(account, id).await,
                    false => core.join_group(account, id).await,
                }
            },
            cx,
        );
    }

    fn change_member(&self, group_id: u64, user_id: u64, add: bool, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        request(
            async move {
                match add {
                    true => {
                        core.add_group_members(account, group_id, vec![user_id])
                            .await
                    }
                    false => {
                        core.remove_group_members(account, group_id, vec![user_id])
                            .await
                    }
                }
            },
            cx,
        );
    }

    fn deactivate(&self, group: &GroupRow, window: &mut Window, cx: &mut Context<Self>) {
        let (account, id, name) = (self.account, group.id, group.name.clone());
        confirm(
            format!("Deactivate {name}?"),
            "Deactivated groups can no longer be mentioned or edited here.",
            "Deactivate",
            true,
            move |cx| {
                let core = core(cx);
                request(async move { core.deactivate_group(account, id).await }, cx);
            },
            window,
            cx,
        );
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match &self.rows {
            Rows::People(rows) => {
                if let Some(row) = rows.get(index) {
                    if let Tab::Group { id, adding: true } = self.tab {
                        self.change_member(id, row.id, true, cx);
                        return;
                    }
                    Profile::show(self.account, row.id, self.open.clone(), window, cx);
                    cx.emit(DialogEvent::Close);
                }
            }
            Rows::Groups(rows) => {
                if let Some(id) = rows.get(index).map(|group| group.id) {
                    self.show_tab(Tab::Group { id, adding: false }, window, cx);
                }
            }
        }
    }

    fn row(
        &self,
        index: usize,
        group: Option<&GroupRow>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let is_chosen = index == self.chosen;
        let (id, label, content, action) = match &self.rows {
            Rows::People(rows) => {
                let row = &rows[index];
                let line = person_line(self.account, row, cx);
                let action = match (self.tab, group) {
                    (Tab::Group { id, adding: true }, Some(g)) if g.can_add_members => {
                        let uid = row.id;
                        Some(
                            Button::new(("add-member", uid))
                                .ghost()
                                .xsmall()
                                .label("Add")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.change_member(id, uid, true, cx);
                                })),
                        )
                    }
                    (Tab::Group { id, adding: false }, Some(g))
                        if g.can_remove_members && g.direct_members.contains(&row.id) =>
                    {
                        let uid = row.id;
                        Some(
                            Button::new(("remove-member", uid))
                                .ghost()
                                .xsmall()
                                .label("Remove")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.change_member(id, uid, false, cx);
                                })),
                        )
                    }
                    _ => None,
                };
                (("person", row.id), person_label(row), line, action)
            }
            Rows::Groups(rows) => {
                let row = &rows[index];
                let count = members(row.members.len() as u32);
                let label = format!("{}, {count}", row.name);
                let about = match row.description.is_empty() {
                    true => count,
                    false => format!("{count} · {}", row.description),
                };
                let line = [
                    div().child(Icon::new(IconName::AtSign).small()),
                    div().child(row.name.clone()),
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(about),
                ];
                (("group", row.id), label, line, None)
            }
        };
        h_flex()
            .id(id)
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(is_chosen)
            .w_full()
            .h(ROW)
            .px_2()
            .gap_2()
            .rounded(px(6.))
            .cursor_pointer()
            .when(is_chosen, |row| row.bg(theme.accent))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over && this.chosen != index {
                    this.chosen = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
            .children(content)
            .children(action)
    }

    fn render_form(&self, form: &GroupForm, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let problem = self.form_problem(cx);
        let is_edit = form.group_id.is_some();
        let group = form.group_id.and_then(|_| self.group(cx));
        let save = Button::new("save-group")
            .primary()
            .small()
            .label(if is_edit { "Save" } else { "Create group" })
            .disabled(self.is_busy || problem.is_some())
            .on_click(cx.listener(|this, _, window, cx| this.submit_form(window, cx)));
        let cancel = Button::new("cancel-group-form")
            .ghost()
            .small()
            .label("Cancel")
            .on_click(cx.listener(|this, _, window, cx| this.close_form(window, cx)));
        let deactivate = group.map(|g| {
            Button::new("deactivate-group")
                .danger()
                .ghost()
                .small()
                .label("Deactivate")
                .on_click(cx.listener(move |this, _, window, cx| this.deactivate(&g, window, cx)))
        });
        v_flex()
            .id("group-form")
            .test_support()
            .p_3()
            .gap_2()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .child(if is_edit {
                        "Edit group"
                    } else {
                        "New user group"
                    }),
            )
            .child(
                Input::new(&form.name)
                    .id("group-name-input")
                    .aria_label("Group name"),
            )
            .children(problem.map(|text| {
                div()
                    .text_size(px(12.))
                    .text_color(theme.danger)
                    .child(text)
            }))
            .child(
                Input::new(&form.description)
                    .id("group-description-input")
                    .aria_label("Group description"),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(save)
                    .child(cancel)
                    .child(div().flex_1())
                    .children(deactivate),
            )
    }

    fn group_header(&self, group: &GroupRow, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let adding = matches!(self.tab, Tab::Group { adding: true, .. });
        let membership = {
            let group_clone = group.clone();
            let (label, refusal) = match group.is_direct_member {
                true => (
                    "Leave",
                    (!group.can_leave)
                        .then(|| "You do not have permission to leave this group.".to_owned()),
                ),
                false => (
                    "Join",
                    (!group.can_join)
                        .then(|| "You do not have permission to join this group.".to_owned()),
                ),
            };
            allowed(
                Button::new("group-membership")
                    .small()
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_membership(&group_clone, cx);
                    })),
                &refusal,
            )
        };
        let edit = group.can_manage.then(|| {
            let group_clone = group.clone();
            Button::new("edit-group")
                .ghost()
                .small()
                .label("Edit")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_form(Some(&group_clone), window, cx);
                }))
        });
        let top = h_flex()
            .gap_2()
            .child(
                Button::new("all-groups")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowLeft)
                    .accessibility_label("All groups")
                    .tooltip("All groups")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_tab(Tab::Groups, window, cx);
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(group.name.clone()),
                    )
                    .when(!group.description.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(px(12.))
                                .truncate()
                                .text_color(theme.muted_foreground)
                                .child(group.description.clone()),
                        )
                    }),
            )
            .child(membership)
            .children(edit);

        let sub_tabs = group.can_add_members.then(|| {
            let id = group.id;
            h_flex()
                .gap_1()
                .child(
                    Button::new("group-members-tab")
                        .small()
                        .when(!adding, |b| b.primary())
                        .when(adding, |b| b.ghost())
                        .label(format!("Members ({})", group.members.len()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_tab(Tab::Group { id, adding: false }, window, cx);
                        })),
                )
                .child(
                    Button::new("group-add-people-tab")
                        .small()
                        .when(adding, |b| b.primary())
                        .when(!adding, |b| b.ghost())
                        .label("Add people")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_tab(Tab::Group { id, adding: true }, window, cx);
                        })),
                )
        });

        v_flex().gap_2().child(top).children(sub_tabs)
    }
}

impl Focusable for People {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.form {
            Some(form) => form.name.focus_handle(cx),
            None => self.input.focus_handle(cx),
        }
    }
}

impl Render for People {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show_tab = |id, text, tab: Tab, is_open: bool| {
            crate::channel_tabs::tab(id, text, is_open, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.show_tab(tab, window, cx)))
        };
        let is_people = self.tab == Tab::People;
        let core_ref = core(cx);
        let right_action = match self.tab {
            Tab::People => {
                let can_invite = core_ref
                    .invite_capabilities(self.account)
                    .is_ok_and(|c| c.can_invite_by_email || c.can_create_invite_link);
                let refusal = (!can_invite)
                    .then(|| "Your organization does not let you invite people.".to_owned());
                Some(allowed(
                    Button::new("invite-people")
                        .small()
                        .label("Invite people")
                        .on_click(cx.listener(|this, _, window, cx| {
                            InviteDialog::show(this.account, this.open.clone(), window, cx);
                            cx.emit(DialogEvent::Close);
                        })),
                    &refusal,
                ))
            }
            Tab::Groups => {
                let can_create = core_ref.can_create_group(self.account).unwrap_or(false);
                let refusal = (!can_create)
                    .then(|| "Your organization does not let you create groups.".to_owned());
                Some(allowed(
                    Button::new("new-group")
                        .small()
                        .label("New group")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_form(None, window, cx);
                        })),
                    &refusal,
                ))
            }
            Tab::Group { .. } => None,
        };
        let tabs = h_flex()
            .items_center()
            .child(
                div().flex_1().child(
                    tab_bar(cx)
                        .px_0()
                        .child(show_tab("tab-people", "People", Tab::People, is_people))
                        .child(show_tab("tab-groups", "Groups", Tab::Groups, !is_people)),
                ),
            )
            .children(right_action);
        let group = self.group(cx);
        let header = group.as_ref().map(|g| self.group_header(g, cx));
        let group_for_rows = group.clone();
        let list = uniform_list(
            "people",
            self.count(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range
                    .map(|index| this.row(index, group_for_rows.as_ref(), cx))
                    .collect::<Vec<_>>()
            }),
        );
        v_flex()
            .id("people-view")
            .test_support()
            // for the arrow keys
            .key_context("Switcher")
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.choose(false, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.choose(true, cx)))
            .h(HEIGHT)
            .gap_2()
            .child(tabs)
            .children(header)
            .children(self.form.as_ref().map(|form| self.render_form(form, cx)))
            .child(
                Input::new(&self.input)
                    .id("find-people")
                    .aria_label("Find by name"),
            )
            .child(
                div().flex_1().min_h_0().child(match self.count() {
                    0 => nothing("Nothing found.", cx).into_any_element(),
                    _ => list
                        .track_scroll(&self.scroll)
                        .size_full()
                        .into_any_element(),
                }),
            )
    }
}
