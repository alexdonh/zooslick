//! Turns inline nodes into text with styled ranges.

use std::ops::Range;

use gpui_kit::*;
use zooslick_core::content::{CodeSpan, CodeStyle, Image, Inline, Mark, local_time};

use crate::theme::ContentColors;

/// A part of a paragraph. An image stands between the lines, not in them.
#[derive(Debug)]
pub(crate) enum Piece {
    Text(StyledRuns),
    Image(Image),
    Math(String),
}

/// All ranges are bytes of `text`, in order and without overlap, except that spots can nest.
#[derive(Debug, Default)]
pub(crate) struct StyledRuns {
    pub text: String,
    pub styles: Vec<(Range<usize>, HighlightStyle)>,
    pub monospace: Vec<Range<usize>>,
    pub spots: Vec<Spot>,
    pub emoji: Vec<Emoji>,
}

/// A picture in the text, over a character of about its width that is not visible.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Emoji {
    pub range: Range<usize>,
    pub url: String,
    /// What it is when copied, such as `:zulip:`.
    pub text: String,
}

/// Not a space, which could hang over the end of a line.
const EMOJI: &str = "—";

/// Text that does something under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    pub range: Range<usize>,
    pub tooltip: String,
    pub click: Option<Click>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Click {
    Link(String),
    Person(u64),
    Group(u64),
}

/// Without pictures, emoji are their names.
pub(crate) fn flatten(
    content: &[Inline],
    colors: &ContentColors,
    has_pictures: bool,
) -> Vec<Piece> {
    let mut flattener = Flattener {
        colors,
        has_pictures,
        pieces: vec![],
        runs: StyledRuns::default(),
    };
    flattener.add_all(content, Look::default());
    flattener.finish_text();
    flattener.pieces
}

pub(crate) fn code(spans: &[CodeSpan], colors: &ContentColors) -> StyledRuns {
    let mut runs = StyledRuns::default();
    for span in spans {
        let mut style = HighlightStyle::default();
        if span.style != CodeStyle::Plain {
            style.color = Some(colors.code(span.style));
        }
        mark(&mut style, span.mark, colors);
        runs.push(&span.text, style, false);
    }
    // the text ends with a line break, which would show as an empty line
    if runs.text.ends_with('\n') {
        let end = runs.text.len() - 1;
        runs.text.truncate(end);
        runs.styles.retain_mut(|(range, _)| {
            range.end = range.end.min(end);
            range.start < range.end
        });
    }
    runs
}

fn mark(style: &mut HighlightStyle, mark: Option<Mark>, colors: &ContentColors) {
    let (color, background) = match mark {
        None => return,
        Some(Mark::SearchHit) => colors.search_hit,
        Some(Mark::AlertWord) => colors.alert_word,
        Some(Mark::Inserted) => colors.inserted,
        Some(Mark::Deleted) => {
            // not only by color
            style.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            });
            colors.deleted
        }
    };
    style.color = Some(color);
    style.background_color = Some(background);
}

impl StyledRuns {
    pub(crate) fn plain(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    fn push(&mut self, text: &str, style: HighlightStyle, monospace: bool) {
        let start = self.text.len();
        self.text.push_str(text);
        let range = start..self.text.len();
        if range.is_empty() {
            return;
        }
        // GPUI changes the font of whole styled ranges only, so monospace text is always one
        if monospace {
            self.monospace.push(range.clone());
        }
        if monospace || style != HighlightStyle::default() {
            self.styles.push((range, style));
        }
    }
}

/// What the nodes around a text give it.
#[derive(Clone, Copy, Default)]
struct Look {
    style: HighlightStyle,
    monospace: bool,
}

struct Flattener<'a> {
    colors: &'a ContentColors,
    has_pictures: bool,
    pieces: Vec<Piece>,
    runs: StyledRuns,
}

impl Flattener<'_> {
    fn add_all(&mut self, content: &[Inline], look: Look) {
        content.iter().for_each(|inline| self.add(inline, look));
    }

    fn push(&mut self, text: &str, look: Look) {
        self.runs.push(text, look.style, look.monospace);
    }

    fn add(&mut self, inline: &Inline, mut look: Look) {
        let colors = self.colors;
        match inline {
            Inline::Text { text, mark: why } => {
                mark(&mut look.style, *why, colors);
                self.push(text, look);
            }
            // a picture has a line of its own
            Inline::LineBreak
                if self.runs.text.is_empty()
                    && matches!(self.pieces.last(), Some(Piece::Image(_))) => {}
            Inline::LineBreak => self.push("\n", look),
            Inline::Bold(content) => {
                look.style.font_weight = Some(FontWeight::BOLD);
                self.add_all(content, look);
            }
            Inline::Italic(content) => {
                look.style.font_style = Some(FontStyle::Italic);
                self.add_all(content, look);
            }
            Inline::Strike(content) => {
                look.style.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                });
                self.add_all(content, look);
            }
            Inline::Code(content) => self.add_all(content, self.code_look(look)),
            Inline::Link { url, content } => {
                look.style.color = Some(colors.link);
                self.spot(url.clone(), Some(Click::Link(url.clone())), |this| {
                    this.add_all(content, look);
                });
            }
            Inline::UserMention { text, .. }
            | Inline::GroupMention { text, .. }
            | Inline::WildcardMention { text } => {
                look.style.color = Some(colors.mention.0);
                look.style.background_color = Some(colors.mention.1);
                let click = match inline {
                    Inline::UserMention { user_id, .. } => user_id.map(Click::Person),
                    Inline::GroupMention { group_id, .. } => Some(Click::Group(*group_id)),
                    _ => None,
                };
                match click {
                    Some(click) => {
                        let tooltip = match click {
                            Click::Group(_) => "Show members",
                            _ => "Show profile",
                        };
                        self.spot(tooltip.into(), Some(click), |this| this.push(text, look));
                    }
                    None => self.push(text, look),
                }
            }
            Inline::UnicodeEmoji { emoji, .. } => self.push(emoji, look),
            Inline::CustomEmoji { url, text } if self.has_pictures => {
                let start = self.runs.text.len();
                look.style.color = Some(transparent_black());
                look.style.strikethrough = None;
                self.push(EMOJI, look);
                self.runs.emoji.push(Emoji {
                    range: start..self.runs.text.len(),
                    url: url.clone(),
                    text: text.clone(),
                });
            }
            Inline::CustomEmoji { text, .. } => self.push(text, look),
            Inline::InlineImage(image) => {
                self.finish_text();
                self.pieces.push(Piece::Image(image.clone()));
            }
            Inline::Time { seconds, text } => {
                look.style.background_color = Some(colors.code_background);
                self.spot(text.clone(), None, |this| {
                    this.push(&local_time(*seconds), look);
                });
            }
            Inline::Math(tex) => {
                if let Some(segments) = super::math::try_inline_segments(tex) {
                    for (text, italic) in segments {
                        let mut seg_look = look;
                        if italic {
                            seg_look.style.font_style = Some(FontStyle::Italic);
                        }
                        self.push(&text, seg_look);
                    }
                } else {
                    self.finish_text();
                    self.pieces.push(Piece::Math(tex.clone()));
                }
            }
            Inline::UnknownInline(text) => self.push(text, look),
        }
    }

    fn code_look(&self, mut look: Look) -> Look {
        look.monospace = true;
        look.style.background_color = Some(self.colors.code_background);
        look
    }

    fn spot(&mut self, tooltip: String, click: Option<Click>, add: impl FnOnce(&mut Self)) {
        let (piece, start) = (self.pieces.len(), self.runs.text.len());
        add(self);
        // after an image in the link, only what follows it is left here
        let start = if piece == self.pieces.len() { start } else { 0 };
        let range = start..self.runs.text.len();
        if !range.is_empty() {
            self.runs.spots.push(Spot {
                range,
                tooltip,
                click,
            });
        }
    }

    fn finish_text(&mut self) {
        let runs = std::mem::take(&mut self.runs);
        if !runs.text.trim().is_empty() {
            self.pieces.push(Piece::Text(runs));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    fn text(text: &str) -> Inline {
        Inline::Text {
            text: text.into(),
            mark: None,
        }
    }

    fn only(content: &[Inline]) -> StyledRuns {
        let mut pieces = flatten(content, &ContentColors::new(false), true);
        assert_eq!(pieces.len(), 1);
        match pieces.remove(0) {
            Piece::Text(runs) => runs,
            Piece::Image(_) => panic!("an image"),
            Piece::Math(_) => panic!("inline math"),
        }
    }

    #[test]
    fn styles_add_up() {
        let colors = ContentColors::new(false);
        let marked = Inline::Text {
            text: "từ".into(),
            mark: Some(Mark::AlertWord),
        };
        let runs = only(&[
            text("é "),
            Inline::Bold(vec![Inline::Link {
                url: "https://a.example/".into(),
                content: vec![
                    text("ab"),
                    Inline::Code(vec![text("cd")]),
                    Inline::LineBreak,
                    marked,
                ],
            }]),
            text(" end"),
        ]);
        assert_eq!(runs.text, "é abcd\ntừ end");
        let ranges: Vec<_> = runs
            .styles
            .iter()
            .map(|(r, _)| &runs.text[r.clone()])
            .collect();
        assert_eq!(ranges, ["ab", "cd", "\n", "từ"]);
        assert!(
            runs.styles
                .iter()
                .all(|(_, style)| style.font_weight == Some(FontWeight::BOLD))
        );
        assert_eq!(runs.styles[0].1.color, Some(colors.link));
        assert_eq!(runs.styles[3].1.color, Some(colors.alert_word.0));
        // the same ends as the styled range, or the font does not change
        assert_eq!(runs.monospace, [runs.styles[1].0.clone()]);
        let [spot] = &runs.spots[..] else {
            panic!("{:?}", runs.spots)
        };
        assert_eq!(&runs.text[spot.range.clone()], "abcd\ntừ");
    }

    #[test]
    fn mentions_open_who_they_are_about() {
        let person = |user_id| Inline::UserMention {
            user_id,
            silent: false,
            text: "@Bob".into(),
        };
        let group = Inline::GroupMention {
            group_id: 5,
            silent: true,
            text: "makers".into(),
        };
        let everyone = Inline::WildcardMention {
            text: "@all".into(),
        };
        let runs = only(&[person(Some(9)), person(None), group, everyone]);
        assert_eq!(runs.text, "@Bob@Bobmakers@all");
        let spots = runs.spots.into_iter();
        let spots: Vec<_> = spots.map(|spot| (spot.range, spot.click)).collect();
        let wanted = [
            (0..4, Some(Click::Person(9))),
            (8..14, Some(Click::Group(5))),
        ];
        assert_eq!(spots, wanted);
    }

    #[test]
    fn images_split_the_text() {
        let image = Inline::InlineImage(Image {
            url: "https://a.example/i.png".into(),
            original: None,
            width: None,
            height: None,
            animated: false,
            loading: false,
            alt: None,
        });
        let link = Inline::Link {
            url: "https://a.example/".into(),
            content: vec![text("one"), image, text("two")],
        };
        let pieces = flatten(&[text("see "), link], &ContentColors::new(true), true);
        let [Piece::Text(before), Piece::Image(_), Piece::Text(after)] = &pieces[..] else {
            panic!("{pieces:?}")
        };
        assert_eq!(before.text, "see one");
        assert_eq!(after.text, "two");
        assert_eq!(after.spots[0].range, 0..3);
    }

    #[test]
    fn text_after_an_image_starts_without_an_empty_line() {
        let image = Inline::InlineImage(Image {
            url: "https://a.example/i.png".into(),
            original: None,
            width: None,
            height: None,
            animated: false,
            loading: false,
            alt: None,
        });
        let content = [text("one"), image, Inline::LineBreak, text("two")];
        let pieces = flatten(&content, &ContentColors::new(true), true);
        let [Piece::Text(_), Piece::Image(_), Piece::Text(after)] = &pieces[..] else {
            panic!("{pieces:?}")
        };
        assert_eq!(after.text, "two");
    }

    #[test]
    fn code_has_no_empty_last_line() {
        let span = |text: &str, style| CodeSpan {
            text: text.into(),
            style,
            mark: None,
        };
        let spans = [span("fn", CodeStyle::Keyword), span("\n", CodeStyle::Error)];
        let runs = code(&spans, &ContentColors::new(false));
        assert_eq!(runs.text, "fn");
        assert_eq!(runs.styles.len(), 1);
    }
}
