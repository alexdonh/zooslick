//! The topic name of a new thread, taken from the message it starts from.

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    Error,
    content::{self, Block, Image, Inline},
    store::TopicKey,
};

/// In code points, like the server's own limit.
const LONGEST: usize = 50;

pub(crate) struct Source<'a> {
    /// By the person, or empty.
    pub wanted: &'a str,
    pub content: &'a [Block],
    pub sender: &'a str,
    /// Since 1970.
    pub sent: i64,
    /// Of the server.
    pub max_length: usize,
    /// How the server shows messages without a topic, such as "general chat".
    pub empty_topic: &'a str,
}

/// Matches none of `existing`, or the reply would land in an unrelated topic.
pub(crate) fn thread_name(source: &Source, existing: &[TopicKey]) -> String {
    let mut limit = source.max_length.min(LONGEST);
    let mut found = Found::default();
    found.blocks(source.content);
    let candidates = [
        found.text,
        found.file.unwrap_or_default(),
        match found.has_image {
            true => format!("Photo from {}", source.sender),
            false => String::new(),
        },
    ];
    let is_good = |name: &String, limit| {
        !name.is_empty() && !is_reserved(&cut(name, limit), source.empty_topic)
    };
    let wanted = Some(clean(source.wanted)).filter(|name| is_good(name, source.max_length));
    if wanted.is_some() {
        limit = source.max_length;
    }
    let mut automatic = candidates.iter().map(|text| clean(text));
    let name = wanted.or_else(|| automatic.find(|name| is_good(name, limit)));
    let name = name.unwrap_or_else(|| {
        let time = content::local_short(source.sent);
        clean(&format!("Thread from {}, {time}", source.sender))
    });

    // a resolved thread still owns its name
    let taken: Vec<_> = existing
        .iter()
        .map(|topic| TopicKey::new(without_mark(&topic.name)))
        .collect();
    let mut unique = cut(&name, limit);
    for number in 2.. {
        if !taken.contains(&TopicKey::new(&*unique)) {
            break;
        }
        let end = format!(" ({number})");
        unique = cut(&name, limit.saturating_sub(end.len())) + &end;
    }
    unique
}

/// The server takes these for no topic at all.
fn is_reserved(name: &str, empty_topic: &str) -> bool {
    let name = TopicKey::new(name);
    ["(no topic)", empty_topic]
        .map(TopicKey::new)
        .contains(&name)
}

/// What the topic is called after a person gave it another name; `None` if there is nothing to
/// do. A resolved thread stays resolved. Refuses names that would put the messages into the
/// channel or into another thread, as nobody could take them apart again.
pub(crate) fn new_name(
    topic: &str,
    wanted: &str,
    existing: &[TopicKey],
    max_length: usize,
    empty_topic: &str,
) -> Result<Option<String>, Error> {
    let own = without_mark(topic);
    let mark = if topic.starts_with("✔ ") {
        "✔ "
    } else {
        ""
    };
    let limit = max_length.saturating_sub(mark.chars().count());
    let name = cut(without_mark(&clean(wanted)), limit);
    if name.is_empty() {
        return Ok(None);
    }
    if is_reserved(&name, empty_topic) {
        return Err(Error::ReservedName);
    }
    let key = TopicKey::new(&*name);
    let others = existing.iter().map(|topic| without_mark(&topic.name));
    if key != TopicKey::new(own) && others.map(TopicKey::new).any(|other| other == key) {
        return Err(Error::NameTaken);
    }
    Ok(Some(format!("{mark}{name}")).filter(|name| name != topic))
}

#[derive(Default)]
struct Found {
    text: String,
    /// Of the first image that has one.
    file: Option<String>,
    has_image: bool,
}

impl Found {
    fn blocks(&mut self, blocks: &[Block]) {
        for (i, block) in blocks.iter().enumerate() {
            match block {
                // "Alice said:"
                Block::Paragraph(content)
                    if matches!(blocks.get(i + 1), Some(Block::Quote(_)))
                        && matches!(
                            content.first(),
                            Some(Inline::UserMention { silent: true, .. })
                        ) => {}
                Block::Paragraph(content) | Block::Heading { content, .. } => self.inlines(content),
                Block::ListBlock { items, .. } => items.iter().for_each(|item| self.blocks(item)),
                Block::Spoiler { header, .. } => self.blocks(header),
                Block::Table(rows) => {
                    for cell in rows.iter().flat_map(|row| &row.cells) {
                        self.inlines(&cell.content);
                        self.text.push(' ');
                    }
                }
                Block::Images(images) => images.iter().for_each(|image| self.image(image)),
                Block::MathBlock(text) | Block::UnknownBlock(text) => self.text += text,
                Block::Quote(_)
                | Block::CodeBlock { .. }
                | Block::Rule
                | Block::Video { .. }
                | Block::VideoLink { .. }
                | Block::LinkPreview { .. } => {}
            }
            self.text.push(' ');
        }
    }

    fn inlines(&mut self, content: &[Inline]) {
        for inline in content {
            match inline {
                Inline::LineBreak => self.text.push(' '),
                Inline::Bold(content)
                | Inline::Italic(content)
                | Inline::Strike(content)
                | Inline::Code(content)
                | Inline::Link { content, .. } => self.inlines(content),
                Inline::UserMention { text, .. }
                | Inline::GroupMention { text, .. }
                | Inline::WildcardMention { text } => {
                    self.text += text.strip_prefix('@').unwrap_or(text);
                }
                Inline::Text { text, .. }
                | Inline::CustomEmoji { text, .. }
                | Inline::Math(text)
                | Inline::UnknownInline(text) => self.text += text,
                Inline::UnicodeEmoji { emoji, .. } => self.text += emoji,
                Inline::Time { seconds, .. } => self.text += &content::local_time(*seconds),
                Inline::InlineImage(image) => self.image(image),
            }
        }
    }

    fn image(&mut self, image: &Image) {
        self.has_image = true;
        if self.file.is_none() {
            self.file = image.alt.clone().filter(|alt| !clean(alt).is_empty());
        }
    }
}

/// One line without characters that nobody sees or that the server refuses.
fn clean(text: &str) -> String {
    let is_hidden = |c: &char| {
        matches!(c, '\u{AD}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    };
    let text: String = text
        .chars()
        .filter(|c| !is_hidden(c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<_> = text.split_whitespace().collect();
    without_mark(&words.join(" ")).to_owned()
}

/// Zulip marks resolved topics with `✔ ` in front.
fn without_mark(name: &str) -> &str {
    name.trim_start_matches(['✔', '\u{FE0F}', ' '])
}

/// After a word if there is one in the second half, and never inside of a character.
fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let (mut end, mut length) = (0, 0);
    let mut word_end = None;
    for (at, part) in text.grapheme_indices(true) {
        if part == " " && length > limit / 2 {
            word_end = Some(at);
        }
        length += part.chars().count();
        // one is for the dots
        if length >= limit {
            break;
        }
        end = at + part.len();
    }
    let end = word_end.unwrap_or(end);
    format!("{}…", text[..end].trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::parse;

    #[test]
    fn renaming_never_joins_or_dissolves_threads() {
        let existing = ["Lunch", "✔ Retro", "Plan", ""].map(TopicKey::new);
        let new = |topic: &str, wanted: &str| {
            let name = new_name(topic, wanted, &existing, 12, "general chat");
            name.map_err(|e| e.to_string())
        };
        let to = |name: &str| Ok(Some(name.to_owned()));
        assert_eq!(new("Lunch", " Dinner\n now "), to("Dinner now"));
        assert_eq!(new("Lunch", "lunch"), to("lunch"));
        assert_eq!(new("✔ Retro", "Review"), to("✔ Review"));
        assert_eq!(new("Lunch", "✔ Dinner"), to("Dinner"));
        for same in ["", " ", "✔ ", "Lunch"] {
            assert_eq!(new("Lunch", same), Ok(None), "{same:?}");
        }
        for (topic, taken) in [("Lunch", "plan"), ("Lunch", "retro"), ("✔ Retro", "LUNCH")] {
            assert_eq!(new(topic, taken), Err(Error::NameTaken.to_string()));
        }
        for reserved in ["General chat", "(no topic)"] {
            assert_eq!(new("Lunch", reserved), Err(Error::ReservedName.to_string()));
        }
        assert_eq!(new("✔ Retro", "a very long name"), to("✔ a very…"));
    }

    fn name_with(html: &str, existing: &[&str]) -> String {
        let realm = "https://chat.example.com".parse().unwrap();
        let source = Source {
            wanted: "",
            content: &parse(html, &realm),
            sender: "Alice",
            sent: 1_798_453_980,
            max_length: 60,
            empty_topic: "general chat",
        };
        let existing: Vec<_> = existing.iter().map(|name| TopicKey::new(*name)).collect();
        let name = thread_name(&source, &existing);
        assert!(name.chars().count() <= LONGEST, "{name}");
        name
    }

    fn name(html: &str) -> String {
        name_with(html, &[])
    }

    fn from_text(text: &str) -> String {
        name(&format!("<p>{text}</p>"))
    }

    #[test]
    fn takes_what_the_person_wrote() {
        for (html, expected) in [
            (
                "<p>Fix <strong>the</strong>  login<br>\npage</p>\n<p>soon</p>",
                "Fix the login page soon",
            ),
            ("<ul>\n<li>one</li>\n<li>two</li>\n</ul>", "one two"),
            (
                "<p><span class=\"user-mention\" data-user-id=\"9\">@Bob</span> look</p>",
                "Bob look",
            ),
            // skipped: a quote with its first line, code, and what a spoiler hides
            (
                "<p><span class=\"user-mention silent\" data-user-id=\"9\">Bob</span> \
                 <a href=\"#narrow/x\">said</a>:</p>\n<blockquote>\n<p>old</p>\n</blockquote>\n\
                 <p>new</p>",
                "new",
            ),
            (
                "<p>see</p>\n<div class=\"codehilite\"><pre><span></span><code>let a;\n</code>\
                 </pre></div>",
                "see",
            ),
            (
                "<div class=\"spoiler-block\"><div class=\"spoiler-header\">\n<p>The end</p>\n\
                 </div><div class=\"spoiler-content\" aria-hidden=\"true\">\n<p>secret</p>\n\
                 </div></div>",
                "The end",
            ),
        ] {
            assert_eq!(name(html), expected, "{html}");
        }
    }

    #[test]
    fn has_no_marks_and_hidden_characters() {
        assert_eq!(from_text("✔ ✔ done"), "done");
        assert_eq!(from_text("a\u{200B}b\u{202E}\u{7}c"), "ab c");
        assert!(from_text("\u{200B}").starts_with("Thread from Alice, "));
    }

    #[test]
    fn is_short() {
        let word = "abcdefghi ";
        assert_eq!(from_text(&word.repeat(5)), word.repeat(5).trim());
        assert_eq!(
            from_text(&word.repeat(6)),
            format!("{}…", word.repeat(5).trim())
        );
        // no words to cut between
        assert_eq!(from_text(&"a".repeat(80)), format!("{}…", "a".repeat(49)));
        assert_eq!(
            from_text(&format!("a {}", "b".repeat(80))),
            format!("a {}…", "b".repeat(47))
        );
        // code points, not bytes; both spellings of the accents
        assert_eq!(from_text("Đỗ xe ở đâu?"), "Đỗ xe ở đâu?");
        let accents = from_text(&"o\u{302}\u{301}".repeat(40));
        assert_eq!(accents, format!("{}…", "o\u{302}\u{301}".repeat(16)));
        let family = "👨‍👩‍👧";
        assert_eq!(
            from_text(&family.repeat(20)),
            format!("{}…", family.repeat(9))
        );
    }

    #[test]
    fn falls_back() {
        let emoji = "<p><span aria-label=\"tada\" class=\"emoji emoji-1f389\" role=\"img\" \
            title=\"tada\">:tada:</span></p>";
        assert_eq!(name(emoji), "🎉");
        for reserved in ["(No Topic)", "General Chat"] {
            assert!(from_text(reserved).starts_with("Thread from Alice, "));
        }
        assert_eq!(from_text("general chat rules"), "general chat rules");

        let image = |alt: Option<&str>| {
            let image = Image {
                url: "https://chat.example.com/a.png".into(),
                original: None,
                width: None,
                height: None,
                animated: false,
                loading: false,
                alt: alt.map(Into::into),
            };
            let source = Source {
                wanted: "",
                content: &[Block::Images(vec![image])],
                sender: "Alice",
                sent: 0,
                max_length: 60,
                empty_topic: "",
            };
            thread_name(&source, &[])
        };
        assert_eq!(image(Some("plan.png")), "plan.png");
        assert_eq!(image(Some(" ")), "Photo from Alice");
        assert_eq!(image(None), "Photo from Alice");
    }

    #[test]
    fn is_new_in_the_channel() {
        let html = "<p>Lunch</p>";
        assert_eq!(name_with(html, &["lunches"]), "Lunch");
        assert_eq!(name_with(html, &["LUNCH"]), "Lunch (2)");
        assert_eq!(name_with(html, &["lunch", "Lunch (2)"]), "Lunch (3)");
        assert_eq!(name_with(html, &["✔ Lunch"]), "Lunch (2)");
        let long = "a".repeat(80);
        let first = from_text(&long);
        assert_eq!(
            name_with(&format!("<p>{long}</p>"), &[&first]),
            format!("{}… (2)", "a".repeat(45))
        );
    }
}
