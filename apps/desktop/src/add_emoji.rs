//! The dialog that adds an emoji for everyone in the organization.

use std::{cell::Cell, io::Read, path::Path, sync::Arc};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
        dialog::DialogId,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex,
    },
    prelude::*,
    *,
};

use crate::{
    core,
    image_loader::{decode, format},
};

const NOT_A_PICTURE: &str = "Zulip cannot use this file. Choose a PNG, JPEG, GIF or WebP picture.";

pub struct AddEmoji {
    account: i64,
    dialog: Option<DialogId>,
    name: Entity<InputState>,
    picture: Option<(Vec<u8>, Arc<RenderImage>)>,
    problem: Option<SharedString>,
    is_saving: bool,
    _name: Subscription,
}

impl AddEmoji {
    pub fn open(account: i64, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(account, window, cx));
        let (content, is_new) = (view.clone(), Cell::new(true));
        let dialog = window.open_dialog(cx, move |dialog, window, cx| {
            if is_new.replace(false) {
                window.focus(&content.focus_handle(cx), cx);
            }
            dialog.title("Add emoji").w(px(420.)).child(content.clone())
        });
        view.update(cx, |this, _| this.dialog = Some(dialog));
    }

    fn new(account: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("party_parrot"));
        let events = cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.save(window, cx),
            _ => {}
        });
        Self {
            account,
            dialog: None,
            name,
            picture: None,
            problem: None,
            is_saving: false,
            _name: events,
        }
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.first()
            {
                let _ = this.update_in(cx, |this, window, cx| this.load(path, window, cx));
            }
        })
        .detach();
    }

    pub fn load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let (path, svg) = (path.to_owned(), cx.svg_renderer());
        let wanted = path.file_stem().unwrap_or_default().to_string_lossy();
        // file names have dots and capitals
        let wanted = wanted.replace('.', "_").to_lowercase();
        let read = cx.background_executor().spawn(async move {
            let picture = read(&path).ok()??;
            Some((picture.clone(), decode(picture, svg)?))
        });
        cx.spawn_in(window, async move |this, cx| {
            let picture = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.problem = picture.is_none().then(|| NOT_A_PICTURE.into());
                if picture.is_some() && this.name.read(cx).value().is_empty() {
                    let set = |name: &mut InputState, cx: &mut Context<InputState>| {
                        name.set_value(wanted, window, cx);
                    };
                    this.name.update(cx, set);
                }
                this.picture = picture;
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((picture, _)) = self.picture.as_ref().filter(|_| !self.is_saving) else {
            return;
        };
        let (core, account) = (core(cx), self.account);
        let (name, picture) = (self.name.read(cx).value(), picture.clone());
        self.is_saving = true;
        self.problem = None;
        cx.spawn_in(window, async move |this, cx| {
            let added = core.add_emoji(account, &name, picture).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.is_saving = false;
                match (added, this.dialog) {
                    (Ok(()), Some(dialog)) => window.close_dialog_by_id(dialog, cx),
                    (Ok(()), None) => {}
                    (Err(e), _) => this.problem = Some(e.message().into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// `None` if it is no picture that Zulip takes. Looks before it reads all of a large file.
fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut file = std::fs::File::open(path)?;
    let mut picture = vec![];
    file.by_ref().take(16).read_to_end(&mut picture)?;
    use ImageFormat::*;
    if !matches!(format(&picture), Some(Png | Jpeg | Gif | Webp)) {
        return Ok(None);
    }
    file.read_to_end(&mut picture)?;
    Ok(Some(picture))
}

impl Focusable for AddEmoji {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.name.focus_handle(cx)
    }
}

impl Render for AddEmoji {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let name = self.name.read(cx).value();
        // says early what is wrong with a name, but not that there is none yet
        let checked = core(cx).check_emoji_name(self.account, &name);
        let problem = self.problem.clone().or_else(|| {
            let e = checked.as_ref().err().filter(|_| !name.is_empty())?;
            Some(e.message().into())
        });
        let can_save = checked.is_ok() && self.picture.is_some() && !self.is_saving;
        let picture = |size: Pixels, id: &'static str| {
            let picture = self.picture.as_ref().map(|(_, picture)| {
                // with an id, or moving pictures stand still
                img(picture.clone())
                    .id(id)
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            });
            div().size(size).flex_none().children(picture)
        };
        let preview = h_flex()
            .id("emoji-preview")
            .test_support()
            .aria_label("How it looks")
            .gap_4()
            .p_3()
            .rounded(px(6.))
            .bg(theme.muted)
            .child(picture(px(64.), "large"))
            .child(picture(px(22.), "small"));
        v_flex()
            .id("add-emoji-form")
            .test_support()
            .gap_4()
            .child("Everyone in your organization can use it.")
            .child(
                h_flex()
                    .gap_3()
                    .when(self.picture.is_some(), |row| row.child(preview))
                    .child(
                        Button::new("choose-picture")
                            .small()
                            .label(match self.picture {
                                Some(_) => "Choose another picture",
                                None => "Choose a picture",
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child("Name")
                    .child(Input::new(&self.name).aria_label("Name of the emoji")),
            )
            .children(problem.map(|problem| {
                div()
                    .id("add-emoji-problem")
                    .test_support()
                    .role(Role::Alert)
                    .aria_label(problem.clone())
                    .text_size(px(13.))
                    .text_color(theme.danger)
                    .child(problem)
            }))
            .child(
                h_flex().justify_end().child(
                    Button::new("save-emoji")
                        .primary()
                        .label(if self.is_saving { "Adding…" } else { "Add" })
                        .disabled(!can_save)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
            )
    }
}
