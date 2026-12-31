//! Asks for a time to come: one of a few that people often want, or any other.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
        date_picker::{DatePicker, DatePickerState},
        dialog::DialogId,
        h_flex,
        menu::{PopupMenu, PopupMenuItem},
        time_field::{HourCycle, TimePrecision},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslick_core::vm::{local_timestamp, next_morning, time_choices};

/// Gets seconds since 1970.
type Pick = Rc<dyn Fn(i64, &mut Window, &mut App)>;

/// Fills a menu. `title` is that of the dialog for any other time.
pub(crate) fn time_menu(
    menu: PopupMenu,
    title: &'static str,
    pick: impl Fn(i64, &mut Window, &mut App) + 'static,
) -> PopupMenu {
    named_time_menu(menu, title, |name| name, pick)
}

/// Like [`time_menu`], but "For 1 hour" in place of "In 1 hour".
pub(crate) fn duration_menu(
    menu: PopupMenu,
    title: &'static str,
    pick: impl Fn(i64, &mut Window, &mut App) + 'static,
) -> PopupMenu {
    let name = |name: String| match name.strip_prefix("In ") {
        Some(time) => format!("For {time}"),
        None => format!("Until {}", name.replacen("Tomorrow", "tomorrow", 1)),
    };
    named_time_menu(menu, title, name, pick)
}

/// Opens the date and time dialog directly. With `allow_past`, any time is accepted.
pub(crate) fn pick_time(
    title: &'static str,
    allow_past: bool,
    pick: impl Fn(i64, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    ChooseTime::open(title, allow_past, Rc::new(pick), window, cx);
}

fn named_time_menu(
    menu: PopupMenu,
    title: &'static str,
    name: fn(String) -> String,
    pick: impl Fn(i64, &mut Window, &mut App) + 'static,
) -> PopupMenu {
    let pick: Pick = Rc::new(pick);
    let choices = time_choices().into_iter().map(|choice| {
        let pick = pick.clone();
        PopupMenuItem::new(name(choice.name))
            .on_click(move |_, window, cx| pick(choice.at, window, cx))
    });
    let menu = choices.fold(menu, PopupMenu::item);
    let other = PopupMenuItem::new("Choose a time…").on_click(move |_, window, cx| {
        ChooseTime::open(title, false, pick.clone(), window, cx);
    });
    menu.separator().item(other)
}

struct ChooseTime {
    dialog: Option<DialogId>,
    time: Entity<DatePickerState>,
    allow_past: bool,
    pick: Pick,
    _time: Subscription,
}

impl ChooseTime {
    fn open(title: &'static str, allow_past: bool, pick: Pick, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let time = cx.new(|cx| {
                let mut picker = DatePickerState::new(window, cx)
                    .time_precision(TimePrecision::Minute)
                    .hour_cycle(HourCycle::H12)
                    .date_format("%A, %B %-d, %Y, %-I:%M %p");
                let mut start = picker.date_time().start();
                start = next_morning().parse().ok().or(start);
                if let Some(start) = start {
                    picker.set_date_time(start, window, cx);
                }
                picker
            });
            Self {
                dialog: None,
                _time: cx.observe(&time, |_, _, cx| cx.notify()),
                time,
                allow_past,
                pick,
            }
        });
        let (content, is_new) = (view.clone(), Cell::new(true));
        let dialog = window.open_dialog(cx, move |dialog, window, cx| {
            if is_new.replace(false) {
                content.read(cx).time.focus_handle(cx).focus(window, cx);
            }
            dialog.title(title).w(px(420.)).child(content.clone())
        });
        view.update(cx, |this, _| this.dialog = Some(dialog));
    }

    /// The calendar itself needs a mouse. Its time field has its own use for the arrows.
    fn press(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.time.focus_handle(cx).is_focused(window) {
            return;
        }
        let (minutes, later) = match &*event.keystroke.key {
            "up" => (24 * 60, false),
            "down" => (24 * 60, true),
            "left" => (15, false),
            "right" => (15, true),
            _ => return,
        };
        let step = Duration::from_secs(minutes * 60);
        let time = self.time.read(cx).date_time().start();
        let time = time.and_then(|time| match later {
            true => time.checked_add(step).ok(),
            false => time.checked_sub(step).ok(),
        });
        if let Some(time) = time {
            self.time
                .update(cx, |picker, cx| picker.set_date_time(time, window, cx));
        }
        cx.stop_propagation();
    }

    /// `None` if it is not valid (or in the past when future-only).
    fn chosen(&self, cx: &App) -> Option<i64> {
        let time = self.time.read(cx).date_time().start()?;
        let part = |part: i8| part.unsigned_abs().into();
        let (hour, minute) = (part(time.hour()), part(time.minute()));
        let (month, day) = (part(time.month()), part(time.day()));
        let at = local_timestamp(time.year().into(), month, day, hour, minute)?;
        if self.allow_past {
            return Some(at);
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        (at > now.as_secs() as i64).then_some(at)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = self.chosen(cx) {
            if let Some(dialog) = self.dialog {
                window.close_dialog_by_id(dialog, cx);
            }
            (self.pick)(at, window, cx);
        }
    }
}

impl Render for ChooseTime {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_past = self.time.read(cx).date_time().is_some() && self.chosen(cx).is_none();
        v_flex()
            .id("choose-time")
            .test_support()
            .gap_4()
            .child(
                div().on_key_down(cx.listener(Self::press)).child(
                    DatePicker::new(&self.time)
                        .placeholder("Day and time")
                        .accessibility_label("Day and time"),
                ),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(cx.theme().muted_foreground)
                    .child("Up and Down change the day, Left and Right the time."),
            )
            .when(is_past, |form| form.child("Choose a time to come."))
            .child(
                h_flex().justify_end().child(
                    Button::new("save-time")
                        .primary()
                        .label("Set")
                        .disabled(self.chosen(cx).is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                ),
            )
    }
}
