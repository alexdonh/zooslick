//! Draws the content of messages.

mod flatten;
pub(crate) mod poll;
mod text;

use std::{collections::HashSet, rc::Rc};

use gpui_kit::{
    component::{ActiveTheme, Icon, Sizable, h_flex, v_flex},
    prelude::*,
    *,
};
use zoolip_core::content::{Align, Block, CodeSpan, Image, Inline, TableRow};

use crate::{icons::IconName, image_loader::Picture, settings::Density, theme::ContentColors};
use flatten::{Piece, StyledRuns, flatten};
use text::RichText;

pub enum ContentEvent {
    OpenLink(String),
    OpenImage(Image),
    /// Pass its key in `open_spoilers` from now on, or no longer.
    ToggleSpoiler(SharedString),
}

pub type Handler = Rc<dyn Fn(ContentEvent, &mut Window, &mut App)>;

/// The largest size of a picture in a message.
const PICTURE: Size<f32> = size(360., 270.);

/// `id` has to be unique in the window. Pictures come from the server of `account`. Opened spoilers are kept by the caller, because a list
/// forgets what is in its rows while they are out of view.
pub fn message_content(
    id: impl Into<SharedString>,
    blocks: &[Block],
    account: Option<i64>,
    open_spoilers: &HashSet<SharedString>,
    handler: Handler,
    cx: &App,
) -> Div {
    let drawing = Drawing {
        account,
        open_spoilers,
        handler,
        colors: ContentColors::new(cx.theme().mode.is_dark()),
        cx,
    };
    let (size, line) = Density::of(cx).text();
    drawing
        .blocks(&id.into(), blocks)
        .text_size(size)
        .line_height(line)
}

struct Drawing<'a> {
    account: Option<i64>,
    open_spoilers: &'a HashSet<SharedString>,
    handler: Handler,
    colors: ContentColors,
    cx: &'a App,
}

impl Drawing<'_> {
    /// Ids are paths in the tree, so that they stay the same when a spoiler opens.
    fn blocks(&self, path: &str, blocks: &[Block]) -> Div {
        let blocks = blocks.iter().enumerate();
        v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .children(blocks.map(|(i, block)| self.block(format!("{path}/{i}"), block)))
    }

    fn block(&self, path: String, block: &Block) -> AnyElement {
        let theme = self.cx.theme();
        match block {
            Block::Paragraph(content) => self.inlines(&path, content).into_any_element(),
            Block::Heading { level, content } => {
                let (size, line) = match level {
                    1 => (22., 30.),
                    2 => (20., 28.),
                    3 => (18., 26.),
                    4 => (16., 24.),
                    _ => (15., 22.),
                };
                self.inlines(&path, content)
                    .text_size(px(size))
                    .line_height(px(line))
                    .font_weight(FontWeight::BOLD)
                    .into_any_element()
            }
            Block::ListBlock { start, items } => {
                let item = |(i, blocks): (usize, &Vec<Block>)| {
                    let label = match start {
                        Some(start) => format!("{}.", u64::from(*start) + i as u64),
                        None => "•".into(),
                    };
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap_2()
                        .child(div().min_w(px(20.)).flex_none().text_right().child(label))
                        .child(self.blocks(&format!("{path}/{i}"), blocks).flex_1())
                };
                v_flex()
                    .w_full()
                    .gap_1()
                    .children(items.iter().enumerate().map(item))
                    .into_any_element()
            }
            Block::Quote(blocks) => div()
                .w_full()
                .pl_3()
                .border_l_4()
                .border_color(theme.border)
                .child(self.blocks(&path, blocks))
                .into_any_element(),
            Block::CodeBlock { language, spans } => self.code(path, language.as_deref(), spans),
            Block::Spoiler { header, body } => self.spoiler(path, header, body),
            Block::Table(rows) => self.table(path, rows),
            Block::Rule => div()
                .w_full()
                .h(px(1.))
                .my_1()
                .bg(theme.border)
                .into_any_element(),
            Block::Images(images) => h_flex()
                .w_full()
                .flex_wrap()
                .items_start()
                .gap_2()
                .children(
                    images
                        .iter()
                        .enumerate()
                        .map(|(i, image)| self.picture(format!("{path}/{i}"), image)),
                )
                .into_any_element(),
            Block::Video { url } => {
                let name = url.rsplit('/').next().unwrap_or(url);
                self.link_card(path, url, self.video_box().child(name.to_owned()))
            }
            Block::VideoLink { url, preview } => {
                let play = Icon::new(IconName::Play).large().text_color(white());
                let picture = self.account.map(|id| Picture::new(id, preview.clone()));
                let card = v_flex()
                    .w(px(PICTURE.width))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.muted)
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(PICTURE.width * 9. / 16.))
                            .children(picture)
                            .child(
                                h_flex().absolute().inset_0().justify_center().child(
                                    div()
                                        .p_3()
                                        .rounded_full()
                                        .bg(black().opacity(0.6))
                                        .child(play),
                                ),
                            ),
                    )
                    .child(div().px_2().py_1().truncate().child(url.clone()));
                self.link_card(path, url, card)
            }
            Block::LinkPreview {
                url,
                image,
                title,
                description,
            } => {
                let runs = self.link_runs(title.as_deref().unwrap_or(url), url);
                let picture = self.account.zip(image.clone()).map(|(id, image)| {
                    let picture = Picture::new(id, image);
                    div()
                        .size(px(80.))
                        .rounded(px(4.))
                        .overflow_hidden()
                        .child(picture)
                });
                v_flex()
                    .max_w(px(480.))
                    .gap_1()
                    .pl_3()
                    .border_l_4()
                    .border_color(theme.border)
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.link)
                            .child(self.text(format!("{path}/title"), runs)),
                    )
                    .children(description.as_deref().map(|text| {
                        self.text(format!("{path}/description"), StyledRuns::plain(text))
                    }))
                    .children(picture)
                    .into_any_element()
            }
            Block::MathBlock(tex) => self.code_box(path, StyledRuns::plain(tex)),
            Block::UnknownBlock(text) => {
                self.text(path, StyledRuns::plain(text)).into_any_element()
            }
        }
    }

    fn text(&self, id: String, runs: StyledRuns) -> RichText {
        let id = ElementId::Name(id.into());
        RichText::new(id, runs, self.account, self.handler.clone(), self.cx)
    }

    fn inlines(&self, path: &str, content: &[Inline]) -> Div {
        let pieces = flatten(content, &self.colors, self.account.is_some())
            .into_iter()
            .enumerate();
        v_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .children(pieces.map(|(i, piece)| match piece {
                Piece::Text(runs) => self.text(format!("{path}:{i}"), runs).into_any_element(),
                Piece::Image(image) => self.picture(format!("{path}:{i}"), &image),
            }))
    }

    fn code(&self, path: String, language: Option<&str>, spans: &[CodeSpan]) -> AnyElement {
        let code = self.code_box(path, flatten::code(spans, &self.colors));
        let Some(language) = language else {
            return code;
        };
        v_flex()
            .w_full()
            .gap_1()
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(self.cx.theme().muted_foreground)
                    .child(language.to_owned()),
            )
            .child(code)
            .into_any_element()
    }

    /// Long lines scroll instead of breaking.
    fn code_box(&self, path: String, runs: StyledRuns) -> AnyElement {
        let theme = self.cx.theme();
        div()
            .id(ElementId::Name(format!("{path}-box").into()))
            .w_full()
            .p_2()
            .rounded(px(4.))
            .border_1()
            .border_color(theme.border)
            .bg(self.colors.code_background)
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .font_family(theme.mono_font_family.clone())
            .text_size(px(13.))
            .line_height(px(19.))
            .whitespace_nowrap()
            .child(div().flex().child(self.text(path, runs)))
            .into_any_element()
    }

    fn spoiler(&self, path: String, header: &[Block], body: &[Block]) -> AnyElement {
        let theme = self.cx.theme();
        let key = SharedString::from(path);
        let is_open = self.open_spoilers.contains(&key);
        let header = match header {
            [] => div().child("Spoiler"),
            header => self.blocks(&format!("{key}/header"), header),
        };
        let icon = match is_open {
            true => IconName::ChevronDown,
            false => IconName::ChevronRight,
        };
        let (handler, clicked) = (self.handler.clone(), key.clone());
        let ring = theme.ring;
        // only the button turns it over: the header can have links and text to select
        let button = h_flex()
            .id(ElementId::Name(format!("{key}/button").into()))
            .test_support()
            .role(Role::Button)
            .aria_label(if is_open {
                "Hide spoiler"
            } else {
                "Show spoiler"
            })
            .aria_expanded(is_open)
            .tab_index(0)
            .size(px(22.))
            .flex_none()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(|style| style.bg(theme.accent))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(move |_, window, cx| {
                handler(ContentEvent::ToggleSpoiler(clicked.clone()), window, cx);
            })
            .child(Icon::new(icon).small());
        v_flex()
            .w_full()
            .p_2()
            .gap_2()
            .rounded(px(4.))
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_1()
                    .child(button)
                    .child(header.flex_1().min_w_0()),
            )
            .when(is_open, |spoiler| {
                let body = self.blocks(&format!("{key}/body"), body);
                spoiler.child(div().w_full().pl(px(26.)).child(body))
            })
            .into_any_element()
    }

    fn table(&self, path: String, rows: &[TableRow]) -> AnyElement {
        let border = self.cx.theme().border;
        let columns = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
        let cells = rows.iter().enumerate().flat_map(|(y, row)| {
            let path = &path;
            (0..columns).map(move |x| {
                // with `text_align`, clicks and the selection would miss the letters
                let cell = div()
                    .flex()
                    .px_2()
                    .py_1()
                    .border_r_1()
                    .border_b_1()
                    .border_color(border)
                    .when(row.is_header, |cell| {
                        cell.font_weight(FontWeight::BOLD)
                            .bg(self.colors.code_background)
                    });
                let Some(content) = row.cells.get(x) else {
                    return cell;
                };
                let cell = match content.align {
                    Align::Start | Align::Left => cell,
                    Align::Center => cell.justify_center(),
                    Align::Right => cell.justify_end(),
                };
                let content = self.inlines(&format!("{path}/{y}/{x}"), &content.content);
                cell.child(content.w_auto().max_w(px(400.)))
            })
        });
        div()
            .id(ElementId::Name(format!("{path}-box").into()))
            .w_full()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .child(
                div().flex().child(
                    div()
                        .id(ElementId::Name(path.clone().into()))
                        .test_support()
                        .flex_none()
                        .grid()
                        .grid_cols_max_content(columns as u16)
                        .border_t_1()
                        .border_l_1()
                        .border_color(border)
                        .children(cells),
                ),
            )
            .into_any_element()
    }

    /// Has its size from the start, so that nothing moves when the picture comes.
    fn picture(&self, path: String, image: &Image) -> AnyElement {
        let theme = self.cx.theme();
        let alt = image.alt.clone().unwrap_or_else(|| "Image".into());
        let text = if image.loading { "Loading…" } else { &alt };
        let place = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .text_color(theme.muted_foreground)
            .text_size(px(13.))
            .child(text.to_owned());
        let picture = match self.account {
            Some(account) if !image.loading => Picture::new(account, image.url.clone())
                .fit(ObjectFit::Contain)
                .fallback(place)
                .into_any_element(),
            _ => place.into_any_element(),
        };
        let size = fit(image.width, image.height);
        let (handler, ring, image) = (self.handler.clone(), theme.ring, image.clone());
        div()
            .id(ElementId::Name(path.into()))
            .test_support()
            .role(Role::Button)
            .aria_label(alt)
            .tab_index(0)
            .flex_none()
            .max_w_full()
            .w(px(size.width))
            .h(px(size.height))
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(ring))
            .on_click(move |_, window, cx| {
                handler(ContentEvent::OpenImage(image.clone()), window, cx);
            })
            .child(picture)
            .into_any_element()
    }

    fn video_box(&self) -> Div {
        let theme = self.cx.theme();
        h_flex()
            .max_w(px(PICTURE.width))
            .p_2()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .overflow_hidden()
            .child(Icon::new(IconName::Play).small())
    }

    fn link_card(&self, path: String, url: &str, card: Div) -> AnyElement {
        let (handler, ring, url) = (self.handler.clone(), self.cx.theme().ring, url.to_owned());
        card.id(ElementId::Name(path.into()))
            .test_support()
            .role(Role::Link)
            .aria_label(url.clone())
            .tab_index(0)
            .cursor_pointer()
            .focus_visible(move |style| style.border_color(ring))
            .on_click(move |_, window, cx| {
                handler(ContentEvent::OpenLink(url.clone()), window, cx);
            })
            .into_any_element()
    }

    fn link_runs(&self, text: &str, url: &str) -> StyledRuns {
        StyledRuns {
            spots: vec![flatten::Spot {
                range: 0..text.len(),
                tooltip: url.into(),
                click: Some(flatten::Click::Link(url.into())),
            }],
            ..StyledRuns::plain(text)
        }
    }
}

/// Smaller if needed, never larger. Very flat pictures still get a visible height.
fn fit(width: Option<u32>, height: Option<u32>) -> Size<f32> {
    let (Some(width @ 1..), Some(height @ 1..)) = (width, height) else {
        return size(240., 180.);
    };
    let (width, height) = (width as f32, height as f32);
    let scale = (PICTURE.width / width).min(PICTURE.height / height).min(1.);
    size((width * scale).max(24.), (height * scale).max(24.))
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn pictures_fit() {
        assert_eq!(fit(Some(1920), Some(1080)), size(360., 202.5));
        assert_eq!(fit(Some(100), Some(2700)), size(24., 270.));
        assert_eq!(fit(Some(40), Some(30)), size(40., 30.));
        assert_eq!(fit(Some(0), Some(30)), size(240., 180.));
        assert_eq!(fit(None, None), size(240., 180.));
    }
}
