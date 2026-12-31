// The meaning of the server's HTML follows zulip-flutter, `lib/model/content.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust; accepts more shapes, and keeps the text of all others.
//
// Also see `api_docs/message-formatting.md` in zulip/zulip.

use std::mem;

use html5ever::{
    ParseOpts, QualName, local_name, ns, parse_fragment,
    tendril::{StrTendril, TendrilSink},
};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use url::Url;

use super::ast::*;

/// Deeper content becomes plain text, so that no message can exhaust the stack.
const MAX_DEPTH: usize = 50;

pub fn parse(html: &str, realm: &Url) -> Vec<Block> {
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let dom = parse_fragment(
        RcDom::default(),
        ParseOpts::default(),
        context,
        vec![],
        false,
    )
    .one(StrTendril::from(html));
    let root = dom.document.children.borrow();
    let mut blocks = vec![];
    for html in root.iter() {
        Parser { realm }.blocks(&html.children.borrow(), 0, &mut blocks);
    }
    blocks
}

struct Parser<'a> {
    realm: &'a Url,
}

impl Parser<'_> {
    fn url(&self, url: &str) -> String {
        self.realm
            .join(url)
            .map_or_else(|_| url.to_owned(), String::from)
    }

    /// Inline nodes between blocks form a paragraph.
    fn blocks(&self, nodes: &[Handle], depth: usize, out: &mut Vec<Block>) {
        let mut paragraph = vec![];
        for node in nodes {
            if is_block(node) {
                end_paragraph(&mut paragraph, out);
                self.block(node, depth, out);
            } else {
                self.inline(node, None, depth, &mut paragraph);
            }
        }
        end_paragraph(&mut paragraph, out);
    }

    fn inner_blocks(&self, node: &Handle, depth: usize) -> Vec<Block> {
        let mut out = vec![];
        self.blocks(&node.children.borrow(), depth + 1, &mut out);
        out
    }

    fn inner_inlines(&self, node: &Handle, mark: Option<Mark>, depth: usize) -> Vec<Inline> {
        let mut out = vec![];
        for child in node.children.borrow().iter() {
            self.inline(child, mark, depth + 1, &mut out);
        }
        out
    }

    fn block(&self, node: &Handle, depth: usize, out: &mut Vec<Block>) {
        if depth >= MAX_DEPTH {
            return out.extend(unknown(node).map(Block::UnknownBlock));
        }
        let name = tag(node);
        let block = match name {
            // displayed formulas come inside paragraphs
            "p" | "li" => return self.blocks(&node.children.borrow(), depth + 1, out),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let mut content = self.inner_inlines(node, None, depth);
                trim(&mut content);
                let level = name.as_bytes()[1] - b'0';
                Some(Block::Heading { level, content })
            }
            "hr" => Some(Block::Rule),
            "ol" | "ul" => Some(self.list(node, depth)),
            "blockquote" => Some(Block::Quote(self.inner_blocks(node, depth))),
            "pre" => Some(code_block(node)),
            "table" => self.table(node, depth),
            "span" => math(node).map(Block::MathBlock),
            _ if has_class(node, "codehilite") => Some(code_block(node)),
            _ if has_class(node, "spoiler-block") => Some(self.spoiler(node, depth)),
            _ if has_class(node, "message_inline_image") => self.media(node),
            _ if has_class(node, "message_embed") => self.link_preview(node),
            _ => None,
        };
        match (block, out.last_mut()) {
            (Some(Block::Images(new)), Some(Block::Images(images))) => images.extend(new),
            (Some(block), _) => out.push(block),
            (None, _) => out.extend(unknown(node).map(Block::UnknownBlock)),
        }
    }

    fn list(&self, node: &Handle, depth: usize) -> Block {
        let start = (tag(node) == "ol").then(|| {
            let start = attr(node, "start").and_then(|s| s.parse().ok());
            start.unwrap_or(1)
        });
        let mut items = vec![];
        for child in node.children.borrow().iter() {
            if tag(child) == "li" {
                items.push(self.inner_blocks(child, depth));
                continue;
            }
            let mut item = vec![];
            self.blocks(std::slice::from_ref(child), depth + 1, &mut item);
            if !item.is_empty() {
                items.push(item);
            }
        }
        Block::ListBlock { start, items }
    }

    fn spoiler(&self, node: &Handle, depth: usize) -> Block {
        let (mut header, mut body) = (vec![], vec![]);
        for child in node.children.borrow().iter() {
            if has_class(child, "spoiler-header") {
                self.blocks(&child.children.borrow(), depth + 1, &mut header);
            } else if has_class(child, "spoiler-content") {
                self.blocks(&child.children.borrow(), depth + 1, &mut body);
            } else {
                self.blocks(std::slice::from_ref(child), depth + 1, &mut body);
            }
        }
        Block::Spoiler { header, body }
    }

    fn table(&self, node: &Handle, depth: usize) -> Option<Block> {
        let mut rows = vec![];
        let mut found = String::new();
        let mut row = |node: &Handle, is_header: bool| {
            let mut cells = vec![];
            for cell in node.children.borrow().iter() {
                if !matches!(tag(cell), "td" | "th") {
                    continue;
                }
                found += &text(cell);
                let style = attr(cell, "style").unwrap_or_default();
                let align = match style.trim_end_matches(';').rsplit(':').next() {
                    Some(value) if style.starts_with("text-align") => match value.trim() {
                        "left" => Align::Left,
                        "center" => Align::Center,
                        "right" => Align::Right,
                        _ => Align::Start,
                    },
                    _ => Align::Start,
                };
                let mut content = self.inner_inlines(cell, None, depth);
                trim(&mut content);
                cells.push(TableCell { align, content });
            }
            rows.push(TableRow { is_header, cells });
        };
        for part in node.children.borrow().iter() {
            match tag(part) {
                "tr" => row(part, false),
                name @ ("thead" | "tbody" | "tfoot") => {
                    for child in part.children.borrow().iter().filter(|c| tag(c) == "tr") {
                        row(child, name == "thead");
                    }
                }
                _ => {}
            }
        }
        same_text(&found, &text(node)).then_some(Block::Table(rows))
    }

    fn media(&self, node: &Handle) -> Option<Block> {
        if !same_text(&text(node), "") {
            return None;
        }
        let link = find(node, |n| tag(n) == "a").and_then(|a| attr(&a, "href"));
        if let Some(video) = find(node, |n| tag(n) == "video") {
            let url = self.url(&attr(&video, "src")?);
            return Some(Block::Video { url });
        }
        let img = find(node, |n| tag(n) == "img")?;
        if has_class(node, "youtube-video") || has_class(node, "embed-video") {
            return Some(Block::VideoLink {
                url: self.url(&link?),
                preview: self.url(&attr(&img, "src")?),
            });
        }
        Some(Block::Images(vec![self.image(&img, link)?]))
    }

    fn image(&self, img: &Handle, original: Option<String>) -> Option<Image> {
        let size = attr(img, "data-original-dimensions");
        let size = size.as_deref().and_then(|s| s.split_once('x'));
        let size = size.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        Some(Image {
            url: self.url(&attr(img, "src")?),
            original: original.map(|url| self.url(&url)),
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
            animated: attr(img, "data-animated").as_deref() == Some("true"),
            loading: has_class(img, "image-loading-placeholder"),
            alt: attr(img, "alt").filter(|alt| !alt.is_empty()),
        })
    }

    fn link_preview(&self, node: &Handle) -> Option<Block> {
        let link = find(node, |n| has_class(n, "message_embed_image"))?;
        let part = |class| {
            let part = find(node, |n| has_class(n, class)).map(|n| text(&n));
            part.filter(|text| !text.trim().is_empty())
        };
        let title = part("message_embed_title");
        let description = part("message_embed_description");
        let found = [&title, &description].map(|t| t.as_deref().unwrap_or_default());
        if !same_text(&found.concat(), &text(node)) {
            return None;
        }
        let style = attr(&link, "style").unwrap_or_default();
        let image = style.split_once("url(").and_then(|(_, rest)| {
            let url = match rest.strip_prefix('"') {
                Some(quoted) => quoted.split_once('"')?.0,
                None => rest.split_once(')')?.0,
            };
            Some(self.url(url))
        });
        Some(Block::LinkPreview {
            url: self.url(&attr(&link, "href")?),
            image,
            title,
            description,
        })
    }

    fn inline(&self, node: &Handle, mark: Option<Mark>, depth: usize, out: &mut Vec<Inline>) {
        if let NodeData::Text { contents } = &node.data {
            let contents = contents.borrow();
            // the server writes a line break as `<br>` and a newline
            let after_break = matches!(out.last(), Some(Inline::LineBreak)) || only_images(out);
            let text = match contents.strip_prefix('\n') {
                Some(rest) if after_break => rest,
                _ => &contents,
            };
            return match out.last_mut() {
                _ if text.is_empty() => {}
                Some(Inline::Text {
                    text: last,
                    mark: m,
                }) if *m == mark => last.push_str(text),
                _ => out.push(Inline::Text {
                    text: text.to_owned(),
                    mark,
                }),
            };
        }
        if depth >= MAX_DEPTH {
            return out.extend(unknown(node).map(Inline::UnknownInline));
        }
        let inner = || self.inner_inlines(node, mark, depth);
        let inline = match tag(node) {
            "" => return, // a comment
            // pictures have a line of their own anyway
            "br" if only_images(out) => return,
            "br" => Some(Inline::LineBreak),
            "strong" | "b" => Some(Inline::Bold(inner())),
            "em" | "i" => Some(Inline::Italic(inner())),
            "del" | "s" => Some(Inline::Strike(inner())),
            "code" => Some(Inline::Code(inner())),
            "a" => attr(node, "href").map(|href| Inline::Link {
                url: self.url(&href),
                content: inner(),
            }),
            "time" => attr(node, "datetime")
                .and_then(|time| unix_seconds(&time))
                .map(|seconds| Inline::Time {
                    seconds,
                    text: text(node),
                }),
            "img" if has_class(node, "emoji") => {
                attr(node, "src")
                    .zip(attr(node, "alt"))
                    .map(|(src, text)| Inline::CustomEmoji {
                        url: self.url(&src),
                        text,
                    })
            }
            "img" => self
                .image(node, attr(node, "data-original-src"))
                .map(Inline::InlineImage),
            "audio" if same_text(&text(node), "") => self.audio(node),
            "span" if has_class(node, "highlight") => {
                for child in node.children.borrow().iter() {
                    self.inline(child, Some(Mark::SearchHit), depth + 1, out);
                }
                return;
            }
            "span" if changed(node).is_some() => {
                for child in node.children.borrow().iter() {
                    self.inline(child, changed(node), depth + 1, out);
                }
                return;
            }
            "span" => span(node),
            _ => None,
        };
        match inline {
            Some(inline) => {
                if is_image(&inline) && matches!(out.last(), Some(Inline::LineBreak)) {
                    out.pop();
                }
                out.push(inline);
            }
            None => out.extend(unknown(node).map(Inline::UnknownInline)),
        }
    }

    /// The documentation asks clients without a player to show a link.
    fn audio(&self, node: &Handle) -> Option<Inline> {
        let url = attr(node, "data-original-url").or_else(|| attr(node, "src"))?;
        let title = attr(node, "title").filter(|title| !title.is_empty());
        let name = url.rsplit('/').next().unwrap_or_default();
        let text = title.unwrap_or_else(|| name.to_owned());
        Some(Inline::Link {
            url: self.url(&url),
            content: vec![Inline::Text { text, mark: None }],
        })
    }
}

fn is_image(inline: &Inline) -> bool {
    matches!(inline, Inline::InlineImage(_))
}

fn only_images(inlines: &[Inline]) -> bool {
    !inlines.is_empty() && inlines.iter().all(is_image)
}

fn changed(node: &Handle) -> Option<Mark> {
    match attr(node, "class")?.as_str() {
        "highlight_text_inserted" => Some(Mark::Inserted),
        "highlight_text_deleted" => Some(Mark::Deleted),
        _ => None,
    }
}

fn span(node: &Handle) -> Option<Inline> {
    let is = |class| has_class(node, class);
    let id = |name| attr(node, name).and_then(|id| id.parse().ok());
    let silent = is("silent");
    if is("user-group-mention") {
        return Some(Inline::GroupMention {
            group_id: id("data-user-group-id")?,
            silent,
            text: text(node),
        });
    }
    let everyone = attr(node, "data-user-id").as_deref() == Some("*");
    if is("topic-mention") || is("user-mention") && (is("channel-wildcard-mention") || everyone) {
        return Some(Inline::WildcardMention { text: text(node) });
    }
    if is("user-mention") {
        return Some(Inline::UserMention {
            user_id: id("data-user-id"),
            silent,
            text: text(node),
        });
    }
    if is("emoji") {
        let class = attr(node, "class")?;
        let mut codes = class
            .split_whitespace()
            .filter_map(|c| c.strip_prefix("emoji-"));
        return Some(Inline::UnicodeEmoji {
            emoji: emoji_from_code(codes.next()?)?,
            text: text(node),
        });
    }
    if is("katex") || is("katex-display") {
        return math(node).map(Inline::Math);
    }
    None
}

/// `code` is hexadecimal, with `-` between characters.
pub(crate) fn emoji_from_code(code: &str) -> Option<String> {
    let chars = code.split('-');
    let mut emoji: String = chars
        .map(|c| char::from_u32(u32::from_str_radix(c, 16).ok()?))
        .collect::<Option<_>>()?;
    // Zulip leaves this out; without it, old symbols such as the heart are drawn as text
    let first = emoji.chars().next()?;
    if first < '\u{1F000}' && !emoji.contains(['\u{FE0F}', '\u{200D}']) {
        emoji.insert(first.len_utf8(), '\u{FE0F}');
    }
    Some(emoji)
}

/// The source, which KaTeX puts next to what it drew.
fn math(node: &Handle) -> Option<String> {
    let source = find(node, |n| {
        tag(n) == "annotation" && attr(n, "encoding").as_deref() == Some("application/x-tex")
    });
    source.map(|n| text(&n))
}

fn code_block(node: &Handle) -> Block {
    let mut spans = vec![];
    // An explicit stack, because highlighted code can be nested in any way.
    let mut open = vec![(node.clone(), CodeStyle::Plain, None)];
    while let Some((node, style, mark)) = open.pop() {
        if let NodeData::Text { contents } = &node.data {
            let text = contents.borrow().to_string();
            match spans.last_mut() {
                Some(CodeSpan {
                    text: last,
                    style: s,
                    mark: m,
                }) if (*s, *m) == (style, mark) => last.push_str(&text),
                _ => spans.push(CodeSpan { text, style, mark }),
            }
            continue;
        }
        let mark = if has_class(&node, "highlight") {
            Some(Mark::SearchHit)
        } else {
            changed(&node).or(mark)
        };
        let classes = attr(&node, "class").unwrap_or_default();
        let style = match tag(&node) {
            "span" => classes.split_whitespace().find_map(code_style),
            _ => None,
        }
        .unwrap_or(style);
        let children = node.children.borrow();
        open.extend(children.iter().rev().map(|c| (c.clone(), style, mark)));
    }
    if let Some(last) = spans.last_mut() {
        if last.text.ends_with('\n') {
            last.text.pop();
        }
        if last.text.is_empty() {
            spans.pop();
        }
    }
    let language = attr(node, "data-code-language");
    CodeBlock { language, spans }
}

use Block::CodeBlock;

/// From the short class names of Pygments, https://pygments.org/docs/tokens/.
fn code_style(class: &str) -> Option<CodeStyle> {
    use CodeStyle::*;
    Some(match class {
        "nf" | "fm" => Function,
        "nc" | "nn" | "ne" | "kt" => Type,
        "gi" => Inserted,
        "gd" => Deleted,
        "err" | "gr" => Error,
        "n" | "p" | "w" => Plain,
        "nb" | "bp" | "nt" | "na" | "nd" | "no" | "nv" | "vc" | "vg" | "vi" | "vm" => Name,
        "ow" | "kn" | "kd" | "kc" | "kp" | "kr" | "k" => Keyword,
        "o" => Operator,
        "s" | "s1" | "s2" | "sa" | "sb" | "sc" | "dl" | "sd" | "se" | "sh" | "si" | "sx" | "sr"
        | "ss" | "ld" => String,
        "m" | "mb" | "mf" | "mh" | "mi" | "mo" | "il" => Number,
        "c" | "c1" | "ch" | "cm" | "cp" | "cpf" | "cs" => Comment,
        _ => return None,
    })
}

fn is_block(node: &Handle) -> bool {
    match tag(node) {
        "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "ol" | "ul"
        | "blockquote" | "pre" | "table" | "div" => true,
        "span" => has_class(node, "katex-display"),
        _ => false,
    }
}

fn end_paragraph(content: &mut Vec<Inline>, out: &mut Vec<Block>) {
    trim(content);
    if !content.is_empty() {
        out.push(Block::Paragraph(mem::take(content)));
    }
}

/// Removes space and line breaks at both ends, which browsers do not show either.
fn trim(content: &mut Vec<Inline>) {
    while let Some(last) = content.last_mut() {
        match last {
            Inline::LineBreak => {}
            Inline::Text { text, .. } => {
                text.truncate(text.trim_ascii_end().len());
                if !text.is_empty() {
                    break;
                }
            }
            _ => break,
        }
        content.pop();
    }
    let blank = content.iter().take_while(|inline| match inline {
        Inline::LineBreak => true,
        Inline::Text { text, .. } => text.trim_ascii().is_empty(),
        _ => false,
    });
    content.drain(..blank.count());
    if let Some(Inline::Text { text, .. }) = content.first_mut() {
        text.drain(..text.len() - text.trim_ascii_start().len());
    }
}

/// The text of a node that we cannot show otherwise. The log gets no text: it is private.
fn unknown(node: &Handle) -> Option<String> {
    let class = attr(node, "class").unwrap_or_default();
    tracing::warn!("unknown message content: <{} class=\"{class}\">", tag(node));
    Some(text(node)).filter(|text| !text.trim().is_empty())
}

fn same_text(a: &str, b: &str) -> bool {
    let solid = |s| str::chars(s).filter(|c| !c.is_whitespace());
    solid(a).eq(solid(b))
}

/// Empty for anything but elements.
fn tag(node: &Handle) -> &str {
    match &node.data {
        NodeData::Element { name, .. } => &name.local,
        _ => "",
    }
}

fn attr(node: &Handle, name: &str) -> Option<String> {
    let NodeData::Element { attrs, .. } = &node.data else {
        return None;
    };
    let attrs = attrs.borrow();
    let attr = attrs.iter().find(|a| &*a.name.local == name)?;
    Some(attr.value.to_string())
}

fn has_class(node: &Handle, class: &str) -> bool {
    attr(node, "class").is_some_and(|c| c.split_whitespace().any(|c| c == class))
}

/// The node and everything in it, in reading order. No recursion: it can be deep.
fn walk(node: &Handle) -> impl Iterator<Item = Handle> {
    let mut open = vec![node.clone()];
    std::iter::from_fn(move || {
        let node = open.pop()?;
        open.extend(node.children.borrow().iter().rev().cloned());
        Some(node)
    })
}

fn find(node: &Handle, is: impl Fn(&Handle) -> bool) -> Option<Handle> {
    walk(node).find(|n| is(n))
}

fn text(node: &Handle) -> String {
    let mut out = String::new();
    for node in walk(node) {
        if let NodeData::Text { contents } = &node.data {
            out.push_str(&contents.borrow());
        }
    }
    out
}

/// Reads `2026-12-28T10:33:00Z`, the only form that the server writes.
pub(super) fn unix_seconds(time: &str) -> Option<i64> {
    let (date, clock) = time.strip_suffix('Z')?.split_once('T')?;
    let numbers = |s: &str, separator| -> Option<[i64; 3]> {
        let digits =
            |n: &str| !n.is_empty() && n.len() <= 4 && n.bytes().all(|b| b.is_ascii_digit());
        let parts = s
            .split(separator)
            .map(|n| digits(n).then(|| n.parse().ok())?);
        parts.collect::<Option<Vec<_>>>()?.try_into().ok()
    };
    let [year, month, day] = numbers(date, '-')?;
    // fractions of a second do not matter
    let clock = clock.split_once('.').map_or(clock, |(whole, _)| whole);
    let [hour, minute, second] = numbers(clock, ':')?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1..=days).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // days since 1970, counting years from March so that the leap day comes last
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let day =
        365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day
            - 719_469;
    Some(((day * 24 + hour) * 60 + minute) * 60 + second)
}

#[cfg(test)]
mod tests {
    #[test]
    fn emoji_from_codes() {
        let emoji = |code| super::emoji_from_code(code).unwrap();
        assert_eq!(emoji("1f389"), "🎉");
        assert_eq!(emoji("2764"), "❤\u{FE0F}");
        assert_eq!(emoji("0031-20e3"), "1\u{FE0F}\u{20E3}");
        assert_eq!(emoji("1f1fb-1f1f3"), "🇻🇳");
        assert_eq!(super::emoji_from_code("x"), None);
    }
}
