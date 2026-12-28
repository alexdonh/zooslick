use super::ast::*;

/// Marks the person's alert words. Only call this when the server set `has_alert_word`.
#[allow(dead_code)] // the timeline (P3.8) uses it
pub(crate) fn mark_alert_words(blocks: &mut [Block], words: &[String]) {
    // the longest wins where words overlap
    let mut words: Vec<&str> = words
        .iter()
        .map(|w| &**w)
        .filter(|w| !w.is_empty())
        .collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.len()));
    in_blocks(blocks, &words);
}

fn in_blocks(blocks: &mut [Block], words: &[&str]) {
    for block in blocks {
        match block {
            Block::Paragraph(content) | Block::Heading { content, .. } => {
                in_inlines(content, words);
            }
            Block::ListBlock { items, .. } => {
                items.iter_mut().for_each(|item| in_blocks(item, words));
            }
            Block::Quote(blocks) => in_blocks(blocks, words),
            Block::Spoiler { header, body } => {
                in_blocks(header, words);
                in_blocks(body, words);
            }
            Block::Table(rows) => {
                let cells = rows.iter_mut().flat_map(|row| &mut row.cells);
                cells.for_each(|cell| in_inlines(&mut cell.content, words));
            }
            Block::CodeBlock { spans, .. } => {
                let old = std::mem::take(spans);
                for CodeSpan { text, style, mark } in old {
                    let parts = split(text, mark, words);
                    spans.extend(parts.map(|(text, mark)| CodeSpan { text, style, mark }));
                }
            }
            Block::Rule
            | Block::Images(_)
            | Block::Video { .. }
            | Block::VideoLink { .. }
            | Block::LinkPreview { .. }
            | Block::MathBlock(_)
            | Block::UnknownBlock(_) => {}
        }
    }
}

fn in_inlines(content: &mut Vec<Inline>, words: &[&str]) {
    for inline in std::mem::take(content) {
        match inline {
            Inline::Text { text, mark } => {
                let parts = split(text, mark, words);
                content.extend(parts.map(|(text, mark)| Inline::Text { text, mark }));
                continue;
            }
            mut other => {
                if let Inline::Bold(inner)
                | Inline::Italic(inner)
                | Inline::Strike(inner)
                | Inline::Code(inner)
                | Inline::Link { content: inner, .. } = &mut other
                {
                    in_inlines(inner, words);
                }
                content.push(other);
            }
        }
    }
}

/// Uses the word boundaries of `web/src/alert_words.ts`.
fn split(
    text: String,
    mark: Option<Mark>,
    words: &[&str],
) -> impl Iterator<Item = (String, Option<Mark>)> {
    let mut parts = vec![];
    let mut done = 0;
    let mut before = None;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let starts = before.is_none_or(|c: char| c.is_whitespace() || "(\".,';[".contains(c));
        let end = if mark.is_none() && starts {
            let mut ends = words
                .iter()
                .filter_map(|word| Some(at + prefix(&text[at..], word)?));
            ends.find(|end| {
                let after = text[*end..].chars().next();
                after.is_none_or(|c| c.is_whitespace() || ")\"?!:.,';]".contains(c))
            })
        } else {
            None
        };
        let next = end.unwrap_or(at + c.len_utf8());
        if end.is_some() {
            parts.push((text[done..at].to_owned(), mark));
            parts.push((text[at..next].to_owned(), Some(Mark::AlertWord)));
            done = next;
        }
        before = text[..next].chars().next_back();
        at = next;
    }
    parts.push((text[done..].to_owned(), mark));
    parts.into_iter().filter(|(text, _)| !text.is_empty())
}

/// The length of `word` at the start of `text`, ignoring case.
fn prefix(text: &str, word: &str) -> Option<usize> {
    let mut wanted = word.chars().flat_map(char::to_lowercase).peekable();
    for (i, c) in text.char_indices() {
        if wanted.peek().is_none() {
            return Some(i);
        }
        if !c.to_lowercase().all(|c| wanted.next() == Some(c)) {
            return None;
        }
    }
    wanted.peek().is_none().then_some(text.len())
}
