use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
}

/// Put `insert` in place of the text from `start` to `end`, then select from `select_start` to
/// `select_end`. All in bytes; the last two count in the new text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub insert: String,
    pub select_start: usize,
    pub select_end: usize,
}

/// Turns a format on or off for the selected text. The numbers have to be between characters.
pub fn toggle_format(text: &str, start: usize, end: usize, format: Format) -> Edit {
    let selected = &text[start..end];
    let is_block = format == Format::Code && selected.contains('\n');
    // spaces next to the marks would show them as they are
    let start = start + (selected.len() - selected.trim_start().len());
    let end = start + selected.trim().len();
    let selected = &text[start..end];
    let (open, close) = match format {
        Format::Bold => ("**", "**"),
        Format::Italic => ("*", "*"),
        Format::Strike => ("~~", "~~"),
        Format::Code if is_block => ("```\n", "\n```"),
        Format::Code => ("`", "`"),
    };
    if let Some(Range { start, end }) = marked(text, start..end, format, open, close) {
        let inner = &text[start + open.len()..end - close.len()];
        return Edit {
            start,
            end,
            insert: inner.to_owned(),
            select_start: start,
            select_end: start + inner.len(),
        };
    }
    Edit {
        start,
        end,
        insert: format!("{open}{selected}{close}"),
        select_start: start + open.len(),
        select_end: start + open.len() + selected.len(),
    }
}

/// The selection with its marks, whether they are selected too or not.
fn marked(
    text: &str,
    selected: Range<usize>,
    format: Format,
    open: &str,
    close: &str,
) -> Option<Range<usize>> {
    let inside = &text[selected.clone()];
    let has = |before: &str, after: &str| match format {
        // two are bold, three are both
        Format::Italic => {
            let stars = |found: usize| found == 1 || found >= 3;
            let start = before.len() - before.trim_end_matches('*').len();
            let end = after.len() - after.trim_start_matches('*').len();
            stars(start) && stars(end)
        }
        _ => before.ends_with(open) && after.starts_with(close),
    };
    if has(&text[..selected.start], &text[selected.end..]) {
        return Some(selected.start - open.len()..selected.end + close.len());
    }
    if inside.len() < open.len() + close.len() {
        return None;
    }
    let starts = inside.len() - inside.trim_start_matches('*').len();
    let ends = inside.len() - inside.trim_end_matches('*').len();
    let is_marked = match format {
        Format::Italic => [starts, ends].iter().all(|n| *n == 1 || *n >= 3),
        _ => inside.starts_with(open) && inside.ends_with(close),
    };
    is_marked.then_some(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `[` and `]` are the ends of the selection.
    fn toggle(text: &str, format: Format) -> String {
        let start = text.find('[').unwrap();
        let end = text.find(']').unwrap() - 1;
        let plain = text.replace(['[', ']'], "");
        let edit = toggle_format(&plain, start, end, format);
        let mut text = plain.clone();
        text.replace_range(edit.start..edit.end, &edit.insert);
        text.insert(edit.select_end, ']');
        text.insert(edit.select_start, '[');
        text
    }

    #[test]
    fn toggles() {
        use Format::*;
        for (off, format, on) in [
            ("a [b] c", Bold, "a **[b]** c"),
            ("a [b] c", Italic, "a *[b]* c"),
            ("a [đỗ] c", Strike, "a ~~[đỗ]~~ c"),
            ("a [b] c", Code, "a `[b]` c"),
            ("a **[b]** c", Italic, "a ***[b]*** c"),
            ("[a\nb]", Code, "```\n[a\nb]\n```"),
            ("a [] c", Bold, "a **[]** c"),
        ] {
            assert_eq!(toggle(off, format), on);
            assert_eq!(toggle(on, format), off);
        }
        assert_eq!(toggle("a[ b ]c", Bold), "a **[b]** c");
        assert_eq!(toggle("[**b**]", Bold), "[b]");
        assert_eq!(toggle("[**b**]", Italic), "*[**b**]*");
        assert_eq!(toggle("[*]", Italic), "*[*]*");
    }
}
