//! Code blocks with Copy button and "Open in playground" actions.

use gpui_kit::{
    component::{
        ActiveTheme, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        menu::{DropdownMenu, PopupMenuItem},
        v_flex,
    },
    prelude::*,
    *,
};
use zooslack_core::content::CodeSpan;

use super::{ContentEvent, Handler, flatten, text::RichText};
use crate::{core, icons::IconName, theme::ContentColors};

pub(crate) fn code_block(
    path: String,
    language: Option<&str>,
    spans: &[CodeSpan],
    account: Option<i64>,
    colors: &ContentColors,
    handler: Handler,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let runs = flatten::code(spans, colors);
    let plain = runs.text.clone();
    let playgrounds = match (account, language) {
        (Some(account), Some(lang)) if cx.has_global::<crate::GlobalCore>() => core(cx)
            .code_playgrounds(account, lang, &plain)
            .unwrap_or_default(),
        _ => vec![],
    };

    let copy_text = plain.clone();
    let copy_btn = Button::new(ElementId::Name(format!("{path}-copy").into()))
        .ghost()
        .xsmall()
        .icon(IconName::Copy)
        .label("Copy")
        .tooltip("Copy code")
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
        });

    let playground_el = match playgrounds.len() {
        0 => None,
        1 => {
            let pg = playgrounds.into_iter().next().unwrap();
            let h = handler.clone();
            let url = pg.url;
            Some(
                Button::new(ElementId::Name(format!("{path}-playground").into()))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Play)
                    .label(format!("Open in {}", pg.name))
                    .tooltip("Open code in playground")
                    .on_click(move |_, window, cx| {
                        h(ContentEvent::OpenLink(url.clone()), window, cx);
                    })
                    .into_any_element(),
            )
        }
        _ => {
            let h = handler.clone();
            Some(
                Button::new(ElementId::Name(format!("{path}-playgrounds").into()))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Play)
                    .label("Open in playground")
                    .dropdown_menu(move |mut menu, _, _| {
                        for pg in &playgrounds {
                            let h = h.clone();
                            let url = pg.url.clone();
                            menu = menu.item(PopupMenuItem::new(pg.name.clone()).on_click(
                                move |_, window, cx| {
                                    h(ContentEvent::OpenLink(url.clone()), window, cx);
                                },
                            ));
                        }
                        menu
                    })
                    .into_any_element(),
            )
        }
    };

    let header = h_flex()
        .w_full()
        .px_2()
        .py_1()
        .gap_2()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.muted.opacity(0.6))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme.muted_foreground)
                .child(language.unwrap_or("code").to_owned()),
        )
        .children(playground_el)
        .child(copy_btn);

    let text = RichText::new(
        ElementId::Name(path.clone().into()),
        runs,
        account,
        handler,
        cx,
    );
    let body = div()
        .id(ElementId::Name(format!("{path}-box").into()))
        .w_full()
        .p_2()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .font_family(theme.mono_font_family.clone())
        .text_size(px(13.))
        .line_height(px(19.))
        .whitespace_nowrap()
        .child(div().flex().child(text));

    v_flex()
        .w_full()
        .rounded(px(4.))
        .border_1()
        .border_color(theme.border)
        .bg(colors.code_background)
        .overflow_hidden()
        .child(header)
        .child(body)
        .into_any_element()
}
