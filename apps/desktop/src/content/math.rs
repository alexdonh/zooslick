//! Native TeX math parser and GPUI box typesetter (inline and display mode).

use gpui_kit::{
    component::{ActiveTheme, h_flex, v_flex},
    prelude::*,
    *,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SymbolStyle {
    Italic,
    Upright,
    Bold,
    Mono,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccentKind {
    Overline,
    Underline,
    Hat,
    Bar,
    Vec,
    Tilde,
    Dot,
    Ddot,
}

#[derive(Clone, Debug, PartialEq)]
enum MathNode {
    Seq(Vec<MathNode>),
    Symbol(String, SymbolStyle),
    Frac(Box<MathNode>, Box<MathNode>),
    Binom(Box<MathNode>, Box<MathNode>),
    Sqrt {
        index: Option<Box<MathNode>>,
        body: Box<MathNode>,
    },
    Script {
        base: Box<MathNode>,
        sub: Option<Box<MathNode>>,
        sup: Option<Box<MathNode>>,
    },
    BigOp {
        symbol: String,
        is_integral: bool,
        sub: Option<Box<MathNode>>,
        sup: Option<Box<MathNode>>,
    },
    Accent {
        kind: AccentKind,
        body: Box<MathNode>,
    },
    Delimited {
        left: String,
        right: String,
        body: Box<MathNode>,
    },
    Matrix {
        left: String,
        right: String,
        rows: Vec<Vec<MathNode>>,
    },
    Space(f32),
}

/// Renders a display-mode TeX math block (`Block::MathBlock`).
pub(crate) fn math_block(path: String, tex: &str, cx: &App) -> AnyElement {
    let ast = parse_tex(tex);
    let theme = cx.theme();
    div()
        .id(ElementId::Name(format!("{path}-math").into()))
        .test_support()
        .role(Role::Group)
        .aria_label(tex.to_owned())
        .w_full()
        .py_2()
        .px_3()
        .rounded(px(6.))
        .bg(theme.muted.opacity(0.45))
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .child(
            h_flex()
                .w_full()
                .justify_center()
                .child(render_node(&ast, 17.0, true, cx)),
        )
        .into_any_element()
}

/// Renders a compact inline-mode TeX formula (`Inline::Math`) when it needs 2D box layout
/// (fractions, roots, matrices, big operators, or complex scripts).
pub(crate) fn inline_math_element(path: String, tex: &str, cx: &App) -> AnyElement {
    let ast = parse_tex(tex);
    h_flex()
        .id(ElementId::Name(format!("{path}-math").into()))
        .test_support()
        .aria_label(tex.to_owned())
        .items_center()
        .px(px(2.))
        .child(render_node(&ast, 14.5, false, cx))
        .into_any_element()
}

/// Attempts to format a simple inline TeX expression into single-line styled segments
/// `(text, italic)` so prose does not break onto a separate line. Returns `None` when
/// 2D box layout (fractions, roots, matrices, non-Unicode scripts) is needed.
pub(crate) fn try_inline_segments(tex: &str) -> Option<Vec<(String, bool)>> {
    let ast = parse_tex(tex);
    let mut out = vec![];
    flatten_inline(&ast, &mut out)?;
    Some(out)
}

fn flatten_inline(node: &MathNode, out: &mut Vec<(String, bool)>) -> Option<()> {
    match node {
        MathNode::Seq(items) => {
            for item in items {
                flatten_inline(item, out)?;
            }
            Some(())
        }
        MathNode::Symbol(text, style) => {
            out.push((text.clone(), *style == SymbolStyle::Italic));
            Some(())
        }
        MathNode::Space(w) => {
            let s = if *w >= 10.0 {
                "  "
            } else if *w >= 3.0 {
                " "
            } else {
                "\u{2009}"
            };
            out.push((s.into(), false));
            Some(())
        }
        MathNode::Script { base, sub, sup } => {
            flatten_inline(base, out)?;
            if let Some(sub) = sub {
                let mut inner = vec![];
                flatten_inline(sub, &mut inner)?;
                let text: String = inner.into_iter().map(|(t, _)| t).collect();
                let mapped: Option<String> = text.chars().map(unicode_sub).collect();
                out.push((mapped?, false));
            }
            if let Some(sup) = sup {
                let mut inner = vec![];
                flatten_inline(sup, &mut inner)?;
                let text: String = inner.into_iter().map(|(t, _)| t).collect();
                let mapped: Option<String> = text.chars().map(unicode_sup).collect();
                out.push((mapped?, false));
            }
            Some(())
        }
        MathNode::Delimited { left, right, body } => {
            if !left.is_empty() {
                out.push((left.clone(), false));
            }
            flatten_inline(body, out)?;
            if !right.is_empty() {
                out.push((right.clone(), false));
            }
            Some(())
        }
        MathNode::Frac(..)
        | MathNode::Binom(..)
        | MathNode::Sqrt { .. }
        | MathNode::BigOp { .. }
        | MathNode::Accent { .. }
        | MathNode::Matrix { .. } => None,
    }
}

fn unicode_sup(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' | '−' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        ' ' => ' ',
        _ => return None,
    })
}

fn unicode_sub(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' | '−' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        ' ' => ' ',
        _ => return None,
    })
}

fn render_node(node: &MathNode, size: f32, display: bool, cx: &App) -> AnyElement {
    let fg = cx.theme().foreground;
    let script_size = (size * 0.72).max(10.0);
    match node {
        MathNode::Seq(items) => h_flex()
            .items_center()
            .children(
                items
                    .iter()
                    .map(|item| render_node(item, size, display, cx)),
            )
            .into_any_element(),
        MathNode::Symbol(text, style) => {
            let mut el = div()
                .flex_none()
                .text_size(px(size))
                .line_height(px(size * 1.25));
            el = match style {
                SymbolStyle::Italic => el.italic(),
                SymbolStyle::Bold => el.font_weight(FontWeight::BOLD),
                SymbolStyle::Mono => el.font_family(cx.theme().mono_font_family.clone()),
                SymbolStyle::Upright | SymbolStyle::Text => el,
            };
            el.child(text.clone()).into_any_element()
        }
        MathNode::Space(w) => div().flex_none().w(px(*w)).into_any_element(),
        MathNode::Frac(num, den) => {
            let inner = if display { size * 0.9 } else { size * 0.8 };
            let inner = inner.max(11.0);
            v_flex()
                .flex_none()
                .items_center()
                .mx(px(3.))
                .child(
                    div()
                        .px(px(3.))
                        .pb(px(1.))
                        .child(render_node(num, inner, false, cx)),
                )
                .child(div().w_full().h(px(1.)).bg(fg))
                .child(
                    div()
                        .px(px(3.))
                        .pt(px(1.))
                        .child(render_node(den, inner, false, cx)),
                )
                .into_any_element()
        }
        MathNode::Binom(top, bot) => {
            let inner = (size * 0.85).max(11.0);
            let stack = v_flex()
                .items_center()
                .px(px(2.))
                .child(render_node(top, inner, false, cx))
                .child(render_node(bot, inner, false, cx));
            tall_delim("(", ")", stack.into_any_element(), size * 1.6, cx)
        }
        MathNode::Sqrt { index, body } => {
            let radical = div()
                .flex_none()
                .text_size(px(size * 1.15))
                .line_height(px(size * 1.15))
                .child("√");
            let radicand = div()
                .border_t_1()
                .border_color(fg)
                .px(px(3.))
                .pt(px(1.))
                .child(render_node(body, size, false, cx));
            h_flex()
                .flex_none()
                .items_end()
                .mx(px(2.))
                .children(index.as_ref().map(|idx| {
                    div().pb(px(size * 0.45)).mr(px(-3.)).child(render_node(
                        idx,
                        script_size * 0.85,
                        false,
                        cx,
                    ))
                }))
                .child(radical)
                .child(radicand)
                .into_any_element()
        }
        MathNode::Script { base, sub, sup } => {
            let base_el = render_node(base, size, display, cx);
            match (sup, sub) {
                (Some(sup), Some(sub)) => h_flex()
                    .flex_none()
                    .items_center()
                    .child(base_el)
                    .child(
                        v_flex()
                            .flex_none()
                            .justify_between()
                            .ml(px(1.))
                            .child(render_node(sup, script_size, false, cx))
                            .child(render_node(sub, script_size, false, cx)),
                    )
                    .into_any_element(),
                (Some(sup), None) => h_flex()
                    .flex_none()
                    .items_start()
                    .child(base_el)
                    .child(div().mt(px(-size * 0.15)).ml(px(1.)).child(render_node(
                        sup,
                        script_size,
                        false,
                        cx,
                    )))
                    .into_any_element(),
                (None, Some(sub)) => h_flex()
                    .flex_none()
                    .items_end()
                    .child(base_el)
                    .child(div().mb(px(-size * 0.15)).ml(px(1.)).child(render_node(
                        sub,
                        script_size,
                        false,
                        cx,
                    )))
                    .into_any_element(),
                (None, None) => base_el,
            }
        }
        MathNode::BigOp {
            symbol,
            is_integral,
            sub,
            sup,
        } => {
            let op_size = if display { size * 1.55 } else { size * 1.2 };
            let sym = div()
                .flex_none()
                .text_size(px(op_size))
                .line_height(px(op_size * 1.05))
                .child(symbol.clone());
            if display && !*is_integral && (sub.is_some() || sup.is_some()) {
                v_flex()
                    .flex_none()
                    .items_center()
                    .mx(px(3.))
                    .children(sup.as_ref().map(|s| render_node(s, script_size, false, cx)))
                    .child(sym)
                    .children(sub.as_ref().map(|s| render_node(s, script_size, false, cx)))
                    .into_any_element()
            } else if sub.is_some() || sup.is_some() {
                h_flex()
                    .flex_none()
                    .items_center()
                    .mx(px(2.))
                    .child(sym)
                    .child(
                        v_flex()
                            .flex_none()
                            .justify_between()
                            .ml(px(1.))
                            .children(sup.as_ref().map(|s| render_node(s, script_size, false, cx)))
                            .children(sub.as_ref().map(|s| render_node(s, script_size, false, cx))),
                    )
                    .into_any_element()
            } else {
                div().mx(px(2.)).child(sym).into_any_element()
            }
        }
        MathNode::Accent { kind, body } => {
            let inner = render_node(body, size, false, cx);
            match kind {
                AccentKind::Overline => div()
                    .border_t_1()
                    .border_color(fg)
                    .pt(px(1.))
                    .child(inner)
                    .into_any_element(),
                AccentKind::Underline => div()
                    .border_b_1()
                    .border_color(fg)
                    .pb(px(1.))
                    .child(inner)
                    .into_any_element(),
                _ => {
                    let mark = match kind {
                        AccentKind::Hat => "^",
                        AccentKind::Bar => "¯",
                        AccentKind::Vec => "→",
                        AccentKind::Tilde => "~",
                        AccentKind::Dot => "·",
                        AccentKind::Ddot => "··",
                        AccentKind::Overline | AccentKind::Underline => "",
                    };
                    v_flex()
                        .flex_none()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(script_size * 0.9))
                                .line_height(px(script_size * 0.6))
                                .child(mark),
                        )
                        .child(inner)
                        .into_any_element()
                }
            }
        }
        MathNode::Delimited { left, right, body } => {
            let inner = render_node(body, size, display, cx);
            let delim_size = if contains_tall(body) {
                size * 1.45
            } else {
                size
            };
            tall_delim(left, right, inner, delim_size, cx)
        }
        MathNode::Matrix { left, right, rows } => {
            let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let grid = div().grid().grid_cols(cols as u16).gap_x_3().gap_y_1();
            let cells = rows.iter().flat_map(|row| {
                (0..cols).map(move |c| {
                    let cell = row
                        .get(c)
                        .map(|n| render_node(n, size * 0.92, false, cx))
                        .unwrap_or_else(|| div().into_any_element());
                    h_flex().justify_center().child(cell)
                })
            });
            let body = grid.children(cells).into_any_element();
            let delim_size = (size * (rows.len().max(1) as f32 * 0.85)).min(size * 2.8);
            tall_delim(left, right, body, delim_size.max(size), cx)
        }
    }
}

fn tall_delim(left: &str, right: &str, body: AnyElement, delim_size: f32, _cx: &App) -> AnyElement {
    let side = |s: &str| {
        (!s.is_empty()).then(|| {
            div()
                .flex_none()
                .text_size(px(delim_size))
                .line_height(px(delim_size))
                .font_weight(FontWeight::LIGHT)
                .child(s.to_owned())
        })
    };
    h_flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .children(side(left))
        .child(body)
        .children(side(right))
        .into_any_element()
}

fn contains_tall(node: &MathNode) -> bool {
    match node {
        MathNode::Frac(..) | MathNode::Binom(..) | MathNode::Matrix { .. } => true,
        MathNode::BigOp { .. } => true,
        MathNode::Seq(items) => items.iter().any(contains_tall),
        MathNode::Script { base, .. } | MathNode::Delimited { body: base, .. } => {
            contains_tall(base)
        }
        _ => false,
    }
}

// --- Recursive-descent TeX math parser ---

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    depth: usize,
}

const MAX_DEPTH: usize = 32;

fn parse_tex(src: &str) -> MathNode {
    let mut p = Parser {
        src,
        pos: 0,
        depth: 0,
    };
    p.parse_seq(&[])
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn parse_seq(&mut self, stops: &[&str]) -> MathNode {
        if self.depth >= MAX_DEPTH {
            return MathNode::Symbol(self.rest().to_owned(), SymbolStyle::Upright);
        }
        self.depth += 1;
        let mut items = vec![];
        loop {
            self.skip_ws();
            if self.pos >= self.src.len() {
                break;
            }
            if stops.iter().any(|s| self.rest().starts_with(s)) {
                break;
            }
            if self.peek() == Some('}') {
                break;
            }
            if let Some(atom) = self.parse_scripted() {
                items.push(atom);
            } else {
                break;
            }
        }
        self.depth -= 1;
        match items.len() {
            1 => items.pop().unwrap(),
            _ => MathNode::Seq(items),
        }
    }

    fn parse_scripted(&mut self) -> Option<MathNode> {
        let base = self.parse_atom()?;
        let (mut sub, mut sup) = (None, None);
        loop {
            self.skip_ws();
            match self.peek() {
                Some('_') if sub.is_none() => {
                    self.bump();
                    sub = Some(Box::new(self.parse_arg()));
                }
                Some('^') if sup.is_none() => {
                    self.bump();
                    sup = Some(Box::new(self.parse_arg()));
                }
                _ => break,
            }
        }
        if sub.is_none() && sup.is_none() {
            return Some(base);
        }
        match base {
            MathNode::BigOp {
                symbol,
                is_integral,
                sub: old_sub,
                sup: old_sup,
            } => Some(MathNode::BigOp {
                symbol,
                is_integral,
                sub: sub.or(old_sub),
                sup: sup.or(old_sup),
            }),
            other => Some(MathNode::Script {
                base: Box::new(other),
                sub,
                sup,
            }),
        }
    }

    fn parse_arg(&mut self) -> MathNode {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.bump();
            let node = self.parse_seq(&[]);
            if self.peek() == Some('}') {
                self.bump();
            }
            node
        } else {
            self.parse_atom()
                .unwrap_or_else(|| MathNode::Seq(Vec::new()))
        }
    }

    fn parse_raw_braced(&mut self) -> String {
        self.skip_ws();
        if self.peek() != Some('{') {
            return self.bump().map(|c| c.to_string()).unwrap_or_default();
        }
        self.bump();
        let start = self.pos;
        let mut nest = 1usize;
        while let Some(c) = self.bump() {
            match c {
                '{' => nest += 1,
                '}' => {
                    nest -= 1;
                    if nest == 0 {
                        return self.src[start..self.pos - 1].to_owned();
                    }
                }
                _ => {}
            }
        }
        self.src[start..].to_owned()
    }

    fn parse_atom(&mut self) -> Option<MathNode> {
        self.skip_ws();
        let ch = self.peek()?;
        match ch {
            '{' => {
                self.bump();
                let node = self.parse_seq(&[]);
                if self.peek() == Some('}') {
                    self.bump();
                }
                Some(node)
            }
            '\\' => Some(self.parse_command()),
            '0'..='9' => {
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit() || c == '.' {
                        self.bump();
                    } else {
                        break;
                    }
                }
                Some(MathNode::Symbol(
                    self.src[start..self.pos].to_owned(),
                    SymbolStyle::Upright,
                ))
            }
            'a'..='z' | 'A'..='Z' => {
                self.bump();
                Some(MathNode::Symbol(ch.to_string(), SymbolStyle::Italic))
            }
            '-' => {
                self.bump();
                Some(MathNode::Symbol(" − ".into(), SymbolStyle::Upright))
            }
            '+' | '=' | '<' | '>' => {
                self.bump();
                Some(MathNode::Symbol(format!(" {ch} "), SymbolStyle::Upright))
            }
            ',' | ';' | ':' => {
                self.bump();
                Some(MathNode::Symbol(format!("{ch} "), SymbolStyle::Upright))
            }
            '\'' => {
                self.bump();
                Some(MathNode::Symbol("′".into(), SymbolStyle::Upright))
            }
            '~' => {
                self.bump();
                Some(MathNode::Space(4.0))
            }
            '&' | '}' => None,
            _ => {
                self.bump();
                Some(MathNode::Symbol(ch.to_string(), SymbolStyle::Upright))
            }
        }
    }

    fn parse_command(&mut self) -> MathNode {
        self.bump(); // consume '\'
        let Some(first) = self.peek() else {
            return MathNode::Symbol("\\".into(), SymbolStyle::Upright);
        };
        let cmd = if first.is_ascii_alphabetic() {
            let start = self.pos;
            while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                self.bump();
            }
            &self.src[start..self.pos]
        } else {
            let start = self.pos;
            self.bump();
            &self.src[start..self.pos]
        };

        match cmd {
            "," => MathNode::Space(2.5),
            ":" | ";" | " " => MathNode::Space(4.5),
            "!" => MathNode::Space(0.0),
            "quad" => MathNode::Space(12.0),
            "qquad" => MathNode::Space(24.0),
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let num = self.parse_arg();
                let den = self.parse_arg();
                MathNode::Frac(Box::new(num), Box::new(den))
            }
            "binom" | "dbinom" | "tbinom" => {
                let top = self.parse_arg();
                let bot = self.parse_arg();
                MathNode::Binom(Box::new(top), Box::new(bot))
            }
            "sqrt" => {
                self.skip_ws();
                let index = if self.peek() == Some('[') {
                    self.bump();
                    let idx = self.parse_seq(&["]"]);
                    if self.peek() == Some(']') {
                        self.bump();
                    }
                    Some(Box::new(idx))
                } else {
                    None
                };
                let body = self.parse_arg();
                MathNode::Sqrt {
                    index,
                    body: Box::new(body),
                }
            }
            "text" | "textrm" | "mbox" => {
                let raw = self.parse_raw_braced();
                MathNode::Symbol(raw, SymbolStyle::Text)
            }
            "mathrm" | "operatorname" => {
                let raw = self.parse_raw_braced();
                MathNode::Symbol(raw, SymbolStyle::Upright)
            }
            "mathbf" | "textbf" | "boldsymbol" | "bm" => {
                let raw = self.parse_raw_braced();
                MathNode::Symbol(raw, SymbolStyle::Bold)
            }
            "mathtt" | "texttt" => {
                let raw = self.parse_raw_braced();
                MathNode::Symbol(raw, SymbolStyle::Mono)
            }
            "mathit" | "textit" => {
                let raw = self.parse_raw_braced();
                MathNode::Symbol(raw, SymbolStyle::Italic)
            }
            "mathbb" => {
                let raw = self.parse_raw_braced();
                let mapped: String = raw.chars().map(blackboard_bold).collect();
                MathNode::Symbol(mapped, SymbolStyle::Upright)
            }
            "mathcal" | "mathscr" => {
                let raw = self.parse_raw_braced();
                MathNode::Symbol(raw, SymbolStyle::Italic)
            }
            "overline" => MathNode::Accent {
                kind: AccentKind::Overline,
                body: Box::new(self.parse_arg()),
            },
            "underline" => MathNode::Accent {
                kind: AccentKind::Underline,
                body: Box::new(self.parse_arg()),
            },
            "hat" | "widehat" => MathNode::Accent {
                kind: AccentKind::Hat,
                body: Box::new(self.parse_arg()),
            },
            "bar" => MathNode::Accent {
                kind: AccentKind::Bar,
                body: Box::new(self.parse_arg()),
            },
            "vec" | "overrightarrow" => MathNode::Accent {
                kind: AccentKind::Vec,
                body: Box::new(self.parse_arg()),
            },
            "tilde" | "widetilde" => MathNode::Accent {
                kind: AccentKind::Tilde,
                body: Box::new(self.parse_arg()),
            },
            "dot" => MathNode::Accent {
                kind: AccentKind::Dot,
                body: Box::new(self.parse_arg()),
            },
            "ddot" => MathNode::Accent {
                kind: AccentKind::Ddot,
                body: Box::new(self.parse_arg()),
            },
            "left" => {
                let left = self.parse_delimiter();
                let body = self.parse_seq(&["\\right"]);
                let right = if self.rest().starts_with("\\right") {
                    self.pos += "\\right".len();
                    self.parse_delimiter()
                } else {
                    String::new()
                };
                MathNode::Delimited {
                    left,
                    right,
                    body: Box::new(body),
                }
            }
            "begin" => self.parse_environment(),
            "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr"
            | "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits" => {
                MathNode::Seq(vec![])
            }
            "int" => big_op("∫", true),
            "iint" => big_op("∬", true),
            "iiint" => big_op("∭", true),
            "oint" => big_op("∮", true),
            "sum" => big_op("∑", false),
            "prod" => big_op("∏", false),
            "coprod" => big_op("∐", false),
            "bigcup" => big_op("⋃", false),
            "bigcap" => big_op("⋂", false),
            "bigoplus" => big_op("⨁", false),
            "bigotimes" => big_op("⨂", false),
            "lim" => big_op("lim", false),
            "limsup" => big_op("lim sup", false),
            "liminf" => big_op("lim inf", false),
            "sup" | "inf" | "max" | "min" | "sin" | "cos" | "tan" | "cot" | "sec" | "csc"
            | "arcsin" | "arccos" | "arctan" | "sinh" | "cosh" | "tanh" | "log" | "ln" | "exp"
            | "arg" | "det" | "dim" | "gcd" | "hom" | "ker" | "deg" | "Pr" | "mod" | "bmod" => {
                MathNode::Symbol(format!("{cmd} "), SymbolStyle::Upright)
            }
            other => {
                let sym = symbol_lookup(other).unwrap_or(other);
                MathNode::Symbol(sym.to_owned(), SymbolStyle::Upright)
            }
        }
    }

    fn parse_delimiter(&mut self) -> String {
        self.skip_ws();
        match self.peek() {
            Some('.') => {
                self.bump();
                String::new()
            }
            Some('\\') => {
                self.bump();
                let start = self.pos;
                if self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                        self.bump();
                    }
                } else {
                    self.bump();
                }
                let name = &self.src[start..self.pos];
                symbol_lookup(name).unwrap_or(name).to_owned()
            }
            Some(c) => {
                self.bump();
                c.to_string()
            }
            None => String::new(),
        }
    }

    fn parse_environment(&mut self) -> MathNode {
        let env = self.parse_raw_braced();
        if env == "array" {
            // discard column alignment spec like {cc}
            self.skip_ws();
            if self.peek() == Some('{') {
                let _ = self.parse_raw_braced();
            }
        }
        let end_tag = format!("\\end{{{env}}}");
        let mut rows = vec![vec![]];
        loop {
            self.skip_ws();
            if self.pos >= self.src.len() {
                break;
            }
            if self.rest().starts_with(&end_tag) {
                self.pos += end_tag.len();
                break;
            }
            if self.rest().starts_with("\\\\") {
                self.pos += 2;
                rows.push(vec![]);
                continue;
            }
            if self.peek() == Some('&') {
                self.bump();
                continue;
            }
            let cell = self.parse_seq(&["&", "\\\\", &end_tag]);
            if let Some(row) = rows.last_mut() {
                row.push(cell);
            }
        }
        if rows.last().is_some_and(Vec::is_empty) && rows.len() > 1 {
            rows.pop();
        }
        let (left, right) = match env.as_str() {
            "pmatrix" => ("(", ")"),
            "bmatrix" => ("[", "]"),
            "Bmatrix" => ("{", "}"),
            "vmatrix" => ("|", "|"),
            "Vmatrix" => ("‖", "‖"),
            "cases" => ("{", ""),
            _ => ("", ""),
        };
        MathNode::Matrix {
            left: left.into(),
            right: right.into(),
            rows,
        }
    }
}

fn big_op(symbol: &str, is_integral: bool) -> MathNode {
    MathNode::BigOp {
        symbol: symbol.into(),
        is_integral,
        sub: None,
        sup: None,
    }
}

fn blackboard_bold(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        'E' => '𝔼',
        'F' => '𝔽',
        _ => c,
    }
}

fn symbol_lookup(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        // Greek lowercase
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        // Greek uppercase
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        // Operators & relations
        "pm" => " ± ",
        "mp" => " ∓ ",
        "times" => " × ",
        "div" => " ÷ ",
        "cdot" => " · ",
        "ast" | "star" => " ∗ ",
        "circ" => " ∘ ",
        "bullet" => " • ",
        "oplus" => " ⊕ ",
        "otimes" => " ⊗ ",
        "leq" | "le" => " ≤ ",
        "geq" | "ge" => " ≥ ",
        "neq" | "ne" => " ≠ ",
        "approx" => " ≈ ",
        "equiv" => " ≡ ",
        "sim" => " ∼ ",
        "simeq" => " ≃ ",
        "cong" => " ≅ ",
        "propto" => " ∝ ",
        "ll" => " ≪ ",
        "gg" => " ≫ ",
        "mid" => " ∣ ",
        "parallel" => " ∥ ",
        "perp" => " ⊥ ",
        // Arrows
        "to" | "rightarrow" => " → ",
        "leftarrow" | "gets" => " ← ",
        "leftrightarrow" => " ↔ ",
        "Rightarrow" | "implies" => " ⇒ ",
        "Leftarrow" => " ⇐ ",
        "Leftrightarrow" | "iff" => " ⇔ ",
        "mapsto" => " ↦ ",
        "uparrow" => "↑",
        "downarrow" => "↓",
        // Sets & logic
        "in" => " ∈ ",
        "notin" => " ∉ ",
        "ni" => " ∋ ",
        "subset" => " ⊂ ",
        "supset" => " ⊃ ",
        "subseteq" => " ⊆ ",
        "supseteq" => " ⊇ ",
        "cup" => " ∪ ",
        "cap" => " ∩ ",
        "setminus" => " ∖ ",
        "emptyset" | "varnothing" => "∅",
        "forall" => "∀",
        "exists" => "∃",
        "neg" | "lnot" => "¬",
        "land" | "wedge" => " ∧ ",
        "lor" | "vee" => " ∨ ",
        // Calculus & misc
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "Re" => "ℜ",
        "Im" => "ℑ",
        "aleph" => "ℵ",
        "cdots" => "⋯",
        "ldots" | "dots" => "…",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "angle" => "∠",
        "triangle" => "△",
        "square" => "□",
        "dagger" => "†",
        // Delimiters & escapes
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "|" => "‖",
        "{" => "{",
        "}" => "}",
        "%" => "%",
        "_" => "_",
        "&" => "&",
        "$" => "$",
        "#" => "#",
        "\\" => "\n",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::prelude::v1::test;

    use super::*;

    #[test]
    fn parses_fractions_integrals_roots_and_matrices() {
        let frac = parse_tex(r"\frac{a}{b}");
        assert!(matches!(frac, MathNode::Frac(..)));

        let integral = parse_tex(r"\int_0^1 \frac{x}{2}\,dx");
        let MathNode::Seq(items) = integral else {
            panic!("expected sequence: {integral:?}");
        };
        assert!(matches!(
            items[0],
            MathNode::BigOp {
                is_integral: true,
                sub: Some(_),
                sup: Some(_),
                ..
            }
        ));
        assert!(matches!(items[1], MathNode::Frac(..)));

        let root = parse_tex(r"\sqrt[3]{x+1}");
        assert!(matches!(root, MathNode::Sqrt { index: Some(_), .. }));

        let mat = parse_tex(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}");
        match mat {
            MathNode::Matrix { left, right, rows } => {
                assert_eq!((left.as_str(), right.as_str()), ("(", ")"));
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].len(), 2);
                assert_eq!(rows[1].len(), 2);
            }
            other => panic!("expected matrix: {other:?}"),
        }
    }

    #[test]
    fn inline_segments_handle_simple_math_and_defer_complex() {
        let simple = try_inline_segments("x^2 + y^2").unwrap();
        let text: String = simple.into_iter().map(|(t, _)| t).collect();
        assert_eq!(text, "x² + y²");

        let greek = try_inline_segments(r"\alpha_0 \le \infty").unwrap();
        let text: String = greek.into_iter().map(|(t, _)| t).collect();
        assert_eq!(text, "α₀ ≤ ∞");

        assert!(try_inline_segments(r"\frac{1}{2}").is_none());
        assert!(try_inline_segments(r"\sqrt{x}").is_none());
    }

    #[test]
    fn malformed_tex_never_panics() {
        for bad in [
            r"\frac{a",
            r"\left( x",
            r"\begin{pmatrix} a & b",
            r"\\\\\\\\",
            r"{{{",
            r"a^^b__c",
        ] {
            let _ = parse_tex(bad);
        }
    }
}
