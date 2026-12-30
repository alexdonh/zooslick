//! Turns HTML copied from a browser or document into Zulip markdown.

use html5ever::{
    ParseOpts, QualName, local_name, ns, parse_fragment,
    tendril::{StrTendril, TendrilSink},
};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use super::format::{Edit, fence, is_url};

const MAX_DEPTH: usize = 64;

/// Converts HTML from the clipboard to Zulip markdown. Returns `None` if the HTML carries no
/// formatting beyond plain text, so the caller keeps the clipboard's plain string.
pub fn html_to_markdown(html: &str) -> Option<String> {
    let html = strip_cf_html(html);
    let context = QualName::new(None, ns!(html), local_name!("body"));
    let dom = parse_fragment(
        RcDom::default(),
        ParseOpts::default(),
        context,
        vec![],
        false,
    )
    .one(StrTendril::from(html));
    let mut writer = Writer::default();
    for child in dom.document.children.borrow().iter() {
        writer.children(child, 0);
    }
    let text = collapse_blanks(&writer.out);
    (writer.formatted && !text.is_empty()).then_some(text)
}

/// Pasting an address over selected text makes a link `[text](url)`.
pub fn link_over_selection(text: &str, start: usize, end: usize, pasted: &str) -> Option<Edit> {
    if start >= end {
        return None;
    }
    let url = pasted.trim();
    if !is_url(url) {
        return None;
    }
    let selected = &text[start..end];
    let trimmed = selected.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || is_url(trimmed) {
        return None;
    }
    let start = start + (selected.len() - selected.trim_start().len());
    let end = start + trimmed.len();
    let label = escape_link_label(trimmed);
    let url = escape_link_url(url);
    let insert = format!("[{label}]({url})");
    let at = start + insert.len();
    Some(Edit {
        start,
        end,
        insert,
        select_start: at,
        select_end: at,
    })
}

/// Windows wraps HTML on the clipboard in headers and fragment comments.
fn strip_cf_html(html: &str) -> &str {
    const START: &str = "<!--StartFragment-->";
    const END: &str = "<!--EndFragment-->";
    if let Some(after) = html.find(START).map(|i| &html[i + START.len()..])
        && let Some(end) = after.find(END)
    {
        return &after[..end];
    }
    html
}

#[derive(Default)]
struct Writer {
    out: String,
    formatted: bool,
    list_depth: usize,
}

impl Writer {
    fn children(&mut self, node: &Handle, depth: usize) {
        if depth >= MAX_DEPTH {
            self.push_plain(&plain(node));
            return;
        }
        for child in node.children.borrow().iter() {
            self.node(child, depth + 1);
        }
    }

    fn node(&mut self, node: &Handle, depth: usize) {
        match &node.data {
            NodeData::Text { contents } => self.push_text(&contents.borrow()),
            NodeData::Element { name, .. } => {
                let tag = &*name.local;
                match tag {
                    "script" | "style" | "head" | "meta" | "title" | "noscript" | "link" => {}
                    "br" => self.out.push('\n'),
                    "hr" => {
                        self.formatted = true;
                        self.blank_line();
                        self.out.push_str("---\n\n");
                    }
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        let level = (tag.as_bytes()[1] - b'0') as usize;
                        let body = self.capture(|w| w.children(node, depth));
                        let body = body.trim();
                        if !body.is_empty() {
                            self.formatted = true;
                            self.blank_line();
                            self.out.push_str(&"#".repeat(level));
                            self.out.push(' ');
                            self.out.push_str(body);
                            self.out.push_str("\n\n");
                        }
                    }
                    "p" => {
                        self.blank_line();
                        self.children(node, depth);
                        self.blank_line();
                    }
                    "div" | "section" | "article" | "header" | "footer" | "main" | "nav" => {
                        self.newline();
                        self.children(node, depth);
                        self.newline();
                    }
                    "blockquote" => {
                        let body = self.capture(|w| w.children(node, depth));
                        let body = collapse_blanks(&body);
                        if !body.is_empty() {
                            self.formatted = true;
                            self.blank_line();
                            for line in body.lines() {
                                if line.is_empty() {
                                    self.out.push_str(">\n");
                                } else {
                                    self.out.push_str("> ");
                                    self.out.push_str(line);
                                    self.out.push('\n');
                                }
                            }
                            self.out.push('\n');
                        }
                    }
                    "pre" => self.code_block(node),
                    "code" | "kbd" | "samp" => {
                        let text = plain(node);
                        if !text.is_empty() {
                            self.formatted = true;
                            self.out.push_str(&inline_code(&text));
                        }
                    }
                    "strong" | "b" => {
                        let style = style_of(node);
                        let is_bold = style.bold.unwrap_or(true);
                        self.styled_inline(node, depth, is_bold, false, false);
                    }
                    "em" | "i" => {
                        let style = style_of(node);
                        let is_italic = style.italic.unwrap_or(true);
                        self.styled_inline(node, depth, false, is_italic, false);
                    }
                    "del" | "s" | "strike" => {
                        self.styled_inline(node, depth, false, false, true);
                    }
                    "span" => {
                        let style = style_of(node);
                        self.styled_inline(
                            node,
                            depth,
                            style.bold == Some(true),
                            style.italic == Some(true),
                            style.strike == Some(true),
                        );
                    }
                    "a" => self.link(node, depth),
                    "img" => self.image(node),
                    "ul" => self.list(node, depth, None),
                    "ol" => {
                        let start = attr(node, "start")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(1);
                        self.list(node, depth, Some(start));
                    }
                    "table" => self.table(node, depth),
                    _ => self.children(node, depth),
                }
            }
            _ => {}
        }
    }

    fn styled_inline(
        &mut self,
        node: &Handle,
        depth: usize,
        bold: bool,
        italic: bool,
        strike: bool,
    ) {
        if !bold && !italic && !strike {
            return self.children(node, depth);
        }
        let inner = self.capture(|w| w.children(node, depth));
        if inner.trim().is_empty() {
            self.out.push_str(&inner);
            return;
        }
        let lead = inner.len() - inner.trim_start().len();
        let trail = inner.len() - inner.trim_end().len();
        let core = &inner[lead..inner.len() - trail];
        let mut marks = String::new();
        if bold {
            marks.push_str("**");
        }
        if italic {
            marks.push('*');
        }
        if strike {
            marks.push_str("~~");
        }
        let close: String = marks.chars().rev().collect();
        self.formatted = true;
        self.out.push_str(&inner[..lead]);
        self.out.push_str(&marks);
        self.out.push_str(core);
        self.out.push_str(&close);
        self.out.push_str(&inner[inner.len() - trail..]);
    }

    fn link(&mut self, node: &Handle, depth: usize) {
        let Some(href) = attr(node, "href").map(|s| s.trim().to_owned()) else {
            return self.children(node, depth);
        };
        let is_safe = href.starts_with("http://")
            || href.starts_with("https://")
            || href.starts_with("mailto:")
            || href.starts_with("tel:")
            || href.starts_with("#narrow/");
        if !is_safe {
            return self.children(node, depth);
        }
        let label = self.capture(|w| w.children(node, depth));
        let label = collapse_inline(&label);
        if label.is_empty() || label == href {
            self.out.push_str(&href);
        } else {
            self.formatted = true;
            let label = escape_link_label(&label);
            let url = escape_link_url(&href);
            self.out.push_str(&format!("[{label}]({url})"));
        }
    }

    fn image(&mut self, node: &Handle) {
        let Some(src) = attr(node, "src").map(|s| s.trim().to_owned()) else {
            return;
        };
        let alt = attr(node, "alt").unwrap_or_default();
        let alt = collapse_inline(&alt);
        if src.starts_with("http://") || src.starts_with("https://") {
            self.formatted = true;
            let label = if alt.is_empty() { "image" } else { &alt };
            // Zulip renders `[label](url)` as an inline image; `![...]` shows a literal `!`
            self.out.push_str(&format!(
                "[{}]({})",
                escape_link_label(label),
                escape_link_url(&src)
            ));
        } else if !alt.is_empty() {
            self.push_plain(&alt);
        }
    }

    fn code_block(&mut self, node: &Handle) {
        let text = plain(node);
        let text = text.trim_matches('\n');
        if text.is_empty() {
            return;
        }
        self.formatted = true;
        let lang = code_language(node).unwrap_or_default();
        let fence = fence(text);
        self.blank_line();
        self.out.push_str(&fence);
        self.out.push_str(&lang);
        self.out.push('\n');
        self.out.push_str(text);
        self.out.push('\n');
        self.out.push_str(&fence);
        self.out.push_str("\n\n");
    }

    fn list(&mut self, node: &Handle, depth: usize, mut number: Option<usize>) {
        if self.list_depth == 0 {
            self.blank_line();
        } else {
            self.newline();
        }
        let indent = "  ".repeat(self.list_depth);
        self.list_depth += 1;
        for child in node.children.borrow().iter() {
            if tag_of(child) != Some("li") {
                continue;
            }
            let body = self.capture(|w| w.children(child, depth + 1));
            let body = body.trim();
            if body.is_empty() {
                continue;
            }
            self.formatted = true;
            let bullet = match &mut number {
                Some(n) => {
                    let prefix = format!("{n}. ");
                    *n += 1;
                    prefix
                }
                None => "- ".into(),
            };
            let mut lines = body.lines();
            if let Some(first) = lines.next() {
                self.out.push_str(&indent);
                self.out.push_str(&bullet);
                self.out.push_str(first.trim_start());
                self.out.push('\n');
                for line in lines {
                    if !line.trim().is_empty() {
                        if !line.starts_with(&indent) {
                            self.out.push_str(&indent);
                            self.out.push_str("  ");
                        }
                        self.out.push_str(line);
                        self.out.push('\n');
                    }
                }
            }
        }
        self.list_depth -= 1;
        if self.list_depth == 0 {
            self.out.push('\n');
        }
    }

    fn table(&mut self, node: &Handle, depth: usize) {
        let mut rows = vec![];
        let mut has_th = false;
        collect_rows(node, &mut rows);
        let mut parsed: Vec<Vec<(String, &'static str)>> = vec![];
        for row in rows {
            let mut cells = vec![];
            for cell in row.children.borrow().iter() {
                let Some(tag) = tag_of(cell) else { continue };
                if tag != "th" && tag != "td" {
                    continue;
                }
                if tag == "th" {
                    has_th = true;
                }
                let text = self.capture(|w| w.children(cell, depth + 1));
                let text = collapse_inline(&text).replace('|', "&#124;");
                cells.push((text, cell_align(cell)));
            }
            if !cells.is_empty() {
                parsed.push(cells);
            }
        }
        let cols = parsed.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        // a single-cell layout table is just its text
        if parsed.len() == 1 && cols == 1 && !has_th {
            self.out.push_str(&parsed[0][0].0);
            return;
        }
        self.formatted = true;
        self.blank_line();
        let write_row = |out: &mut String, row: &[(String, &str)]| {
            out.push('|');
            for col in 0..cols {
                let cell = row.get(col).map_or("", |(text, _)| text.as_str());
                out.push(' ');
                out.push_str(cell);
                out.push_str(" |");
            }
            out.push('\n');
        };
        write_row(&mut self.out, &parsed[0]);
        self.out.push('|');
        for col in 0..cols {
            let sep = parsed[0].get(col).map_or("---", |(_, align)| *align);
            self.out.push(' ');
            self.out.push_str(sep);
            self.out.push_str(" |");
        }
        self.out.push('\n');
        for row in &parsed[1..] {
            write_row(&mut self.out, row);
        }
        self.out.push('\n');
    }

    fn capture(&mut self, f: impl FnOnce(&mut Self)) -> String {
        let mut child = Writer {
            out: String::new(),
            formatted: false,
            list_depth: self.list_depth,
        };
        f(&mut child);
        self.formatted |= child.formatted;
        child.out
    }

    fn push_text(&mut self, text: &str) {
        let mut had_space = self.out.is_empty() || self.out.ends_with([' ', '\n']);
        for c in text.chars() {
            if c.is_whitespace() {
                if !had_space {
                    self.out.push(' ');
                    had_space = true;
                }
            } else {
                self.out.push(c);
                had_space = false;
            }
        }
    }

    fn push_plain(&mut self, text: &str) {
        self.push_text(text);
    }

    fn newline(&mut self) {
        let trimmed = self.out.trim_end_matches(' ').len();
        self.out.truncate(trimmed);
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn blank_line(&mut self) {
        let trimmed = self.out.trim_end_matches(' ').len();
        self.out.truncate(trimmed);
        if self.out.is_empty() {
            return;
        }
        if self.out.ends_with("\n\n") {
            return;
        }
        if self.out.ends_with('\n') {
            self.out.push('\n');
        } else {
            self.out.push_str("\n\n");
        }
    }
}

fn collect_rows(node: &Handle, out: &mut Vec<Handle>) {
    for child in node.children.borrow().iter() {
        match tag_of(child) {
            Some("tr") => out.push(child.clone()),
            Some("thead" | "tbody" | "tfoot") => collect_rows(child, out),
            _ => {}
        }
    }
}

fn cell_align(node: &Handle) -> &'static str {
    let align = attr(node, "align").or_else(|| css_prop(node, "text-align"));
    match align.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("center") => ":---:",
        Some("right" | "end") => "---:",
        Some("left" | "start") => ":---",
        _ => "---",
    }
}

#[derive(Default)]
struct InlineStyle {
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
}

fn style_of(node: &Handle) -> InlineStyle {
    let mut out = InlineStyle::default();
    let Some(style) = attr(node, "style") else {
        return out;
    };
    for part in style.split(';') {
        let Some((key, value)) = part.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        match key.as_str() {
            "font-weight" => {
                let is_bold = matches!(value.as_str(), "bold" | "bolder")
                    || value.parse::<u16>().is_ok_and(|w| w >= 600);
                let is_normal = matches!(value.as_str(), "normal" | "lighter")
                    || value.parse::<u16>().is_ok_and(|w| w < 600);
                if is_bold {
                    out.bold = Some(true);
                } else if is_normal {
                    out.bold = Some(false);
                }
            }
            "font-style" => {
                if matches!(value.as_str(), "italic" | "oblique") {
                    out.italic = Some(true);
                } else if value == "normal" {
                    out.italic = Some(false);
                }
            }
            "text-decoration" | "text-decoration-line" if value.contains("line-through") => {
                out.strike = Some(true);
            }
            _ => {}
        }
    }
    out
}

fn css_prop(node: &Handle, wanted: &str) -> Option<String> {
    let style = attr(node, "style")?;
    for part in style.split(';') {
        let (key, value) = part.split_once(':')?;
        if key.trim().eq_ignore_ascii_case(wanted) {
            return Some(value.trim().to_owned());
        }
    }
    None
}

fn code_language(node: &Handle) -> Option<String> {
    let from_class = |node: &Handle| {
        let class = attr(node, "class")?;
        for part in class.split_whitespace() {
            let lang = part
                .strip_prefix("language-")
                .or_else(|| part.strip_prefix("lang-"));
            if let Some(lang) = lang
                && !lang.is_empty()
                && lang
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '#'))
            {
                return Some(lang.to_owned());
            }
        }
        None
    };
    from_class(node).or_else(|| {
        node.children
            .borrow()
            .iter()
            .find(|child| tag_of(child) == Some("code"))
            .and_then(from_class)
    })
}

fn inline_code(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

fn escape_link_label(text: &str) -> String {
    text.replace('[', "\\[").replace(']', "\\]")
}

fn escape_link_url(url: &str) -> String {
    url.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

fn collapse_inline(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collapse_blanks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blanks = 0usize;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            if !out.is_empty() {
                blanks += 1;
            }
        } else {
            if blanks > 0 {
                out.push('\n');
                blanks = 0;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(line);
        }
    }
    out
}

fn tag_of(node: &Handle) -> Option<&str> {
    match &node.data {
        NodeData::Element { name, .. } => Some(&name.local),
        _ => None,
    }
}

fn attr(node: &Handle, wanted: &str) -> Option<String> {
    let NodeData::Element { attrs, .. } = &node.data else {
        return None;
    };
    attrs
        .borrow()
        .iter()
        .find_map(|attr| (&*attr.name.local == wanted).then(|| attr.value.to_string()))
}

fn plain(node: &Handle) -> String {
    let mut out = String::new();
    collect_plain(node, 0, &mut out);
    out
}

fn collect_plain(node: &Handle, depth: usize, out: &mut String) {
    if depth >= MAX_DEPTH {
        return;
    }
    match &node.data {
        NodeData::Text { contents } => out.push_str(&contents.borrow()),
        NodeData::Element { name, .. } => match &*name.local {
            "script" | "style" | "head" => {}
            "br" => out.push('\n'),
            _ => {
                for child in node.children.borrow().iter() {
                    collect_plain(child, depth + 1, out);
                }
            }
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_tables_and_links() {
        let html = r#"
            <p>Read the <a href="https://zulip.com/api/">API docs</a> first.</p>
            <table>
              <thead>
                <tr><th>Name</th><th align="center">Score</th><th style="text-align:right">Notes</th></tr>
              </thead>
              <tbody>
                <tr><td><strong>Alice</strong></td><td>10</td><td>a | b<br>ok</td></tr>
                <tr><td>Bob</td><td><em>8</em></td></tr>
              </tbody>
            </table>
        "#;
        let expected = "\
Read the [API docs](https://zulip.com/api/) first.

| Name | Score | Notes |
| --- | :---: | ---: |
| **Alice** | 10 | a &#124; b ok |
| Bob | *8* |  |";
        assert_eq!(html_to_markdown(html).as_deref(), Some(expected));
    }

    #[test]
    fn converts_lists_headings_quotes_and_code() {
        let html = r#"
            <h2>Plan</h2>
            <ul>
              <li>First <code>x`y</code></li>
              <li>Second<ol start="3"><li>Step</li></ol></li>
            </ul>
            <blockquote><p>Quoted</p></blockquote>
            <pre><code class="language-rust">fn main() {
    println!("hi");
}</code></pre>
        "#;
        let expected = "\
## Plan

- First ``x`y``
- Second
  3. Step

> Quoted

```rust
fn main() {
    println!(\"hi\");
}
```";
        assert_eq!(html_to_markdown(html).as_deref(), Some(expected));
        assert_eq!(
            html_to_markdown("<code>`a`</code>").as_deref(),
            Some("`` `a` ``")
        );
    }

    #[test]
    fn respects_google_docs_and_plain_html() {
        // Google Docs wraps copied paragraphs in `<b style="font-weight:normal">`
        let docs = r#"<b style="font-weight:normal"><span style="font-weight:700">Bold</span> and plain</b>"#;
        assert_eq!(
            html_to_markdown(docs).as_deref(),
            Some("**Bold** and plain")
        );

        // Plain colored spans from a code editor carry no markdown formatting
        let editor = r#"<div style="color:#fff"><span>fn main() {}</span></div>"#;
        assert_eq!(html_to_markdown(editor), None);

        // Windows CF_HTML framing
        let win = "Version:0.9\r\n<!--StartFragment--><a href=\"https://a.example\">A</a><!--EndFragment-->";
        assert_eq!(
            html_to_markdown(win).as_deref(),
            Some("[A](https://a.example)")
        );
    }

    #[test]
    fn link_over_selected_text() {
        let edit = link_over_selection("see docs here", 4, 8, "https://zulip.com").unwrap();
        assert_eq!(
            (edit.start, edit.end, &*edit.insert),
            (4, 8, "[docs](https://zulip.com)")
        );
        assert!(link_over_selection("see docs", 4, 4, "https://zulip.com").is_none());
        assert!(link_over_selection("see docs", 4, 8, "not a url").is_none());
        assert!(link_over_selection("https://a.com", 0, 13, "https://b.com").is_none());
    }
}
