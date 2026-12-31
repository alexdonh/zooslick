//! Shared files of a channel or thread (`has:attachment`, `has:image`) and the user's own
//! uploaded files (`/attachments`).

use std::{collections::HashSet, ops::Range};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        scroll::ScrollableElement,
        spinner::Spinner,
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::{
    content::{Album, Image, local_day},
    vm::{FileFilter, MyFile, MyFiles, SharedFile, TimelineStart, TimelineTarget, format_bytes},
};

use crate::{
    accounts::Accounts,
    core,
    dialog::confirm,
    icons::IconName,
    image_loader::Picture,
    lightbox::{Lightbox, LightboxEvent},
    list_page::nothing,
    timeline::open_link,
};

#[derive(Clone)]
pub enum FilesEvent {
    /// Jump to a conversation at a specific message.
    Open(TimelineTarget, TimelineStart),
    /// Jump to a message by ID (resolves its current place on the server).
    OpenMessage(u64),
    /// Open the user's "My files" view.
    OpenMyFiles,
}

type OpenImage = (Entity<Lightbox>, Subscription);

/// Shows an image over the window. `slot` is where the view keeps it until it is closed.
fn open_image<V: Focusable + EventEmitter<FilesEvent>>(
    account: i64,
    name: String,
    url: String,
    preview_url: Option<String>,
    slot: fn(&mut V) -> &mut Option<OpenImage>,
    window: &mut Window,
    cx: &mut Context<V>,
) -> OpenImage {
    let image = Image {
        url: preview_url.unwrap_or_else(|| url.clone()),
        original: Some(url),
        width: None,
        height: None,
        animated: false,
        loading: false,
        alt: Some(name),
    };
    let album = Album::single(image);
    let lightbox = cx.new(|cx| Lightbox::new(Some(account), album, window, cx));
    let events = cx.subscribe_in(&lightbox, window, move |this, _, event, window, cx| {
        match event {
            LightboxEvent::OpenLink(url) => {
                open_link(account, url.clone(), FilesEvent::Open, cx);
            }
            LightboxEvent::Close => {
                *slot(this) = None;
                this.focus_handle(cx).focus(window, cx);
            }
        }
        cx.notify();
    });
    (lightbox, events)
}

/// One file with its picture, name and a line about it. Buttons go after these.
fn file_row(
    id: impl Into<ElementId>,
    account: i64,
    name: &str,
    preview_url: Option<&str>,
    meta: &str,
    about: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let icon = div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.muted_foreground)
        .child(Icon::new(IconName::File).small());
    let preview = match preview_url {
        Some(url) => Picture::new(account, url.to_owned())
            .round(px(6.))
            .fallback(icon)
            .into_any_element(),
        None => icon.into_any_element(),
    };
    h_flex()
        .id(id)
        .role(Role::ListItem)
        .aria_label(format!("{name}, {meta}"))
        .w_full()
        .px_3()
        .py_2()
        .gap_3()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .cursor_pointer()
        .hover(|style| style.bg(theme.muted))
        .child(
            div()
                .size(px(40.))
                .flex_none()
                .rounded(px(6.))
                .overflow_hidden()
                .bg(theme.muted)
                .child(preview),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(theme.muted_foreground)
                        .child(about),
                ),
        )
}

/// Files and images shared in one channel, thread, or DM.
pub struct ConversationFilesView {
    account: i64,
    target: TimelineTarget,
    filter: FileFilter,
    files: Vec<SharedFile>,
    next: Option<u64>,
    loading: bool,
    failed: Option<String>,
    lightbox: Option<OpenImage>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _load: Task<()>,
}

impl EventEmitter<FilesEvent> for ConversationFilesView {}

impl ConversationFilesView {
    pub fn open(account: i64, target: TimelineTarget, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                account,
                target,
                filter: FileFilter::Attachments,
                files: vec![],
                next: None,
                loading: false,
                failed: None,
                lightbox: None,
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                _load: Task::ready(()),
            };
            this.load(None, cx);
            this
        })
    }

    fn set_filter(&mut self, filter: FileFilter, cx: &mut Context<Self>) {
        if self.filter == filter {
            return;
        }
        self.filter = filter;
        self.files.clear();
        self.next = None;
        self.load(None, cx);
    }

    fn load(&mut self, before: Option<u64>, cx: &mut Context<Self>) {
        let (core, account, target, filter) =
            (core(cx), self.account, self.target.clone(), self.filter);
        self.loading = true;
        self.failed = None;
        cx.notify();
        self._load = cx.spawn(async move |this, cx| {
            let result = core
                .conversation_files(account, target, filter, before)
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(page) => {
                        if before.is_none() {
                            this.files = page.files;
                        } else {
                            this.files.extend(page.files);
                        }
                        this.next = page.next;
                    }
                    Err(e) => this.failed = Some(e.message()),
                }
                cx.notify();
            });
        });
    }

    fn open_file(&mut self, file: &SharedFile, window: &mut Window, cx: &mut Context<Self>) {
        if file.is_image {
            self.lightbox = Some(open_image(
                self.account,
                file.name.clone(),
                file.url.clone(),
                file.preview_url.clone(),
                |this: &mut Self| &mut this.lightbox,
                window,
                cx,
            ));
            cx.notify();
        } else {
            open_link(self.account, file.url.clone(), FilesEvent::Open, cx);
        }
    }

    fn row(&self, index: usize, file: &SharedFile, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut meta = format!("{} · {}", file.sender_name, local_day(file.timestamp));
        if let Some(topic) = &file.topic {
            meta += &format!(" · {topic}");
        }
        let open_item = file.clone();
        let jump_target = file.target.clone();
        let msg_id = file.message_id;
        file_row(
            ("shared-file", index),
            self.account,
            &file.name,
            file.preview_url.as_deref(),
            &meta,
            div().truncate().child(meta.clone()),
            cx,
        )
        .test_support()
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_file(&open_item, window, cx);
        }))
        .child(
            Button::new(("file-jump", index))
                .ghost()
                .xsmall()
                .label("Go to message")
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(FilesEvent::Open(
                        jump_target.clone(),
                        TimelineStart::Message(msg_id),
                    ));
                })),
        )
    }
}

impl Focusable for ConversationFilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ConversationFilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let filter_btn = |id: &'static str, label: &'static str, which: FileFilter| {
            let active = self.filter == which;
            Button::new(id)
                .small()
                .map(|b| if active { b.primary() } else { b.ghost() })
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.set_filter(which, cx)))
        };
        let toolbar = h_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(filter_btn(
                "files-filter-attachments",
                "Files",
                FileFilter::Attachments,
            ))
            .child(filter_btn(
                "files-filter-images",
                "Images",
                FileFilter::Images,
            ))
            .child(div().flex_1())
            .child(
                Button::new("files-refresh")
                    .ghost()
                    .small()
                    .label("Refresh")
                    .disabled(self.loading)
                    .on_click(cx.listener(|this, _, _, cx| this.load(None, cx))),
            )
            .child(
                Button::new("files-open-mine")
                    .outline()
                    .small()
                    .label("My files")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FilesEvent::OpenMyFiles))),
            );

        let body = if self.loading && self.files.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(Spinner::new().small())
                .into_any_element()
        } else if let Some(err) = &self.failed
            && self.files.is_empty()
        {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .px_5()
                .child(div().text_color(theme.muted_foreground).child(err.clone()))
                .child(
                    Button::new("files-retry")
                        .small()
                        .label("Try again")
                        .on_click(cx.listener(|this, _, _, cx| this.load(None, cx))),
                )
                .into_any_element()
        } else if self.files.is_empty() {
            let empty = match self.filter {
                FileFilter::Attachments => "No files shared here yet.",
                FileFilter::Images => "No images shared here yet.",
            };
            nothing(empty, cx).into_any_element()
        } else {
            let mut list = v_flex()
                .id("conversation-files-list")
                .test_support()
                .role(Role::List)
                .aria_label("Shared files")
                .track_scroll(&self.scroll)
                .size_full()
                .overflow_y_scroll()
                .px_4()
                .py_3()
                .gap_2();
            for (index, file) in self.files.iter().enumerate() {
                list = list.child(self.row(index, file, cx));
            }
            if let Some(err) = &self.failed {
                list = list.child(
                    h_flex()
                        .w_full()
                        .py_2()
                        .justify_center()
                        .gap_2()
                        .child(div().text_color(theme.muted_foreground).child(err.clone()))
                        .child(
                            Button::new("files-retry-more")
                                .small()
                                .label("Try again")
                                .on_click(cx.listener(|this, _, _, cx| this.load(this.next, cx))),
                        ),
                );
            } else if self.loading {
                list = list.child(
                    h_flex()
                        .w_full()
                        .py_2()
                        .justify_center()
                        .child(Spinner::new().small()),
                );
            } else if let Some(next) = self.next {
                list = list.child(
                    h_flex().w_full().py_2().justify_center().child(
                        Button::new("files-more")
                            .small()
                            .label("Load more")
                            .on_click(cx.listener(move |this, _, _, cx| this.load(Some(next), cx))),
                    ),
                );
            }
            list.into_any_element()
        };

        v_flex()
            .id("conversation-files")
            .test_support()
            .track_focus(&self.focus)
            .tab_index(0)
            .relative()
            .size_full()
            .children(self.lightbox.as_ref().map(|(lb, _)| lb.clone()))
            .child(toolbar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

/// "My files": every file uploaded by the current user, with size, message use, and delete.
pub struct MyFilesView {
    account: i64,
    data: Option<MyFiles>,
    loading: bool,
    deleting: HashSet<u64>,
    failed: Option<String>,
    lightbox: Option<OpenImage>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    _load: Task<()>,
}

impl EventEmitter<FilesEvent> for MyFilesView {}

impl MyFilesView {
    pub fn open(account: i64, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                account,
                data: None,
                loading: false,
                deleting: HashSet::new(),
                failed: None,
                lightbox: None,
                focus: cx.focus_handle(),
                scroll: UniformListScrollHandle::new(),
                _load: Task::ready(()),
            };
            this.load(cx);
            this
        })
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let (core, account) = (core(cx), self.account);
        self.loading = true;
        self.failed = None;
        cx.notify();
        self._load = cx.spawn(async move |this, cx| {
            let result = core.my_files(account).await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(data) => this.data = Some(data),
                    Err(e) => this.failed = Some(e.message()),
                }
                cx.notify();
            });
        });
    }

    fn confirm_delete(&self, file: &MyFile, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let (id, url, name) = (file.id, file.url.clone(), file.name.clone());
        let description = if file.message_ids.is_empty() {
            "The file will be removed permanently. This cannot be undone."
        } else {
            "Messages linking to this file will no longer be able to open it. This cannot be undone."
        };
        confirm(
            format!("Delete {name}?"),
            description,
            "Delete",
            true,
            move |cx| {
                let url = url.clone();
                let _ = this.update(cx, |this, cx| this.delete(id, url, cx));
            },
            window,
            cx,
        );
    }

    fn delete(&mut self, id: u64, url: String, cx: &mut Context<Self>) {
        if !self.deleting.insert(id) {
            return;
        }
        cx.notify();
        let (core, account) = (core(cx), self.account);
        cx.spawn(async move |this, cx| {
            let result = core.delete_file(account, id, Some(url)).await;
            let _ = this.update(cx, |this, cx| {
                this.deleting.remove(&id);
                match result {
                    Ok(()) => {
                        if let Some(data) = &mut this.data
                            && let Some(pos) = data.files.iter().position(|f| f.id == id)
                        {
                            let removed = data.files.remove(pos);
                            data.own_space_used = data.own_space_used.saturating_sub(removed.size);
                            data.org_space_used = data.org_space_used.saturating_sub(removed.size);
                        }
                    }
                    Err(e) => Accounts::notify(&e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_file(&mut self, file: &MyFile, window: &mut Window, cx: &mut Context<Self>) {
        if file.preview_url.is_some() {
            self.lightbox = Some(open_image(
                self.account,
                file.name.clone(),
                file.url.clone(),
                file.preview_url.clone(),
                |this: &mut Self| &mut this.lightbox,
                window,
                cx,
            ));
            cx.notify();
        } else {
            open_link(self.account, file.url.clone(), FilesEvent::Open, cx);
        }
    }

    fn row(&self, file: &MyFile, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let is_deleting = self.deleting.contains(&file.id);
        let size = format_bytes(file.size);
        let day = local_day(file.created_at);
        let meta = format!("{size} · {day}");
        let usage = match file.message_ids.as_slice() {
            [] => div()
                .text_size(px(12.))
                .text_color(theme.muted_foreground)
                .child("Not used in any message")
                .into_any_element(),
            ids => {
                let latest = *ids.iter().max().expect("non-empty");
                let text = match ids.len() {
                    1 => "Used in 1 message".to_owned(),
                    n => format!("Used in {n} messages"),
                };
                Button::new(("my-file-msg", file.id))
                    .link()
                    .xsmall()
                    .label(text)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(FilesEvent::OpenMessage(latest));
                    }))
                    .into_any_element()
            }
        };
        let about = h_flex()
            // rows of the list must be equally high, with and without the button
            .h_5()
            .gap_2()
            .child(meta.clone())
            .child("·")
            .child(usage);
        let open_item = file.clone();
        let del_file = file.clone();
        file_row(
            ("my-file", file.id),
            self.account,
            &file.name,
            file.preview_url.as_deref(),
            &meta,
            about,
            cx,
        )
        .test_support()
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_file(&open_item, window, cx);
        }))
        .child(
            Button::new(("delete-file", file.id))
                .ghost()
                .danger()
                .small()
                .icon(IconName::Trash)
                .disabled(is_deleting)
                .loading(is_deleting)
                .accessibility_label(format!("Delete {}", file.name))
                .tooltip("Delete file")
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.confirm_delete(&del_file, window, cx);
                })),
        )
    }
}

impl Focusable for MyFilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MyFilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let summary = self.data.as_ref().map(|d| {
            let count = match d.files.len() {
                1 => "1 file".to_owned(),
                n => format!("{n} files"),
            };
            format!(
                "{count} · {} (organization: {})",
                format_bytes(d.own_space_used),
                format_bytes(d.org_space_used)
            )
        });
        let header = h_flex()
            .flex_none()
            .h(px(48.))
            .px_5()
            .gap_2()
            .border_b_1()
            .border_color(theme.border)
            .child(Icon::new(IconName::File).small())
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child("My files"),
            )
            .children(summary.map(|text| {
                div()
                    .id("my-files-summary")
                    .test_support()
                    .aria_label(text.clone())
                    .text_size(px(13.))
                    .text_color(theme.muted_foreground)
                    .child(text)
            }))
            .child(div().flex_1())
            .child(
                Button::new("my-files-refresh")
                    .outline()
                    .small()
                    .label("Refresh")
                    .disabled(self.loading)
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            );

        let body = if self.loading && self.data.is_none() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(Spinner::new().small())
                .into_any_element()
        } else if let Some(err) = &self.failed
            && self.data.is_none()
        {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .px_5()
                .child(div().text_color(theme.muted_foreground).child(err.clone()))
                .child(
                    Button::new("my-files-retry")
                        .small()
                        .label("Try again")
                        .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                )
                .into_any_element()
        } else if let Some(data) = &self.data {
            if data.files.is_empty() {
                nothing("You have not uploaded any files yet.", cx).into_any_element()
            } else {
                let rows = cx.processor(|this, range: Range<usize>, _, cx| {
                    let files = this.data.as_ref().and_then(|d| d.files.get(range));
                    files
                        .unwrap_or_default()
                        .iter()
                        .map(|file| div().w_full().px_5().pb_2().child(this.row(file, cx)))
                        .collect::<Vec<_>>()
                });
                div()
                    .id("my-files-list")
                    .test_support()
                    .role(Role::List)
                    .aria_label("My uploaded files")
                    .size_full()
                    .child(
                        uniform_list("my-files-rows", data.files.len(), rows)
                            .track_scroll(&self.scroll)
                            .size_full()
                            .pt_3()
                            .pb_1(),
                    )
                    .into_any_element()
            }
        } else {
            nothing("Loading…", cx).into_any_element()
        };

        v_flex()
            .id("my-files-view")
            .test_support()
            .track_focus(&self.focus)
            .tab_index(0)
            .relative()
            .size_full()
            .children(self.lightbox.as_ref().map(|(lb, _)| lb.clone()))
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use gpui_kit::{base::Root, test::TestWindowExt};

    use super::*;

    #[gpui_kit::test]
    fn draws_only_my_files_in_sight(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(cx);
        });
        let count = 2000;
        let file = |id: u64| MyFile {
            id,
            name: format!("{id}.txt"),
            url: String::new(),
            upload_path: String::new(),
            preview_url: None,
            size: 1,
            created_at: 0,
            message_ids: if id.is_multiple_of(2) {
                vec![]
            } else {
                vec![1]
            },
        };
        let mut view = None;
        let window = cx.add_window(|window, cx| {
            let files = cx.new(|cx| MyFilesView {
                account: 1,
                data: Some(MyFiles {
                    files: (0..count).map(file).collect(),
                    own_space_used: count,
                    org_space_used: count,
                }),
                loading: false,
                deleting: HashSet::new(),
                failed: None,
                lightbox: None,
                focus: cx.focus_handle(),
                scroll: UniformListScrollHandle::new(),
                _load: Task::ready(()),
            });
            view = Some(files.clone());
            Root::new(files, window, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            let height = |id: u64| window.find(("my-file", id)).bounds().size.height;
            assert_eq!(height(0), height(1), "unused and used");
            assert!(window.try_find(("my-file", count - 1)).is_none());

            let scroll = view.read(cx).scroll.clone();
            scroll.scroll_to_item(count as usize - 1, ScrollStrategy::Top);
            view.update(cx, |_, cx| cx.notify());
            window.render_frame(cx);
            assert!(window.try_find(("my-file", count - 1)).is_some());
            assert!(window.try_find(("my-file", 0u64)).is_none());
        })
        .unwrap();
    }
}
