//! Picks a GIF from GIPHY, Tenor or KLIPY. Searches go directly to the chosen provider.

use std::time::Duration;

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::{GifItem, GifProvider};

use crate::{core, dialog::follow, image_loader::Picture, key};

const DEBOUNCE: Duration = Duration::from_millis(300);

pub enum GifPickerEvent {
    /// Address of the chosen GIF to insert.
    Picked(String),
    Close,
}

actions!(gif_picker, [Close]);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([key("escape", Close, Some("GifPicker > Input"), cx)]);
}

pub struct GifPicker {
    account: i64,
    providers: Vec<GifProvider>,
    provider: GifProvider,
    input: Entity<InputState>,
    items: Vec<GifItem>,
    next: Option<String>,
    loading: bool,
    loading_more: bool,
    error: Option<String>,
    debounce: Task<()>,
    request: Task<()>,
    _input: Subscription,
    _changes: Task<()>,
}

impl EventEmitter<GifPickerEvent> for GifPicker {}

impl GifPicker {
    pub fn new(
        account: i64,
        providers: Vec<GifProvider>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let provider = providers.first().copied().unwrap_or(GifProvider::Giphy);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search GIFs"));
        let sub = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => this.schedule_search(cx),
            InputEvent::PressEnter { .. } => this.load(false, cx),
            _ => {}
        });
        let mut this = Self {
            account,
            providers,
            provider,
            input,
            items: vec![],
            next: None,
            loading: false,
            loading_more: false,
            error: None,
            debounce: Task::ready(()),
            request: Task::ready(()),
            _input: sub,
            _changes: follow(account, Self::refresh_providers, cx),
        };
        this.load(false, cx);
        this
    }

    /// After the popover took the focus for itself.
    pub(crate) fn focus_later(picker: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let focus = picker.focus_handle(cx);
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        });
    }

    fn refresh_providers(&mut self, cx: &mut Context<Self>) {
        let providers = core(cx).gif_providers(self.account).unwrap_or_default();
        if providers.is_empty() {
            cx.emit(GifPickerEvent::Close);
            return;
        }
        if providers != self.providers {
            self.providers = providers;
            if !self.providers.contains(&self.provider) {
                self.provider = self.providers[0];
                self.load(false, cx);
            } else {
                cx.notify();
            }
        }
    }

    fn select_provider(&mut self, provider: GifProvider, cx: &mut Context<Self>) {
        if self.provider != provider {
            self.provider = provider;
            self.load(false, cx);
        }
    }

    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        self.debounce = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| this.load(false, cx));
        });
    }

    fn load(&mut self, more: bool, cx: &mut Context<Self>) {
        self.debounce = Task::ready(());
        let cursor = match more {
            true => match self.next.clone() {
                Some(cursor) if !self.loading_more => Some(cursor),
                _ => return,
            },
            false => {
                self.items.clear();
                self.next = None;
                self.loading = true;
                None
            }
        };
        if more {
            self.loading_more = true;
        }
        self.error = None;
        let query = self.input.read(cx).value().to_string();
        let (core, account, provider) = (core(cx), self.account, self.provider);
        self.request = cx.spawn(async move |this, cx| {
            let result = core.search_gifs(account, provider, query, cursor).await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.loading_more = false;
                match result {
                    Ok(page) => {
                        if more {
                            this.items.extend(page.items);
                        } else {
                            this.items = page.items;
                        }
                        this.next = page.next;
                    }
                    Err(e) => this.error = Some(e.message()),
                }
                cx.notify();
            });
        });
        cx.notify();
    }

    fn grid(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        if self.loading && self.items.is_empty() {
            return v_flex()
                .h(px(260.))
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child("Loading GIFs…")
                .into_any_element();
        }
        if let Some(error) = &self.error
            && self.items.is_empty()
        {
            return v_flex()
                .h(px(260.))
                .items_center()
                .justify_center()
                .gap_2()
                .px_3()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.danger)
                        .text_center()
                        .child(error.clone()),
                )
                .child(
                    Button::new("gif-retry")
                        .small()
                        .label("Try again")
                        .on_click(cx.listener(|this, _, _, cx| this.load(false, cx))),
                )
                .into_any_element();
        }
        if self.items.is_empty() {
            return v_flex()
                .h(px(260.))
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(theme.muted_foreground)
                .child("No GIFs found.")
                .into_any_element();
        }
        let account = self.account;
        let muted = theme.muted;
        let ring = theme.ring;
        let rows = self.items.chunks(3).enumerate().map(|(row_ix, chunk)| {
            h_flex()
                .w_full()
                .gap_1()
                .children(chunk.iter().enumerate().map(|(col_ix, item)| {
                    let index = row_ix * 3 + col_ix;
                    let url = item.insert_url.clone();
                    let label = match item.title.trim().is_empty() {
                        true => format!("GIF {}", index + 1),
                        false => item.title.clone(),
                    };
                    div()
                        .id(("gif-item", index))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(label)
                        .tab_index(0)
                        .flex_1()
                        .h(px(90.))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .bg(muted)
                        .border_1()
                        .border_color(transparent_black())
                        .cursor_pointer()
                        .hover(move |style| style.border_color(ring))
                        .focus_visible(move |style| style.border_color(ring))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(GifPickerEvent::Picked(url.clone()));
                        }))
                        .child(
                            Picture::new(account, item.preview_url.clone()).fit(ObjectFit::Cover),
                        )
                }))
                .children((chunk.len()..3).map(|_| div().flex_1()))
        });
        v_flex()
            .id("gif-grid")
            .test_support()
            .h(px(260.))
            .overflow_y_scroll()
            .gap_1()
            .children(rows)
            .when_some(self.error.clone(), |col, error| {
                col.child(
                    div()
                        .pt_1()
                        .text_size(px(12.))
                        .text_color(theme.danger)
                        .text_center()
                        .child(error),
                )
            })
            .when(self.next.is_some(), |col| {
                col.child(
                    h_flex().justify_center().py_1().child(
                        Button::new("gif-more")
                            .ghost()
                            .small()
                            .label(if self.loading_more {
                                "Loading…"
                            } else {
                                "Load more"
                            })
                            .disabled(self.loading_more)
                            .on_click(cx.listener(|this, _, _, cx| this.load(true, cx))),
                    ),
                )
            })
            .into_any_element()
    }
}

impl Focusable for GifPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for GifPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notice = self.provider.privacy_notice();
        v_flex()
            .id("gif-picker")
            .test_support()
            .key_context("GifPicker")
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(GifPickerEvent::Close)))
            .w(px(360.))
            .p_2()
            .gap_2()
            .when(self.providers.len() > 1, |box_el| {
                let current = self.provider;
                box_el.child(
                    h_flex()
                        .gap_1()
                        .children(self.providers.iter().copied().map(|provider| {
                            Button::new(SharedString::from(format!(
                                "gif-provider-{}",
                                provider.name()
                            )))
                            .xsmall()
                            .map(|btn| match provider == current {
                                true => btn.primary(),
                                false => btn.ghost(),
                            })
                            .label(provider.name())
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.select_provider(provider, cx);
                                },
                            ))
                        })),
                )
            })
            .child(
                Input::new(&self.input)
                    .id("gif-search")
                    .aria_label("Search GIFs"),
            )
            .child(self.grid(cx))
            .child(
                div()
                    .id("gif-notice")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(notice)
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(notice),
            )
    }
}
