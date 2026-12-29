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
    flatten::{Spot, StyledRuns},
};

pub(crate) struct RichText {
    id: ElementId,
    text: SharedString,
    styled: StyledText,
    spots: Vec<Spot>,
    handler: Handler,
}

impl RichText {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        runs: StyledRuns,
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
            handler,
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
        let Some(url) = spot.url.clone() else {
            return area.into_any_element();
        };
        let (color, ring) = (cx.theme().link, cx.theme().ring);
        let handler = self.handler.clone();
        area.cursor_pointer()
            .hover(move |style| style.border_b_1().border_color(color))
            .on_click(move |event, window, cx| {
                // the end of a drag that selects text is no click
                if event.is_keyboard() || !TextSelection::has_selection(window, cx) {
                    handler(ContentEvent::OpenLink(url.clone()), window, cx);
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

/// Kept between frames.
#[derive(Clone)]
pub(crate) struct Selection {
    handle: TextSelectionHandle,
    drawn: Rc<RefCell<Option<Range<usize>>>>,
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
                    _refresh: Rc::new(refresh),
                }
            });
            (selection.clone(), selection)
        });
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
