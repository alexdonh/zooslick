//! `--gallery` shows everything a message can have, without an account or a server.

use std::collections::HashSet;

use gpui_kit::{
    component::{ActiveTheme, TitleBar, v_flex},
    prelude::*,
    *,
};
use zooslack_core::content::{
    Align, Block, CodeSpan, CodeStyle, Image, Inline, Mark, TableCell, TableRow,
};

use crate::{
    content::{ContentEvent, message_content},
    icons,
    lightbox::{Lightbox, LightboxEvent},
    theme,
};

pub(crate) fn run() {
    gpui_kit::application().with_assets(icons::Icons).run(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        crate::lightbox::init(cx);
        crate::init_menus(cx);
        let options = TitleBar::window_options();
        gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Zooslack gallery");
            cx.new(|cx| Gallery::new(window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

pub struct Gallery {
    messages: Vec<(&'static str, Vec<Block>)>,
    open_spoilers: HashSet<SharedString>,
    /// The last link that was clicked.
    pub opened: Option<String>,
    lightbox: Option<(Entity<Lightbox>, Subscription)>,
    _appearance: Subscription,
}

impl Gallery {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            messages: messages(),
            open_spoilers: HashSet::new(),
            opened: None,
            lightbox: None,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                component::Theme::sync_system_appearance(Some(window), cx);
            }),
        }
    }

    fn handle(&mut self, event: ContentEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ContentEvent::OpenLink(url) => self.opened = Some(url),
            ContentEvent::OpenImage(image) => {
                let lightbox = cx.new(|cx| Lightbox::new(None, image, window, cx));
                let events = cx.subscribe(&lightbox, |this, _, event, cx| {
                    match event {
                        LightboxEvent::OpenLink(url) => this.opened = Some(url.clone()),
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
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let handler = std::rc::Rc::new(move |event, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.handle(event, window, cx));
        });
        let messages = self.messages.iter().map(|(name, blocks)| {
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(cx.theme().muted_foreground)
                        .child(*name),
                )
                .child(message_content(
                    *name,
                    blocks,
                    None,
                    &self.open_spoilers,
                    handler.clone(),
                    cx,
                ))
        });
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .children(self.lightbox.as_ref().map(|(lightbox, _)| lightbox.clone()))
            .child(TitleBar::new())
            .child(
                div()
                    .id("gallery")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(v_flex().p_4().gap_4().children(messages)),
            )
    }
}

fn text(text: &str) -> Inline {
    Inline::Text {
        text: text.into(),
        mark: None,
    }
}

fn marked(text: &str, mark: Mark) -> Inline {
    Inline::Text {
        text: text.into(),
        mark: Some(mark),
    }
}

fn link(content: Vec<Inline>) -> Inline {
    Inline::Link {
        url: "https://example.com/page".into(),
        content,
    }
}

fn paragraph(content: &str) -> Block {
    Block::Paragraph(vec![text(content)])
}

fn image(alt: Option<&str>, size: Option<(u32, u32)>, loading: bool) -> Image {
    Image {
        url: "https://example.com/image.png".into(),
        original: None,
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
        animated: false,
        loading,
        alt: alt.map(Into::into),
    }
}

fn messages() -> Vec<(&'static str, Vec<Block>)> {
    vec![
        ("text", text_styles()),
        ("mentions and emoji", people()),
        ("headings", (1..=6).map(heading).collect()),
        ("lists", lists()),
        ("quote", vec![quote()]),
        ("code", code()),
        ("spoilers", spoilers()),
        ("table", vec![table()]),
        (
            "rule",
            vec![paragraph("above"), Block::Rule, paragraph("below")],
        ),
        ("images", images()),
        ("videos", videos()),
        ("link previews", previews()),
        (
            "math",
            vec![
                Block::Paragraph(vec![
                    text("where "),
                    Inline::Math("x^2 + y^2 = r^2".into()),
                    text(" and "),
                    Inline::Math(r"\frac{\alpha}{\beta}".into()),
                ]),
                Block::MathBlock(r"\int_0^1 \frac{x}{2}\,dx = \frac{1}{4}".into()),
                Block::MathBlock(
                    r"\sum_{k=1}^{n} k^2 = \frac{n(n+1)(2n+1)}{6}, \quad \sqrt{a^2 + b^2}".into(),
                ),
            ],
        ),
        (
            "unknown",
            vec![
                Block::Paragraph(vec![
                    text("before "),
                    Inline::UnknownInline("something new".into()),
                    text(" after"),
                ]),
                Block::UnknownBlock("a whole new block".into()),
            ],
        ),
    ]
}

fn text_styles() -> Vec<Block> {
    let long = "A long link that goes on and on, so that it does not fit on one line of the \
        window and has to break somewhere in the middle of all these words";
    vec![
        Block::Paragraph(vec![
            text("Plain, "),
            Inline::Bold(vec![text("bold")]),
            text(", "),
            Inline::Italic(vec![text("italic")]),
            text(", "),
            Inline::Bold(vec![Inline::Italic(vec![text("both")])]),
            text(", "),
            Inline::Strike(vec![text("gone")]),
            text(", "),
            Inline::Code(vec![text("let code = 1;")]),
            text(" and a "),
            link(vec![text("link")]),
            text("."),
            Inline::LineBreak,
            text("The second line, with "),
            Inline::Bold(vec![link(vec![
                text("a bold link and "),
                Inline::Code(vec![text("code")]),
            ])]),
            text(". Tiếng Việt, 中文, العربية."),
        ]),
        Block::Paragraph(vec![link(vec![text(long)]), text(".")]),
        Block::Paragraph(vec![
            text("A "),
            marked("search hit", Mark::SearchHit),
            text(" and an "),
            marked("alert word", Mark::AlertWord),
            text(". It was "),
            Inline::Time {
                seconds: 1_798_453_980,
                text: "2026-12-28T17:33:00+07:00".into(),
            },
            text("."),
        ]),
    ]
}

fn people() -> Vec<Block> {
    let user = |silent, name: &str| Inline::UserMention {
        user_id: Some(9),
        silent,
        text: name.into(),
    };
    let group = |silent, name: &str| Inline::GroupMention {
        group_id: 4,
        silent,
        text: name.into(),
    };
    let everyone = |name: &str| Inline::WildcardMention { text: name.into() };
    let emoji = |emoji: &str, name: &str| Inline::UnicodeEmoji {
        emoji: emoji.into(),
        text: name.into(),
    };
    vec![
        Block::Paragraph(vec![
            user(false, "@Bob"),
            text(" silent "),
            user(true, "Bob"),
            text(" group "),
            group(false, "@design"),
            text(" silent "),
            group(true, "design"),
            text(" everyone "),
            everyone("@all"),
            text(" "),
            everyone("@topic"),
        ]),
        Block::Paragraph(vec![
            emoji("🎉", ":tada:"),
            text(" "),
            emoji("🇻🇳", ":flag_vietnam:"),
            text(" "),
            emoji("👩‍👩‍👧", ":family:"),
            text(" custom "),
            Inline::CustomEmoji {
                url: "https://example.com/zulip.png".into(),
                text: ":zulip:".into(),
            },
        ]),
    ]
}

fn heading(level: u8) -> Block {
    Block::Heading {
        level,
        content: vec![text(&format!("Heading {level} "))],
    }
}

fn lists() -> Vec<Block> {
    let nested = Block::ListBlock {
        start: None,
        items: vec![vec![paragraph("inner")], vec![paragraph("one more")]],
    };
    vec![
        Block::ListBlock {
            start: None,
            items: vec![vec![paragraph("first")], vec![paragraph("second"), nested]],
        },
        Block::ListBlock {
            start: Some(9),
            items: vec![vec![paragraph("nine")], vec![paragraph("ten")]],
        },
    ]
}

fn quote() -> Block {
    Block::Quote(vec![
        paragraph("Said once."),
        Block::Quote(vec![paragraph("Said twice.")]),
    ])
}

fn code() -> Vec<Block> {
    let block = |language: Option<&str>, spans: &[(&str, CodeStyle)]| Block::CodeBlock {
        language: language.map(Into::into),
        spans: spans
            .iter()
            .map(|(text, style)| CodeSpan {
                text: (*text).into(),
                style: *style,
                mark: text.contains("hit").then_some(Mark::SearchHit),
            })
            .collect(),
    };
    use CodeStyle::*;
    vec![
        block(
            Some("Python"),
            &[
                ("# a comment\n", Comment),
                ("def", Keyword),
                (" ", Plain),
                ("greet", Function),
                ("(", Plain),
                ("name", Name),
                (": ", Plain),
                ("str", Type),
                (") ", Plain),
                ("->", Operator),
                (" ", Plain),
                ("int", Type),
                (":\n    ", Plain),
                ("return", Keyword),
                (" ", Plain),
                ("\"hello\"", String),
                (" + ", Operator),
                ("42", Number),
                (" ", Plain),
                ("hit", Name),
                (" ", Plain),
                ("$", Error),
                ("\n", Plain),
            ],
        ),
        block(Some("Diff"), &[("-old\n", Deleted), ("+new\n", Inserted)]),
        block(
            None,
            &[(
                "one very long line that has to scroll sideways, because breaking it would make \
                 code much harder to read than it is when every line stays whole, all the way to \
                 the far end\n\nand a short one\n",
                Plain,
            )],
        ),
    ]
}

fn spoilers() -> Vec<Block> {
    vec![
        Block::Spoiler {
            header: vec![Block::Paragraph(vec![
                text("The "),
                Inline::Bold(vec![text("end")]),
                text(" of the film"),
            ])],
            body: vec![paragraph("It was a dream."), quote()],
        },
        Block::Spoiler {
            header: vec![],
            body: vec![paragraph("No header.")],
        },
    ]
}

fn table() -> Block {
    let row = |is_header, texts: [&str; 4]| {
        let aligns = [Align::Start, Align::Left, Align::Center, Align::Right];
        TableRow {
            is_header,
            cells: aligns
                .into_iter()
                .zip(texts)
                .map(|(align, content)| TableCell {
                    align,
                    content: vec![text(content)],
                })
                .collect(),
        }
    };
    Block::Table(vec![
        row(
            true,
            [
                "Start column",
                "Left column",
                "Center column",
                "Right column",
            ],
        ),
        row(false, ["a", "b", "c", "1"]),
        row(false, ["", "longer text", "c", "1,000"]),
    ])
}

fn images() -> Vec<Block> {
    vec![
        Block::Images(vec![
            image(None, Some((1920, 1080)), false),
            image(Some("a tall one"), Some((300, 600)), false),
            image(None, None, true),
        ]),
        Block::Paragraph(vec![
            text("An image "),
            Inline::InlineImage(image(Some("in the text"), Some((200, 60)), false)),
            text("in the text."),
        ]),
    ]
}

fn videos() -> Vec<Block> {
    vec![
        Block::Video {
            url: "https://example.com/user_uploads/1/holiday.mp4".into(),
        },
        Block::VideoLink {
            url: "https://youtu.be/x".into(),
            preview: "https://example.com/x.jpg".into(),
        },
    ]
}

fn previews() -> Vec<Block> {
    let preview = |title: Option<&str>, description: Option<&str>| Block::LinkPreview {
        url: "https://example.com/article".into(),
        image: None,
        title: title.map(Into::into),
        description: description.map(Into::into),
    };
    vec![
        preview(
            Some("An article"),
            Some("What it is about, in a sentence that takes some room."),
        ),
        preview(None, None),
    ]
}
