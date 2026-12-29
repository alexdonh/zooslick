//! Text that can be selected across messages, with links in it. gpui-base's `SelectableText`
//! has neither links nor a second font, and hides the selection behind text backgrounds.

use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui_kit::{
    base::{TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun},
    component::{ActiveTheme, tooltip::Tooltip},
    prelude::*,
    *,
};

use super::{
    ContentEvent, Handler,
    flatten::{Click, Emoji, Spot, StyledRuns},
};
use crate::{
    image_loader::Picture,
    people::{ShowGroup, ShowPerson},
};

pub(crate) struct RichText {
    id: ElementId,
    text: SharedString,
    styled: StyledText,
    spots: Vec<Spot>,
    emoji: Vec<Emoji>,
    /// To load the emoji.
    account: Option<i64>,
    handler: Handler,
}

impl RichText {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        runs: StyledRuns,
        account: Option<i64>,
        handler: Handler,
        cx: &App,
    ) -> Self {
        let text = SharedString::from(runs.text);
        let font = &cx.theme().mono_font_family;
        let fonts = runs.monospace.into_iter().map(|r| (r, font.clone()));
        Self {
            id: id.into(),
            styled: StyledText::new(text.clone())
                .with_highlights(runs.styles)
                .with_font_family_overrides(fonts),
            text,
            spots: runs.spots,
            emoji: runs.emoji,
            account,
            handler,
        }
    }

    /// For copying, which without this would find the characters under the emoji.
    fn keep_source(&self, selection: &Selection, cx: &mut App) {
        let is_known = selection.source.borrow().is_some();
        if !is_known && self.emoji.is_empty() {
            return;
        }
        *selection.source.borrow_mut() = Some((self.text.clone(), self.emoji.clone()));
        if !is_known {
            let (drawn, source) = (selection.drawn.clone(), selection.source.clone());
            let copy = move |_: &mut App| match &*source.borrow() {
                Some((text, emoji)) => copied(text, emoji, drawn.borrow().clone()),
                None => String::new(),
            };
            selection.handle.copy_with(copy, cx);
        }
    }

    /// What reacts to the pointer and the keyboard, on top of the text.
    fn spot(&self, index: usize, row: usize, cx: &App) -> AnyElement {
        let spot = &self.spots[index];
        let tooltip = SharedString::from(spot.tooltip.clone());
        let area = div()
            .id(ElementId::Name(format!("spot-{index}-{row}").into()))
            .test_support()
            .size_full()
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        let Some(click) = spot.click.clone() else {
            return area.into_any_element();
        };
        let (color, ring) = (cx.theme().link, cx.theme().ring);
        let handler = self.handler.clone();
        area.cursor_pointer()
            .hover(move |style| style.border_b_1().border_color(color))
            .on_click(move |event, window, cx| {
                // the end of a drag that selects text is no click
                if event.is_keyboard() || !TextSelection::has_selection(window, cx) {
                    match &click {
                        Click::Link(url) => {
                            handler(ContentEvent::OpenLink(url.clone()), window, cx);
                        }
                        Click::Person(id) => window.dispatch_action(Box::new(ShowPerson(*id)), cx),
                        Click::Group(id) => window.dispatch_action(Box::new(ShowGroup(*id)), cx),
                    }
                }
            })
            // a link on several lines is still one link
            .when(row == 0, |area| {
                area.role(Role::Link)
                    .aria_label(self.text[spot.range.clone()].to_owned())
                    .tab_index(0)
                    .focus_visible(move |style| style.border_1().border_color(ring))
            })
            .into_any_element()
    }
}

/// The picture of an emoji, centered on its character and a bit larger.
fn emoji(account: i64, emoji: &Emoji, area: Bounds<Pixels>) -> (AnyElement, Bounds<Pixels>) {
    let side = (area.size.width * 1.35).min(area.size.height);
    let area = Bounds::centered_at(area.center(), size(side, side));
    let name = SharedString::from(emoji.text.clone());
    let picture = Picture::new(account, emoji.url.clone()).fit(ObjectFit::Contain);
    let element = div()
        .id(ElementId::Name(
            format!("emoji-{}", emoji.range.start).into(),
        ))
        .size_full()
        .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
        .child(picture);
    (element.into_any_element(), area)
}

/// The selected part of `text`, with the names of emoji in place of their characters.
fn copied(text: &str, emoji: &[Emoji], selected: Option<Range<usize>>) -> String {
    let Some(Range { mut start, end }) = selected else {
        return String::new();
    };
    let mut copy = String::new();
    let inside = |e: &&Emoji| start <= e.range.start && e.range.end <= end;
    for emoji in emoji.iter().filter(inside).collect::<Vec<_>>() {
        copy += &text[start..emoji.range.start];
        copy += &emoji.text;
        start = emoji.range.end;
    }
    copy + &text[start..end]
}

/// The areas of `range`, one for each line it is on.
fn areas(layout: &TextLayout, range: Range<usize>) -> Vec<Bounds<Pixels>> {
    let ends = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    );
    let (Some(start), Some(end)) = ends else {
        return vec![];
    };
    let (bounds, height) = (layout.bounds(), layout.line_height());
    let rows = ((end.y - start.y) / height).round() as usize;
    (0..=rows)
        .map(|row| {
            let top = start.y + height * row as f32;
            let left = if row == 0 { start.x } else { bounds.left() };
            let right = if row == rows { end.x } else { bounds.right() };
            Bounds::from_corners(point(left, top), point(right, top + height))
        })
        // a range from the start of a line begins, for GPUI, at the end of the one above
        .filter(|area| area.size.width > px(1.))
        .collect()
}

type Source = Rc<RefCell<Option<(SharedString, Vec<Emoji>)>>>;

/// Kept between frames.
#[derive(Clone)]
pub(crate) struct Selection {
    handle: TextSelectionHandle,
    drawn: Rc<RefCell<Option<Range<usize>>>>,
    /// The text and its emoji, once it has had some.
    source: Source,
    // a drag changes the selection without a frame of its own
    _refresh: Rc<Subscription>,
}

impl Element for RichText {
    type RequestLayoutState = Selection;
    type PrepaintState = (Hitbox, Vec<AnyElement>);

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Selection) {
        let id = id.expect("has an id");
        let selection = window.with_element_state(id, |kept: Option<Selection>, window| {
            let selection = kept.unwrap_or_else(|| {
                let handle = TextSelectionHandle::new(self.text.clone(), cx);
                let refresh = handle.refresh_window_on_change(window, cx);
                Selection {
                    handle,
                    drawn: Rc::default(),
                    source: Rc::default(),
                    _refresh: Rc::new(refresh),
                }
            });
            (selection.clone(), selection)
        });
        self.keep_source(&selection, cx);
        let (layout, ()) = self
            .styled
            .request_layout(Some(id), inspector_id, window, cx);
        (layout, selection)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Selection,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled
            .prepaint(id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let mut overlays = vec![];
        for (index, spot) in self.spots.iter().enumerate() {
            let areas = areas(self.styled.layout(), spot.range.clone());
            for (row, area) in areas.into_iter().enumerate() {
                let mut overlay = self.spot(index, row, cx);
                overlay.prepaint_as_root(area.origin, area.size.into(), window, cx);
                overlays.push(overlay);
            }
        }
        if let Some(account) = self.account {
            for one in &self.emoji {
                let areas = areas(self.styled.layout(), one.range.clone());
                // at the start of a line, there is an empty area at the end of the line above
                let Some(area) = areas.last() else { continue };
                let (mut overlay, area) = emoji(account, one, *area);
                overlay.prepaint_as_root(area.origin, area.size.into(), window, cx);
                overlays.push(overlay);
            }
        }
        (hitbox, overlays)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        selection: &mut Selection,
        (hitbox, overlays): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let handle = &selection.handle;
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx)
            .in_paint_order();
        handle.register(registration, window, cx);
        let layout = self.styled.layout().clone();
        let run = TextSelectionRun::new(self.text.clone(), layout.clone(), bounds);
        let projection = handle.update_runs(&[run], cx);
        let selected = projection.ranges().first().cloned().flatten();
        if selection.drawn.replace(selected.clone()) != selected {
            window.refresh();
        }

        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        // the selection goes over the background of code and mentions, but under the letters
        if let Err(e) = layout.paint_background(window, cx) {
            tracing::warn!("cannot draw text: {e}");
        }
        let color = cx.theme().selection;
        for area in selected.map(|r| areas(&layout, r)).unwrap_or_default() {
            window.paint_quad(fill(area, color));
        }
        if let Err(e) = layout.paint_foreground(window, cx) {
            tracing::warn!("cannot draw text: {e}");
        }
        overlays.iter_mut().for_each(|o| o.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test; // not the one of gpui_kit

    use super::*;

    #[test]
    fn copies_the_names_of_emoji() {
        let text = "a — b —";
        let one = |start, text: &str| Emoji {
            range: start..start + "—".len(),
            url: String::new(),
            text: text.into(),
        };
        let emoji = [one(2, ":x:"), one(8, ":y:")];
        assert_eq!(copied(text, &emoji, Some(0..text.len())), "a :x: b :y:");
        assert_eq!(copied(text, &emoji, Some(2..7)), ":x: b");
        assert_eq!(copied(text, &emoji, Some(5..8)), " b ");
        assert_eq!(copied(text, &emoji, None), "");
    }
}
