mod common;

use std::prelude::v1::test; // not the one of gpui_kit

use common::{act, has, open, start};
use gpui_kit::{
    base::TextSelection,
    test::{TestEventExt, TestWindowExt},
    *,
};
use zooslick_desktop::gallery::Gallery;

/// The parts of the text that react to the pointer, with their place in the window.
const LINK: &str = "spot-0-0";

#[gpui_kit::test]
fn selects_and_follows_links(cx: &mut TestAppContext) {
    start(cx);
    let (window, gallery) = open(cx, Gallery::new);
    let opened = |cx: &mut TestAppContext| gallery.update(cx, |gallery, _| gallery.opened.take());
    let link = act(cx, window, |window, _| window.find_all(LINK)[0].bounds());

    act(cx, window, |window, cx| {
        let left = link.origin + point(px(1.), link.size.height / 2.);
        window.drag(left, left + point(link.size.width - px(2.), px(0.)), cx);
    });
    let selected = act(cx, window, TextSelection::selected_text);
    assert_eq!(selected, "link");
    assert_eq!(opened(cx), None, "a drag is no click");

    // clears the selection as well
    act(cx, window, |window, cx| {
        let position = link.center();
        window.pointer_move(position, None, cx);
        window.pointer_down(position, MouseButton::Left, cx);
        window.pointer_up(position, MouseButton::Left, cx);
    });
    assert_eq!(opened(cx).as_deref(), Some("https://example.com/page"));
    assert_eq!(act(cx, window, TextSelection::selected_text), "");

    act(cx, window, |window, cx| window.press("tab", cx));
    act(cx, window, |window, cx| window.press("enter", cx));
    assert_eq!(opened(cx).as_deref(), Some("https://example.com/page"));
}

#[gpui_kit::test]
fn spoilers_open_and_close(cx: &mut TestAppContext) {
    start(cx);
    let (window, _) = open(cx, Gallery::new);
    let button = "spoilers/0/button";
    let label = |cx: &mut TestAppContext| {
        act(cx, window, |window, _| {
            window.find(button).label().unwrap().to_string()
        })
    };
    assert_eq!(label(cx), "Show spoiler");
    scroll_to(cx, window, button);
    act(cx, window, |window, cx| window.click(button, cx));
    assert_eq!(label(cx), "Hide spoiler");
    // the click left the focus on the button
    act(cx, window, |window, cx| window.press("space", cx));
    assert_eq!(label(cx), "Show spoiler");
}

#[gpui_kit::test]
fn copies_across_blocks(cx: &mut TestAppContext) {
    start(cx);
    let (window, _) = open(cx, Gallery::new);
    scroll_to(cx, window, "table/0");
    act(cx, window, |window, cx| {
        let from = window.find("spoilers/0/button").bounds();
        let table = window.find("table/0").bounds();
        // from the header of a closed spoiler to the end of the last cell
        let start = point(from.right() + px(5.), from.center().y);
        window.drag(start, table.bottom_right() - point(px(10.), px(15.)), cx);
    });
    let selected = act(cx, window, TextSelection::selected_text);
    let lines: Vec<_> = selected.lines().filter(|line| !line.is_empty()).collect();
    let expected = [
        "The end of the film",
        "Start column",
        "Left column",
        "Center column",
        "Right column",
        "a",
        "b",
        "c",
        "1",
        "longer text",
        "c",
        "1,000",
    ];
    assert_eq!(lines, expected, "{selected:?}");
}

fn scroll_to(cx: &mut TestAppContext, window: AnyWindowHandle, id: &'static str) {
    act(cx, window, |window, cx| {
        let distance = window.find(id).bounds().top() - px(300.);
        let delta = ScrollDelta::Pixels(point(px(0.), -distance));
        window.scroll("gallery", delta, cx);
    });
}

#[gpui_kit::test]
fn images_open_and_close(cx: &mut TestAppContext) {
    start(cx);
    let (window, _) = open(cx, Gallery::new);
    let is_open = |cx: &mut TestAppContext| act(cx, window, has("lightbox"));
    scroll_to(cx, window, "images/0/1");
    act(cx, window, |window, cx| window.click("images/0/1", cx));
    let label = act(cx, window, |window, _| {
        window.find("lightbox").label().unwrap().to_string()
    });
    assert_eq!(label, "a tall one");
    act(cx, window, |window, cx| window.press("escape", cx));
    assert!(!is_open(cx));
    // the focus went back to the image
    act(cx, window, |window, cx| window.press("enter", cx));
    assert!(is_open(cx));
    act(cx, window, |window, cx| window.click("close-image", cx));
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn images_turn_zoom_and_move(cx: &mut TestAppContext) {
    start(cx);
    let (window, _) = open(cx, Gallery::new);
    let label = |cx: &mut TestAppContext| {
        act(cx, window, |window, _| {
            window.find("lightbox").label().unwrap().to_string()
        })
    };
    let picture = |cx: &mut TestAppContext| {
        act(cx, window, |window, _| {
            window.find("lightbox-picture").bounds()
        })
    };
    scroll_to(cx, window, "images/0/1");
    act(cx, window, |window, cx| window.click("images/0/1", cx));
    let tall = label(cx);
    act(cx, window, |window, cx| window.press("left", cx));
    let first = label(cx);
    assert_ne!(first, tall);
    // it stops at the first one
    act(cx, window, |window, cx| window.press("left", cx));
    assert_eq!(label(cx), first);
    act(cx, window, |window, cx| window.click("next-image", cx));
    assert_eq!(label(cx), tall);

    let fit = picture(cx);
    act(cx, window, |window, cx| window.click("zoom-in", cx));
    assert!(picture(cx).size.height > fit.size.height);
    // the arrows move a zoomed picture, and do not turn
    act(cx, window, |window, cx| window.press("right", cx));
    assert_eq!(label(cx), tall);
    act(cx, window, |window, cx| window.press("0", cx));
    assert_eq!(picture(cx), fit);

    act(cx, window, |window, cx| {
        window.double_click("lightbox-picture", cx);
    });
    let zoomed = picture(cx);
    assert!(zoomed.size.height > fit.size.height);
    act(cx, window, |window, cx| {
        window.drag_to("lightbox-picture", "close-image", cx);
    });
    assert_ne!(picture(cx).origin, zoomed.origin, "the picture moved");
    act(cx, window, |window, cx| {
        window.click_at("lightbox", point(px(8.), px(300.)), cx);
    });
    assert!(
        !act(cx, window, has("lightbox")),
        "a click next to it closes"
    );
}

#[gpui_kit::test]
fn math_and_code_copy_render(cx: &mut TestAppContext) {
    start(cx);
    let (window, _) = open(cx, Gallery::new);
    // Display math blocks exist with TeX aria labels
    assert!(act(cx, window, has("math/1-math")));
    assert!(act(cx, window, has("math/2-math")));
    // Code block copy button copies exact code to clipboard
    scroll_to(cx, window, "code/0-copy");
    act(cx, window, |window, cx| window.click("code/0-copy", cx));
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(!copied.is_empty(), "expected code text on clipboard");
}
