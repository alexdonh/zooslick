use std::ops::Range;

use chrono::{DateTime, Local, TimeZone};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Format {
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    BulletList,
    NumberedList,
    Quote,
    Spoiler,
    CodeBlock,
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
    match format {
        Format::Link => return link(text, start, end),
        Format::BulletList => return list(text, start, end, false),
        Format::NumberedList => return list(text, start, end, true),
        Format::Quote => return fenced(text, start, end, "quote"),
        Format::Spoiler => return spoiler(text, start, end),
        Format::CodeBlock => return fenced(text, start, end, ""),
        _ => {}
    }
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
        _ => unreachable!(),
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

/// A backtick fence longer than any run in `text`, at least three backticks.
pub(crate) fn fence(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// A global timestamp that Zulip renders in each reader's own time zone.
pub fn global_time(at: i64) -> String {
    global_time_in(at, &Local)
}

fn global_time_in<Z: TimeZone<Offset: std::fmt::Display>>(at: i64, zone: &Z) -> String {
    match DateTime::from_timestamp(at, 0) {
        Some(time) => format!(
            "<time:{}>",
            time.with_timezone(zone).format("%Y-%m-%dT%H:%M:%S%:z")
        ),
        None => String::new(),
    }
}

/// Turns a poll dialog into `/poll` markdown. `None` when there is no question.
pub fn format_poll(question: &str, options: &[String]) -> Option<String> {
    let question = one_line(question);
    if question.is_empty() {
        return None;
    }
    let mut lines = vec![format!("/poll {question}")];
    for option in options {
        let option = one_line(option);
        if !option.is_empty() {
            lines.push(protect_bullet(&option));
        }
    }
    Some(lines.join("\n"))
}

/// Turns a to-do dialog into `/todo` markdown. `None` when both title and tasks are empty.
pub fn format_todo(title: &str, tasks: &[(String, String)]) -> Option<String> {
    let title = one_line(title);
    let mut items = vec![];
    for (task, desc) in tasks {
        let task = one_line(task);
        if task.is_empty() {
            continue;
        }
        let desc = one_line(desc);
        let task = protect_bullet(&task);
        if desc.is_empty() {
            items.push(task);
        } else {
            items.push(format!("{task}: {desc}"));
        }
    }
    if title.is_empty() && items.is_empty() {
        return None;
    }
    let head = match title.is_empty() {
        true => "/todo".to_owned(),
        false => format!("/todo {title}"),
    };
    if items.is_empty() {
        Some(head)
    } else {
        Some(format!("{head}\n{}", items.join("\n")))
    }
}

fn one_line(text: &str) -> String {
    text.split(['\r', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Zulip's `/poll` and `/todo` strip one leading `-` or `*`, so protect a literal one.
fn protect_bullet(text: &str) -> String {
    match text.starts_with(['-', '*']) {
        true => format!("- {text}"),
        false => text.to_owned(),
    }
}

fn link(text: &str, start: usize, end: usize) -> Edit {
    let selected = &text[start..end];
    let start = start + (selected.len() - selected.trim_start().len());
    let end = start + selected.trim().len();
    let selected = &text[start..end];
    if selected.is_empty() {
        return Edit {
            start,
            end,
            insert: "[](url)".into(),
            select_start: start + 1,
            select_end: start + 1,
        };
    }
    if is_url(selected) {
        return Edit {
            start,
            end,
            insert: format!("[]({selected})"),
            select_start: start + 1,
            select_end: start + 1,
        };
    }
    let insert = format!("[{selected}](url)");
    let url_start = start + selected.len() + 3;
    Edit {
        start,
        end,
        insert,
        select_start: url_start,
        select_end: url_start + 3,
    }
}

pub(super) fn is_url(text: &str) -> bool {
    (text.starts_with("http://") || text.starts_with("https://"))
        && !text.contains(char::is_whitespace)
}

fn strip_list_marker(line: &str, numbered: bool) -> Option<&str> {
    match numbered {
        false => line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")),
        true => strip_number(line),
    }
}

fn list(text: &str, start: usize, end: usize, numbered: bool) -> Edit {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let block = &text[line_start..line_end];
    let lines: Vec<&str> = block.split('\n').collect();
    let has_content = lines.iter().any(|line| !line.trim().is_empty());
    let already = if has_content {
        lines
            .iter()
            .filter(|line| !line.trim().is_empty())
            .all(|line| strip_list_marker(line, numbered).is_some())
    } else {
        lines
            .iter()
            .all(|line| strip_list_marker(line, numbered).is_some())
    };
    let insert = if already {
        lines
            .iter()
            .map(|line| strip_list_marker(line, numbered).unwrap_or(line))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        let mut n = 0usize;
        lines
            .iter()
            .map(|line| {
                if has_content && line.trim().is_empty() {
                    return (*line).to_owned();
                }
                n += 1;
                match numbered {
                    false => format!("- {line}"),
                    true => format!("{n}. {line}"),
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (select_start, select_end) = if start == end && block.is_empty() {
        let at = line_start + insert.len();
        (at, at)
    } else {
        (line_start, line_start + insert.len())
    };
    Edit {
        start: line_start,
        end: line_end,
        insert,
        select_start,
        select_end,
    }
}

fn strip_number(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0)
        .then(|| line[digits..].strip_prefix(". "))
        .flatten()
}

fn fenced(text: &str, start: usize, end: usize, label: &str) -> Edit {
    let selected = &text[start..end];
    let fence = fence(selected);
    let open = format!("{fence}{label}\n");
    let close = format!("\n{fence}");
    if let Some(Range { start, end }) = marked_fenced(text, start..end, label) {
        let inside = &text[start..end];
        let first_nl = inside.find('\n').unwrap();
        let last_nl = inside.rfind('\n').unwrap();
        let inner = &inside[first_nl + 1..last_nl];
        return Edit {
            start,
            end,
            insert: inner.to_owned(),
            select_start: start,
            select_end: start + inner.len(),
        };
    }
    let before = if start > 0 && !text[..start].ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let after = if end < text.len() && !text[end..].starts_with('\n') {
        "\n"
    } else {
        ""
    };
    let insert = format!("{before}{open}{selected}{close}{after}");
    let select_start = start + before.len() + open.len();
    Edit {
        start,
        end,
        insert,
        select_start,
        select_end: select_start + selected.len(),
    }
}

fn marked_fenced(text: &str, selected: Range<usize>, label: &str) -> Option<Range<usize>> {
    // check whether the fence sits immediately outside the selection
    let before = &text[..selected.start];
    let after = &text[selected.end..];
    if let Some(open_line_start) = before
        .strip_suffix('\n')
        .map(|b| b.rfind('\n').map_or(0, |i| i + 1))
    {
        let open_line = &before[open_line_start..before.len() - 1];
        let ticks = open_line.bytes().take_while(|&b| b == b'`').count();
        if ticks >= 3 && &open_line[ticks..] == label {
            let close = format!("\n{}", "`".repeat(ticks));
            if after.starts_with(&close) {
                let end = selected.end + close.len();
                let after_close = &text[end..];
                if after_close.is_empty() || after_close.starts_with('\n') {
                    return Some(open_line_start..end);
                }
            }
        }
    }
    // or inside the selection itself
    let inside = &text[selected.clone()];
    let first_nl = inside.find('\n')?;
    let last_nl = inside.rfind('\n')?;
    if first_nl >= last_nl {
        return None;
    }
    let open_line = &inside[..first_nl];
    let close_line = &inside[last_nl + 1..];
    let ticks = open_line.bytes().take_while(|&b| b == b'`').count();
    (ticks >= 3 && &open_line[ticks..] == label && close_line == "`".repeat(ticks))
        .then_some(selected)
}

fn spoiler(text: &str, start: usize, end: usize) -> Edit {
    let selected = &text[start..end];
    let fence = fence(selected);
    let before = if start > 0 && !text[..start].ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let after = if end < text.len() && !text[end..].starts_with('\n') {
        "\n"
    } else {
        ""
    };
    let header = "Header";
    let prefix = format!("{before}{fence}spoiler ");
    let insert = format!("{prefix}{header}\n{selected}\n{fence}{after}");
    let select_start = start + prefix.len();
    Edit {
        start,
        end,
        insert,
        select_start,
        select_end: select_start + header.len(),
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
    use chrono::FixedOffset;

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
            ("[hello]", CodeBlock, "```\n[hello]\n```"),
            ("[hello]", Quote, "```quote\n[hello]\n```"),
        ] {
            assert_eq!(toggle(off, format), on);
            assert_eq!(toggle(on, format), off);
        }
        assert_eq!(toggle("a[ b ]c", Bold), "a **[b]** c");
        assert_eq!(toggle("[**b**]", Bold), "[b]");
        assert_eq!(toggle("[**b**]", Italic), "*[**b**]*");
        assert_eq!(toggle("[*]", Italic), "*[*]*");
    }

    #[test]
    fn links_lists_and_blocks() {
        use Format::*;
        assert_eq!(toggle("see [docs] here", Link), "see [docs]([url]) here");
        assert_eq!(
            toggle("see [https://zulip.com] here", Link),
            "see [[]](https://zulip.com) here"
        );
        assert_eq!(toggle("a [] b", Link), "a [[]](url) b");

        assert_eq!(toggle("[]", BulletList), "- []");
        assert_eq!(toggle("[]", NumberedList), "1. []");
        assert_eq!(toggle("[one\ntwo]", BulletList), "[- one\n- two]");
        assert_eq!(toggle("[- one\n- two]", BulletList), "[one\ntwo]");
        assert_eq!(toggle("[one\n\ntwo]", NumberedList), "[1. one\n\n2. two]");
        assert_eq!(toggle("[1. one\n\n2. two]", NumberedList), "[one\n\ntwo]");

        assert_eq!(
            toggle("hi [secret] bye", Spoiler),
            "hi \n```spoiler [Header]\nsecret\n```\n bye"
        );
        assert_eq!(
            toggle("[```code```]", CodeBlock),
            "````\n[```code```]\n````"
        );
        assert_eq!(toggle("a [b] c", Quote), "a \n```quote\n[b]\n```\n c");
    }

    #[test]
    fn formats_time_poll_and_todo() {
        let zone = FixedOffset::east_opt(7 * 3600).unwrap();
        assert_eq!(
            global_time_in(1_798_596_000, &zone),
            "<time:2026-12-30T09:00:00+07:00>"
        );
        assert_eq!(format_poll("  ", &["a".into()]), None);
        assert_eq!(
            format_poll(
                "Lunch?",
                &["Pho".into(), " ".into(), "-10°C".into(), "*star*".into()]
            ),
            Some("/poll Lunch?\nPho\n- -10°C\n- *star*".into())
        );
        assert_eq!(format_todo(" ", &[]), None);
        assert_eq!(
            format_todo(
                "Shopping",
                &[
                    ("Milk".into(), "2 cartons".into()),
                    ("Bread".into(), "".into()),
                    ("-item".into(), "note".into()),
                ]
            ),
            Some("/todo Shopping\nMilk: 2 cartons\nBread\n- -item: note".into())
        );
    }
}
