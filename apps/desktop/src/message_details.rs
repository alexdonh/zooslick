//! Who read a message, and how it was before.

use std::collections::HashSet;

use gpui_kit::{
    component::{ActiveTheme, h_flex, spinner::Spinner, v_flex},
    prelude::*,
    *,
};
use zooslick_core::{
    Result,
    content::{Block, local_time},
    vm::{PersonRow, VersionRow},
};

use crate::{
    accounts::Accounts,
    content::{ContentEvent, message_content},
    core,
    dialog::{DialogEvent, Open, show},
    list_page::nothing,
    people::{People, Profile, ShowGroup, ShowPerson, person_label, person_line},
    timeline::open_link,
};

const HEIGHT: Pixels = px(480.);

enum Details {
    Loading,
    Readers(Vec<PersonRow>),
    Versions(Vec<VersionRow>),
    /// Markdown.
    Source(String),
    /// AI summary of a thread.
    Summary(Vec<Block>),
}

pub(crate) struct MessageDetails {
    account: i64,
    details: Details,
    open_spoilers: HashSet<SharedString>,
    open: Open,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for MessageDetails {}

impl MessageDetails {
    pub fn readers(account: i64, id: u64, open: Open, window: &mut Window, cx: &mut App) {
        let core = core(cx);
        let load = async move { Ok(Details::Readers(core.readers(account, id).await?)) };
        Self::show(account, "Read by", load, open, window, cx);
    }

    pub fn versions(account: i64, id: u64, open: Open, window: &mut Window, cx: &mut App) {
        let core = core(cx);
        let load = async move {
            let versions = core.message_versions(account, id).await?;
            Ok(Details::Versions(versions))
        };
        Self::show(account, "Edit history", load, open, window, cx);
    }

    pub fn source(account: i64, id: u64, open: Open, window: &mut Window, cx: &mut App) {
        let core = core(cx);
        let load = async move { Ok(Details::Source(core.message_source(account, id).await?)) };
        Self::show(account, "Source", load, open, window, cx);
    }

    pub fn summary(
        account: i64,
        channel_id: u64,
        topic: String,
        open: Open,
        window: &mut Window,
        cx: &mut App,
    ) {
        let core = core(cx);
        let load = async move {
            Ok(Details::Summary(
                core.summarize_thread(account, channel_id, &topic).await?,
            ))
        };
        Self::show(account, "Thread summary", load, open, window, cx);
    }

    fn show(
        account: i64,
        title: &'static str,
        load: impl Future<Output = Result<Details>> + 'static,
        open: Open,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| {
            cx.spawn(async move |this, cx| {
                let details = load.await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    match details {
                        Ok(details) => this.details = details,
                        Err(e) => {
                            Accounts::notify(&e, cx);
                            cx.emit(DialogEvent::Close);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            Self {
                account,
                details: Details::Loading,
                open_spoilers: HashSet::new(),
                open: open.clone(),
                focus: cx.focus_handle(),
            }
        });
        let title = move |this: &Self| match &this.details {
            Details::Readers(people) if !people.is_empty() => {
                format!("{title} {}", people.len()).into()
            }
            _ => title.into(),
        };
        show(view, title, open, window, cx);
    }

    fn show_person(&self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        Profile::show(self.account, id, self.open.clone(), window, cx);
        cx.emit(DialogEvent::Close);
    }

    fn reader(&self, row: &PersonRow, cx: &Context<Self>) -> AnyElement {
        let id = row.id;
        let (hover, ring) = (cx.theme().accent, cx.theme().ring);
        h_flex()
            .id(("reader", id))
            .test_support()
            .role(Role::Button)
            .aria_label(person_label(row))
            .tab_index(0)
            .h(px(40.))
            .px_2()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| this.show_person(id, window, cx)))
            .children(person_line(self.account, row, cx))
            .into_any_element()
    }

    fn version(&self, index: usize, row: &VersionRow, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let this = cx.entity();
        let handler = std::rc::Rc::new(move |event, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                match event {
                    ContentEvent::OpenLink(url) => {
                        open_link(this.account, url, DialogEvent::Go, cx);
                    }
                    ContentEvent::OpenImage(_) => {}
                    ContentEvent::ToggleSpoiler(key) => {
                        if !this.open_spoilers.remove(&key) {
                            this.open_spoilers.insert(key);
                        }
                    }
                }
                cx.notify();
            });
        });
        let small = || div().text_size(px(12.)).text_color(theme.muted_foreground);
        let content = (!row.content.is_empty()).then(|| {
            message_content(
                format!("version-{index}"),
                &row.content,
                Some(self.account),
                &self.open_spoilers,
                handler,
                cx,
            )
        });
        v_flex()
            .id(("version", index))
            .test_support()
            .role(Role::ListItem)
            .aria_label(format!("{}, {}", row.title, local_time(row.timestamp)))
            .flex_none()
            .p_3()
            .gap_1()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_2()
                    .child(div().font_weight(FontWeight::BOLD).child(row.title.clone()))
                    .child(small().child(local_time(row.timestamp))),
            )
            .children(row.moved.clone().map(|text| small().child(text)))
            .children(content)
            .into_any_element()
    }
}

impl Focusable for MessageDetails {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MessageDetails {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: Vec<_> = match &self.details {
            Details::Loading => vec![
                h_flex()
                    .h(px(80.))
                    .justify_center()
                    .child(Spinner::new())
                    .into_any_element(),
            ],
            Details::Readers(people) if people.is_empty() => {
                vec![nothing("Nobody has read this yet.", cx).into_any_element()]
            }
            Details::Readers(people) => people.iter().map(|row| self.reader(row, cx)).collect(),
            Details::Versions(rows) => {
                let rows = rows.iter().enumerate();
                rows.map(|(i, row)| self.version(i, row, cx)).collect()
            }
            Details::Source(text) => {
                let text = [Block::UnknownBlock(text.clone())];
                let ignore = std::rc::Rc::new(|_, _: &mut Window, _: &mut App| {});
                let text = message_content("source", &text, None, &self.open_spoilers, ignore, cx);
                let font = cx.theme().mono_font_family.clone();
                vec![text.font_family(font).into_any_element()]
            }
            Details::Summary(blocks) => {
                let this = cx.entity();
                let handler = std::rc::Rc::new(move |event, _: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| {
                        match event {
                            ContentEvent::OpenLink(url) => {
                                open_link(this.account, url, DialogEvent::Go, cx);
                            }
                            ContentEvent::OpenImage(_) => {}
                            ContentEvent::ToggleSpoiler(key) => {
                                if !this.open_spoilers.remove(&key) {
                                    this.open_spoilers.insert(key);
                                }
                            }
                        }
                        cx.notify();
                    });
                });
                let note = div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child("AI summaries may have errors.");
                let body = message_content(
                    "summary",
                    blocks,
                    Some(self.account),
                    &self.open_spoilers,
                    handler,
                    cx,
                );
                vec![note.into_any_element(), body.into_any_element()]
            }
        };
        v_flex()
            .id("message-details")
            .test_support()
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, ShowPerson(id): &ShowPerson, window, cx| {
                    this.show_person(*id, window, cx);
                }),
            )
            .on_action(cx.listener(|this, ShowGroup(id): &ShowGroup, window, cx| {
                People::show(this.account, Some(*id), this.open.clone(), window, cx);
                cx.emit(DialogEvent::Close);
            }))
            .max_h(HEIGHT)
            .overflow_y_scroll()
            .gap_2()
            .children(content)
    }
}
