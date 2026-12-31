use std::collections::BTreeMap;

use html5ever::{ParseOpts, QualName, local_name, ns, parse_fragment, tendril::TendrilSink};
use insta::assert_debug_snapshot;
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use url::Url;

use super::{parse::unix_seconds, *};
use crate::store::{Conversation, Store, tests::snapshot};

fn realm() -> Url {
    Url::parse("https://zulip.example.com").unwrap()
}

fn blocks(html: &str) -> Vec<Block> {
    parse(html, &realm())
}

/// HTML that Zulip 13.5 made, from `POST /messages/render`.
#[test]
fn server_html() {
    let json = include_str!("../../tests/fixtures/rendered_13.5.json");
    let cases: BTreeMap<String, String> = serde_json::from_str(json).unwrap();
    for (name, html) in cases {
        assert_debug_snapshot!(name.replace(' ', "_"), blocks(&html));
        check_text(&html, &blocks(&html));
    }
}

/// Previews and uploads, after `api_docs/message-formatting.md`.
#[test]
fn media() {
    assert_debug_snapshot!(
        "images",
        blocks(concat!(
            r#"<p>two</p><div class="message_inline_image"><a href="/user_uploads/1/a/b.png" title="b.png">"#,
            r#"<img data-original-dimensions="1920x1080" data-original-content-type="image/png" "#,
            r#"src="/user_uploads/thumbnail/1/a/b.png/840x560.webp"></a></div>"#,
            r#"<div class="message_inline_image"><a href="https://example.com/c.gif">"#,
            r#"<img class="image-loading-placeholder" data-animated="true" src="/static/spinner.png"></a></div>"#,
            r#"<p>one</p><div class="message_inline_image"><a href="/d.png"><img src="/d.png"></a></div>"#,
        ))
    );
    assert_debug_snapshot!(
        "inline_image",
        blocks(concat!(
            r#"<p>see <img alt="example image" class="inline-image" data-original-dimensions="1050x700" "#,
            r#"data-original-src="/user_uploads/1/a/b.png" src="/user_uploads/thumbnail/1/a/b.png/840x560.webp"></p>"#,
        ))
    );
    assert_debug_snapshot!(
        "videos",
        blocks(concat!(
            r#"<div class="message_inline_image message_inline_video"><a href="/user_uploads/1/v.mp4">"#,
            r#"<video preload="metadata" src="/user_uploads/1/v.mp4">"#,
            "\n</video></a></div>",
            r#"<div class="youtube-video message_inline_image"><a data-id="x" href="https://youtu.be/x">"#,
            r#"<img src="https://img.example/x.jpg"></a></div>"#,
        ))
    );
    assert_debug_snapshot!(
        "audio",
        blocks(concat!(
            r#"<p><audio controls preload="metadata" src="/user_uploads/1/a.mp3" title="a song"></audio>"#,
            r#"<audio controls data-original-url="https://example.com/b.mp3" src="https://cdn.example/x"></audio></p>"#,
        ))
    );
    assert_debug_snapshot!(
        "link_preview",
        blocks(concat!(
            r#"<div class="message_embed"><a class="message_embed_image" href="https://example.com/" "#,
            r#"style="background-image: url(&quot;https://img.example/a(1).png&quot;)"></a>"#,
            r#"<div class="data-container"><div class="message_embed_title"><a href="https://example.com/">T</a></div>"#,
            r#"<div class="message_embed_description">D</div></div></div>"#,
        ))
    );
    assert_debug_snapshot!(
        "search_hits",
        blocks(concat!(
            r#"<p>a <span class="highlight">hit</span> <strong><span class="highlight">bo</span>ld</strong></p>"#,
            r#"<div class="codehilite"><pre><code><span class="k">f<span class="highlight">n</span></span></code></pre></div>"#,
        ))
    );
}

#[test]
fn unknown_things_keep_their_text() {
    let text = |s: &str| Inline::Text {
        text: s.into(),
        mark: None,
    };
    let unknown = |s: &str| Inline::UnknownInline(s.into());
    for (html, expected) in [
        (
            "<p>a<blink>b<b>c</b></blink>d</p>",
            Block::Paragraph(vec![text("a"), unknown("bc"), text("d")]),
        ),
        (
            r#"<div class="hologram"><p>a</p>b</div>"#,
            Block::UnknownBlock("ab".into()),
        ),
        (
            r#"<div class="message_inline_image">text<img src="/x"></div>"#,
            Block::UnknownBlock("text".into()),
        ),
        (
            r#"<p><span class="katex">x</span></p>"#,
            Block::Paragraph(vec![unknown("x")]),
        ),
        (
            r#"<p><span class="user-group-mention">@x</span></p>"#,
            Block::Paragraph(vec![unknown("@x")]),
        ),
        (
            r#"<p><span class="emoji emoji-zz">:x:</span></p>"#,
            Block::Paragraph(vec![unknown(":x:")]),
        ),
        (
            r#"<p><time datetime="soon">x</time></p>"#,
            Block::Paragraph(vec![unknown("x")]),
        ),
    ] {
        assert_eq!(blocks(html), [expected], "{html}");
    }
    assert_eq!(blocks(""), []);
    assert_eq!(blocks("<p>\n</p>\n<!-- x --><p><br>\n</p>"), []);
}

/// All text in the document. `drawn` tells whether to include what KaTeX drew from its source.
fn in_dom(html: &str, drawn: bool) -> String {
    fn walk(node: &Handle, drawn: bool, out: &mut String) {
        let mut open = vec![node.clone()];
        while let Some(node) = open.pop() {
            if let NodeData::Text { contents } = &node.data {
                out.push_str(&contents.borrow());
            }
            if let NodeData::Element { name, attrs, .. } = &node.data
                && &*name.local == "span"
                && !drawn
            {
                let katex = attrs.borrow().iter().any(|a| a.value.contains("katex"));
                if let Some(source) = katex.then(|| source(&node)).flatten() {
                    walk(&source, drawn, out);
                    continue;
                }
            }
            open.extend(node.children.borrow().iter().rev().cloned());
        }
    }
    fn source(node: &Handle) -> Option<Handle> {
        if let NodeData::Element { name, .. } = &node.data
            && &*name.local == "annotation"
        {
            return Some(node.clone());
        }
        node.children.borrow().iter().find_map(source)
    }
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let dom = parse_fragment(
        RcDom::default(),
        ParseOpts::default(),
        context,
        vec![],
        false,
    );
    let mut out = String::new();
    walk(&dom.one(html).document, drawn, &mut out);
    out
}

/// All text in the tree.
fn shown(blocks: &[Block]) -> String {
    fn inlines(content: &[Inline]) -> String {
        let text = |inline: &Inline| match inline {
            Inline::Text { text, .. }
            | Inline::UserMention { text, .. }
            | Inline::GroupMention { text, .. }
            | Inline::WildcardMention { text }
            | Inline::UnicodeEmoji { text, .. }
            | Inline::Time { text, .. }
            | Inline::Math(text)
            | Inline::UnknownInline(text) => text.clone(),
            Inline::Bold(inner)
            | Inline::Italic(inner)
            | Inline::Strike(inner)
            | Inline::Code(inner)
            | Inline::Link { content: inner, .. } => inlines(inner),
            // not text in the document either
            Inline::LineBreak | Inline::CustomEmoji { .. } | Inline::InlineImage(_) => {
                String::new()
            }
        };
        content.iter().map(text).collect()
    }
    let text = |block: &Block| match block {
        Block::Paragraph(content) | Block::Heading { content, .. } => inlines(content),
        Block::ListBlock { items, .. } => items.iter().map(|item| shown(item)).collect(),
        Block::Quote(inner) => shown(inner),
        Block::CodeBlock { spans, .. } => spans.iter().map(|s| &*s.text).collect(),
        Block::Spoiler { header, body } => shown(header) + &shown(body),
        Block::Table(rows) => {
            let cells = rows.iter().flat_map(|row| &row.cells);
            cells.map(|cell| inlines(&cell.content)).collect()
        }
        Block::LinkPreview {
            title, description, ..
        } => [title, description]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        Block::MathBlock(text) | Block::UnknownBlock(text) => text.clone(),
        Block::Rule | Block::Images(_) | Block::Video { .. } | Block::VideoLink { .. } => {
            String::new()
        }
    };
    blocks.iter().map(text).collect()
}

/// Nothing is lost and nothing is added. What KaTeX drew may be missing, but where a formula
/// makes no sense, such as in code, all of its text is kept.
#[track_caller]
fn check_text(html: &str, blocks: &[Block]) {
    // Without space, which has no meaning between blocks. Sorted, because a spoiler's header
    // comes first even when it is written last.
    let sorted = |text: String| {
        let mut chars: Vec<_> = text.chars().filter(|c| !c.is_whitespace()).collect();
        chars.sort_unstable();
        chars
    };
    let contains = |all: &[char], some: &[char]| {
        let mut all = all.iter();
        some.iter().all(|c| all.any(|other| other == c))
    };
    let shown = sorted(shown(blocks));
    assert!(
        contains(&shown, &sorted(in_dom(html, false))),
        "lost: {html:?}"
    );
    assert!(
        contains(&sorted(in_dom(html, true)), &shown),
        "added: {html:?}"
    );
}

/// Zulip's own tags and classes, in places where they make no sense.
#[test]
fn random_html_keeps_its_text() {
    const OPEN: &[&str] = &[
        "<p>",
        "<b>",
        "<em>",
        "<del>",
        "<code>",
        "<pre>",
        "<br>",
        "<hr>",
        "<h2>",
        "<ul>",
        "<ol>",
        "<ol start=\"-x\">",
        "<li>",
        "<blockquote>",
        "<a>",
        "<a href=\"/x\">",
        "<a href=\"::\">",
        "<table>",
        "<thead>",
        "<tbody>",
        "<tr>",
        "<td>",
        "<th style=\"text-align\">",
        "<math>",
        "<svg>",
        "<blink>",
        "<span>",
        "<div>",
        "<!-- c -->",
        "<img>",
        "<video src=\"/v\">",
        "<img class=\"emoji\" src=\"/x\">",
        "<img src=\"/x\" data-original-dimensions=\"x\">",
        "<annotation encoding=\"application/x-tex\">",
        "<time datetime=\"2026-01-01T00:00:00Z\">",
        "<time datetime=\"T-::Z\">",
        "<div class=\"codehilite\">",
        "<div class=\"spoiler-block\">",
        "<div class=\"spoiler-header\">",
        "<div class=\"spoiler-content\">",
        "<div class=\"message_inline_image\">",
        "<div class=\"message_inline_image embed-video\">",
        "<div class=\"message_embed\">",
        "<div class=\"message_embed_title\">",
        "<a class=\"message_embed_image\" href=\"/x\" style=\"url(\">",
        "<div class=\"message_embed_description\">",
        "<span class=\"highlight\">",
        "<span class=\"katex\">",
        "<span class=\"katex-display\">",
        "<span class=\"hll k\">",
        "<span class=\"user-mention\">",
        "<span class=\"user-mention\" data-user-id=\"*\">",
        "<span class=\"user-group-mention\" data-user-group-id=\"5\">",
        "<span class=\"topic-mention silent\">",
        "<span class=\"emoji\">",
        "<span class=\"emoji emoji-1f389\">",
        "<span class=\"emoji emoji-d800\">",
    ];
    const CLOSE: &[&str] = &[
        "</p>",
        "</b>",
        "</code>",
        "</ul>",
        "</li>",
        "</a>",
        "</table>",
        "</td>",
        "</tr>",
        "</span>",
        "</div>",
        "</blockquote>",
    ];
    const TEXT: &[&str] = &[
        "a", "é", " ", "\n", "&lt;", "&", "<", "👍", "\u{a0}", "word", "\0",
    ];
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 32) as usize % n
    };
    for _ in 0..5_000 {
        let mut html = String::new();
        for _ in 0..below(30) {
            let from = [OPEN, OPEN, CLOSE, TEXT, TEXT][below(5)];
            html += from[below(from.len())];
        }
        let mut tree = blocks(&html);
        check_text(&html, &tree);
        let before = shown(&tree);
        mark_alert_words(&mut tree, &["A".into(), "word a".into(), "é".into()]);
        assert_eq!(shown(&tree), before, "{html:?}");
    }
}

#[test]
fn deep_html_does_not_exhaust_the_stack() {
    for tag in [
        "blockquote",
        "span",
        "b",
        "div",
        "ul><li",
        "table><td",
        "code",
    ] {
        let html = format!("<{tag}>").repeat(3_000) + "end";
        let mut tree = blocks(&html);
        assert!(shown(&tree).ends_with("end"), "{tag}");
        mark_alert_words(&mut tree, &["end".into()]);
    }
}

#[test]
fn alert_words() {
    // marked words are in brackets
    for (text, expected) in [
        ("deploy", "[deploy]"),
        ("Deploy the DEPLOY!", "[Deploy] the [DEPLOY]!"),
        (
            "deployed redeploy pre-deploy",
            "deployed redeploy pre-deploy",
        ),
        (
            "(deploy) \"deploy\", x;deploy.",
            "([deploy]) \"[deploy]\", x;[deploy].",
        ),
        ("a deploy now b", "a [deploy now] b"),
        ("deploy deploy", "[deploy] [deploy]"),
        ("ĐÀ NẴNG đà nẵng", "[ĐÀ NẴNG] [đà nẵng]"),
        ("c++ is c++", "[c++] is [c++]"),
    ] {
        let words = ["deploy", "Deploy now", "đà nẵng", "c++", ""].map(String::from);
        let mut tree = blocks(&format!("<p><em>{text}</em></p>"));
        mark_alert_words(&mut tree, &words);
        let [Block::Paragraph(content)] = &tree[..] else {
            panic!()
        };
        let [Inline::Italic(content)] = &content[..] else {
            panic!()
        };
        let shown = content.iter().map(|inline| match inline {
            Inline::Text {
                text,
                mark: Some(Mark::AlertWord),
            } => format!("[{text}]"),
            Inline::Text { text, mark: None } => text.clone(),
            _ => panic!(),
        });
        assert_eq!(shown.collect::<String>(), expected);
    }
}

#[test]
fn times() {
    for (time, seconds) in [
        ("1970-01-01T00:00:00Z", Some(0)),
        ("2026-12-28T10:33:00Z", Some(1_798_453_980)),
        ("2024-02-29T23:59:59.5Z", Some(1_709_251_199)),
        ("1969-12-31T23:59:59Z", Some(-1)),
        ("2000-03-01T00:00:00Z", Some(951_868_800)),
        ("2026-02-29T00:00:00Z", None),
        ("2026-13-01T00:00:00Z", None),
        ("2026-12-28T24:00:00Z", None),
        ("2026-12-28T10:33:00", None),
        ("2026-12-28T10:33:00+07:00", None),
        ("2026-12-28", None),
        ("2026-+1-01T00:00:00Z", None),
        ("", None),
    ] {
        assert_eq!(unix_seconds(time), seconds, "{time}");
    }
}

#[test]
fn links_into_the_app() {
    let mut snapshot = snapshot();
    snapshot.streams[0].stream_id = 700;
    snapshot.streams[0].name = "2016-élection".into();
    let channels = Store::new(snapshot).channels;
    let topic = |topic: &str, near, with| Destination::Topic {
        channel_id: 3,
        topic: topic.into(),
        near,
        with,
    };
    let channel = |channel_id, near| Destination::Channel { channel_id, near };
    let dm = |ids: &[u64], near| Destination::Dm {
        user_ids: ids.into(),
        near,
    };
    for (link, expected) in [
        ("#narrow/channel/3-general", channel(3, None)),
        ("/#narrow/stream/3/near/5/", channel(3, Some(5))),
        ("#narrow/stream/general", channel(3, None)),
        ("#narrow/stream/2016-.C3.A9lection", channel(700, None)),
        ("#narrow/channel/999-hidden", channel(999, None)),
        (
            "/#narrow/channel/3-general/topic/login.20server.2048/with/1968",
            topic("login server 48", None, Some(1968)),
        ),
        (
            "#narrow/stream/3/subject/a.2Eb.28.29/",
            topic("a.b()", None, None),
        ),
        ("#narrow/channel/3/topic/ünï", topic("ünï", None, None)),
        ("#narrow/channel/3-general/topic/", topic("", None, None)),
        (
            "#narrow/channel/3-general/topic//with/7",
            topic("", None, Some(7)),
        ),
        (
            "#narrow/channel/3-general/topic//near/7",
            topic("", Some(7), None),
        ),
        ("#narrow/dm/8,9-group/near/4", dm(&[8, 9], Some(4))),
        ("#narrow/pm-with/9-bob", dm(&[9], None)),
        ("#narrow/is/mentioned", Destination::Mentions),
        ("#narrow/is/starred", Destination::Starred),
        ("#narrow/is/followed", Destination::Threads),
        (
            "/user_uploads/2/ab/c d.png",
            Destination::Upload {
                path: "2/ab/c%20d.png".into(),
            },
        ),
    ] {
        let url = realm().join(link).unwrap();
        let found = destination(url.as_str(), &realm(), &channels);
        assert_eq!(found, Some(expected), "{link}");
    }
    for link in [
        "https://elsewhere.example/#narrow/is/starred",
        "http://zulip.example.com/#narrow/is/starred",
        "mailto:a@b.example",
        "/",
        "/help/#narrow/is/starred",
        "/?x#narrow/is/starred",
        "#settings/profile",
        "#narrow/",
        "#narrow/is",
        "#narrow/-channel/3",
        "#narrow/channel/unknown",
        "#narrow/channel/3/channel/3",
        "#narrow/channel/3/is/starred",
        "#narrow/channel/3/with/5",
        "#narrow/channel/3/topic/.C3",
        "#narrow/channel/3/topic/.2",
        "#narrow/topic/x",
        "#narrow/dm/x",
        "#narrow/channel/3/near/x",
        "#narrow/search/x",
        "/user_uploads/thumbnail/2/x.png",
        "/user_uploads/2/",
    ] {
        let url = realm().join(link).unwrap();
        assert_eq!(
            destination(url.as_str(), &realm(), &channels),
            None,
            "{link}"
        );
    }
}

#[test]
fn only_uploads_open_in_full() {
    let full = |url: &str, original: &str| {
        let image = Image {
            url: url.into(),
            original: Some(original.into()),
            width: None,
            height: None,
            animated: false,
            loading: false,
            alt: None,
        };
        image.full_url().to_owned()
    };
    let thumbnail = "https://a.example/user_uploads/thumbnail/1/x.png/840x560.webp";
    let upload = "https://a.example/user_uploads/1/x.png";
    assert_eq!(full(thumbnail, upload), upload);
    let preview = "https://a.example/external_content/x";
    assert_eq!(full(preview, "https://b.example/user_uploads/1/x"), preview);
    assert_eq!(full(preview, "https://a.example/help"), preview);
}

#[test]
fn message_addresses_lead_back() {
    let mut snapshot = snapshot();
    let id = snapshot.streams[0].stream_id;
    snapshot.streams[0].name = "a & b/c".into();
    let channels = Store::new(snapshot).channels;
    for topic in ["", "50% done. Tiếng Việt / 東京?", "near/5"] {
        let place = Conversation::topic(id, topic);
        let url = address(&realm(), &channels, 8, &place, 42);
        let expected = Destination::Topic {
            channel_id: id,
            topic: topic.into(),
            near: Some(42),
            with: None,
        };
        assert_eq!(
            destination(&url, &realm(), &channels),
            Some(expected),
            "{url}"
        );
    }
    let url = address(&realm(), &channels, 8, &Conversation::dm(vec![9, 3], 8), 42);
    assert_eq!(url, "https://zulip.example.com/#narrow/dm/3,8,9/near/42");
}

#[test]
fn pictures_need_no_line_breaks() {
    let (one, two) = (
        r#"<img alt="1.png" src="/1.png">"#,
        r#"<img alt="2.png" src="/2.png">"#,
    );
    let shape = |html: &str| -> String {
        let blocks = blocks(html);
        let [Block::Paragraph(inlines)] = &blocks[..] else {
            panic!("{blocks:?}")
        };
        let letter = |inline: &Inline| match inline {
            Inline::InlineImage(_) => 'i',
            Inline::LineBreak => '/',
            _ => 't',
        };
        inlines.iter().map(letter).collect()
    };
    let after_text = format!("<p>hi<br>\n{one}<br>\n{two}</p>");
    assert_eq!(shape(&after_text), "tii");
    assert_eq!(plain_text(&blocks(&after_text)), "hi\n1.png\n2.png");
    assert_eq!(shape(&format!("<p>{one}<br>\n{two}<br>\nhi</p>")), "iit");
    // the text around a picture stays on two lines where pictures go below it
    assert_eq!(shape(&format!("<p>a<br>\n{one}<br>\nb</p>")), "ti/t");
}
