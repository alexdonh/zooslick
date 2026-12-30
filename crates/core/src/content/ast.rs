// The kinds of nodes follow zulip-flutter, `lib/model/content.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust with fewer, simpler types.

use url::Url;

/// All URLs are absolute.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        /// 1 to 6.
        level: u8,
        content: Vec<Inline>,
    },
    // not `List`, which breaks the generated Kotlin
    ListBlock {
        /// The first number, for numbered lists.
        start: Option<u32>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    CodeBlock {
        language: Option<String>,
        spans: Vec<CodeSpan>,
    },
    Spoiler {
        /// Can be empty.
        header: Vec<Block>,
        body: Vec<Block>,
    },
    Table(Vec<TableRow>),
    Rule,
    /// Previews of linked images that follow each other.
    Images(Vec<Image>),
    /// An uploaded video.
    Video {
        url: String,
    },
    /// A video on another site, such as YouTube.
    VideoLink {
        url: String,
        preview: String,
    },
    LinkPreview {
        url: String,
        image: Option<String>,
        title: Option<String>,
        description: Option<String>,
    },
    /// TeX source.
    MathBlock(String),
    /// The text of something we do not know.
    UnknownBlock(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Inline {
    Text {
        text: String,
        mark: Option<Mark>,
    },
    LineBreak,
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
    Strike(Vec<Inline>),
    Code(Vec<Inline>),
    Link {
        url: String,
        content: Vec<Inline>,
    },
    /// `text` is the name when the message was sent, with `@` unless it is silent.
    UserMention {
        /// Missing in very old messages.
        user_id: Option<u64>,
        silent: bool,
        text: String,
    },
    GroupMention {
        group_id: u64,
        silent: bool,
        text: String,
    },
    /// Everyone in the channel or topic.
    WildcardMention {
        text: String,
    },
    UnicodeEmoji {
        emoji: String,
        /// Such as `:tada:`.
        text: String,
    },
    CustomEmoji {
        url: String,
        /// Such as `:zulip:`.
        text: String,
    },
    InlineImage(Image),
    /// A moment to show in the reader's own time zone.
    Time {
        /// Since 1970.
        seconds: i64,
        /// As written by the sender.
        text: String,
    },
    /// TeX source.
    Math(String),
    /// The text of something we do not know.
    UnknownInline(String),
}

/// Why a piece of text stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Mark {
    SearchHit,
    AlertWord,
    /// In the history of a message.
    Inserted,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CodeSpan {
    pub text: String,
    pub style: CodeStyle,
    pub mark: Option<Mark>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CodeStyle {
    Plain,
    Keyword,
    Name,
    Function,
    Type,
    String,
    Number,
    Comment,
    Operator,
    /// In diffs.
    Inserted,
    /// In diffs.
    Deleted,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TableRow {
    pub is_header: bool,
    pub cells: Vec<TableCell>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TableCell {
    pub align: Align,
    pub content: Vec<Inline>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Align {
    Start,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Image {
    /// What to show in the message, usually a thumbnail.
    pub url: String,
    /// The full image, or the page that the preview links to.
    pub original: Option<String>,
    /// Of the full image, in pixels.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub animated: bool,
    /// The thumbnail is not ready and `url` is a spinner. An event follows when it is.
    pub loading: bool,
    pub alt: Option<String>,
}

impl Image {
    /// What to show when the image is opened. The original of a preview can be a web page, so
    /// only uploads are shown in full.
    pub fn full_url(&self) -> &str {
        let original = self.original.as_deref().unwrap_or(&self.url);
        let is_upload = || {
            let (shown, original) = (Url::parse(&self.url).ok()?, Url::parse(original).ok()?);
            let same_server = shown.origin() == original.origin();
            Some(same_server && original.path().starts_with("/user_uploads/"))
        };
        match is_upload() {
            Some(true) => original,
            _ => &self.url,
        }
    }
}
