use super::{Block, Inline};

/// What a message says, for screen readers and notifications. Spoilers stay closed.
pub fn plain_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    add_blocks(&mut out, blocks);
    out.trim_end().to_owned()
}

fn add_blocks(out: &mut String, blocks: &[Block]) {
    for block in blocks {
        add_block(out, block);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    }
}

fn add_block(out: &mut String, block: &Block) {
    match block {
        Block::Paragraph(content) | Block::Heading { content, .. } => add_inlines(out, content),
        Block::ListBlock { start, items } => {
            for (i, item) in items.iter().enumerate() {
                match start {
                    Some(start) => *out += &format!("{}. ", u64::from(*start) + i as u64),
                    None => *out += "• ",
                }
                add_blocks(out, item);
            }
        }
        Block::Quote(blocks) => add_blocks(out, blocks),
        Block::CodeBlock { spans, .. } => out.extend(spans.iter().map(|span| &*span.text)),
        Block::Spoiler { header, .. } => {
            *out += "Spoiler";
            if !header.is_empty() {
                *out += ": ";
                add_blocks(out, header);
            }
        }
        Block::Table(rows) => {
            for row in rows {
                for (i, cell) in row.cells.iter().enumerate() {
                    if i > 0 {
                        *out += ", ";
                    }
                    add_inlines(out, &cell.content);
                }
                out.push('\n');
            }
        }
        Block::Rule => {}
        Block::Images(images) => {
            let names = images.iter().map(|image| image.alt.as_deref());
            *out += &names
                .map(|name| name.map_or("Image".into(), |name| format!("Image: {name}")))
                .collect::<Vec<_>>()
                .join("\n");
        }
        Block::Video { .. } | Block::VideoLink { .. } => *out += "Video",
        Block::LinkPreview { title, .. } => *out += title.as_deref().unwrap_or_default(),
        Block::MathBlock(text) | Block::UnknownBlock(text) => *out += text,
    }
}

fn add_inlines(out: &mut String, content: &[Inline]) {
    for inline in content {
        match inline {
            Inline::LineBreak => out.push('\n'),
            Inline::Bold(content)
            | Inline::Italic(content)
            | Inline::Strike(content)
            | Inline::Code(content)
            | Inline::Link { content, .. } => add_inlines(out, content),
            Inline::Text { text, .. }
            | Inline::UserMention { text, .. }
            | Inline::GroupMention { text, .. }
            | Inline::WildcardMention { text }
            | Inline::CustomEmoji { text, .. }
            | Inline::Math(text)
            | Inline::UnknownInline(text) => *out += text,
            Inline::UnicodeEmoji { emoji, .. } => *out += emoji,
            Inline::InlineImage(image) => {
                if !out.is_empty() && !out.ends_with(char::is_whitespace) {
                    out.push('\n');
                }
                *out += image.alt.as_deref().unwrap_or("Image");
            }
            Inline::Time { seconds, .. } => *out += &super::local_time(*seconds),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::parse;

    #[test]
    fn keeps_what_can_be_read() {
        let realm = "https://chat.example.com".parse().unwrap();
        let text = |html| plain_text(&parse(html, &realm));
        assert_eq!(text(""), "");
        assert_eq!(
            text("<p>a <strong>b</strong><br>\nc</p>\n<p>d</p>"),
            "a b\nc\nd"
        );
        assert_eq!(
            text("<ol start=\"9\">\n<li>x</li>\n<li>y</li>\n</ol>"),
            "9. x\n10. y"
        );
        let spoiler = "<div class=\"spoiler-block\"><div class=\"spoiler-header\">\n<p>The end</p>\n\
            </div><div class=\"spoiler-content\" aria-hidden=\"true\">\n<p>secret</p>\n</div></div>";
        assert_eq!(text(spoiler), "Spoiler: The end");
    }
}
