use std::rc::Rc;

use nsh_core::element::StyleRefinement;
use nsh_core::prelude::*;

use super::context::try_use_app;
use super::icons::{IconName, icon};
use super::tokens::{
    Palette, StatusTone, control_row, control_row_padding, font_note, font_section, font_sm,
    font_xs, pointer, radius_card, radius_lg, radius_md, radius_sm, spacing, status_colors,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishKind {
    Card,
    Inset,
    Field,
    Raised,
    Hover,
    Pressed,
    Accent,
    Stop,
    StopHover,
    StopPressed,
    Track,
    Fill,
    Knob,
    KnobOn,
    Pill,
    Thumb,
    On,
    Chip,
    Menu,
    Floating,
    Toast,
    Overlay,
}

fn c(hex: u32, alpha: f32) -> nsh_core::Color {
    rgb(hex).to_hsla().opacity(alpha).into()
}

fn sh(ox: f32, oy: f32, blur: f32, spread: f32, hex: u32, alpha: f32, inset: bool) -> BoxShadow {
    BoxShadow {
        offset_x: px(ox),
        offset_y: px(oy),
        blur: px(blur),
        spread: px(spread),
        color: c(hex, alpha),
        inset,
    }
}

pub fn finish_shadows(kind: FinishKind, is_dark: bool) -> Vec<BoxShadow> {
    match (kind, is_dark) {
        (FinishKind::Card | FinishKind::Field, true) => Vec::new(),
        (FinishKind::Card | FinishKind::Field, false) => {
            vec![sh(0.0, 1.0, 2.0, 0.0, 0x000000, 0.04, false)]
        }
        (FinishKind::Inset, true) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.2, true)],
        (FinishKind::Inset, false) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.03, true)],
        (FinishKind::Raised | FinishKind::Pill | FinishKind::Thumb, true) => vec![
            sh(0.0, 0.0, 0.0, 1.0, 0xffffff, 0.06, true),
            sh(0.0, 1.0, 1.0, 0.0, 0xffffff, 0.08, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.12, false),
        ],
        (FinishKind::Raised | FinishKind::Pill | FinishKind::Thumb, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.85, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.06, false),
        ],
        (FinishKind::Hover, true) => vec![
            sh(0.0, 0.0, 0.0, 1.0, 0xffffff, 0.07, true),
            sh(0.0, 1.0, 1.0, 0.0, 0xffffff, 0.09, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.12, false),
        ],
        (FinishKind::Hover, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.9, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.06, false),
        ],
        (FinishKind::Pressed, true) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.18, true)],
        (FinishKind::Pressed, false) => vec![sh(0.0, 1.0, 2.0, 0.0, 0x000000, 0.06, true)],
        (FinishKind::Accent, true) => vec![
            sh(0.0, 0.0, 0.0, 1.0, 0xffffff, 0.22, true),
            sh(0.0, 1.0, 1.0, 0.0, 0xffffff, 0.35, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.12, false),
        ],
        (FinishKind::Accent, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.55, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x325504, 0.12, false),
        ],
        (FinishKind::Stop, true) => vec![
            sh(0.0, 0.0, 0.0, 1.0, 0xffffff, 0.16, true),
            sh(0.0, 1.0, 1.0, 0.0, 0xffffff, 0.26, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.22, false),
        ],
        (FinishKind::Stop, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.3, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x700c16, 0.16, false),
        ],
        (FinishKind::StopHover, true) => vec![
            sh(0.0, 0.0, 0.0, 1.0, 0xffffff, 0.2, true),
            sh(0.0, 1.0, 1.0, 0.0, 0xffffff, 0.28, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.22, false),
        ],
        (FinishKind::StopHover, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.35, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x700c16, 0.16, false),
        ],
        (FinishKind::StopPressed, true) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.26, true)],
        (FinishKind::StopPressed, false) => vec![sh(0.0, 1.0, 2.0, 0.0, 0x700c16, 0.2, true)],
        (FinishKind::Track, true) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.25, true)],
        (FinishKind::Track, false) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.06, true)],
        (FinishKind::Fill, true) => vec![sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.3, true)],
        (FinishKind::Fill, false) => vec![sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.55, true)],
        (FinishKind::Knob, true) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.45, false)],
        (FinishKind::Knob, false) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.14, false)],
        (FinishKind::KnobOn, true) => vec![sh(0.0, 1.0, 0.0, 0.0, 0x3c5a00, 0.18, false)],
        (FinishKind::KnobOn, false) => vec![sh(0.0, 1.0, 1.0, 0.0, 0x325504, 0.25, false)],
        (FinishKind::On, true) => vec![
            sh(0.0, 0.0, 0.0, 1.0, 0xffffff, 0.1, true),
            sh(0.0, 1.0, 1.0, 0.0, 0xffffff, 0.12, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.12, false),
        ],
        (FinishKind::On, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0xffffff, 0.9, true),
            sh(0.0, 1.0, 1.0, 0.0, 0x000000, 0.06, false),
        ],
        (FinishKind::Chip, true) => vec![sh(0.0, 1.0, 0.0, 0.0, 0x000000, 0.3, false)],
        (FinishKind::Chip, false) => vec![sh(0.0, 1.0, 0.0, 0.0, 0x000000, 0.04, false)],
        (FinishKind::Menu, true) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0x000000, 0.4, false),
            sh(0.0, 16.0, 32.0, -10.0, 0x000000, 0.6, false),
        ],
        (FinishKind::Menu, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0x000000, 0.05, false),
            sh(0.0, 14.0, 28.0, -8.0, 0x000000, 0.12, false),
        ],
        (FinishKind::Floating, true) => vec![
            sh(0.0, 10.0, 24.0, -6.0, 0x000000, 0.6, false),
            sh(0.0, 2.0, 6.0, 0.0, 0x000000, 0.4, false),
        ],
        (FinishKind::Floating, false) => vec![
            sh(0.0, 8.0, 20.0, -6.0, 0x000000, 0.14, false),
            sh(0.0, 2.0, 4.0, 0.0, 0x000000, 0.08, false),
        ],
        (FinishKind::Toast, true) => vec![
            sh(0.0, 2.0, 6.0, 0.0, 0x000000, 0.28, false),
            sh(0.0, 8.0, 20.0, -4.0, 0x000000, 0.42, false),
        ],
        (FinishKind::Toast, false) => vec![
            sh(0.0, 2.0, 6.0, 0.0, 0x101319, 0.06, false),
            sh(0.0, 8.0, 22.0, -4.0, 0x101319, 0.10, false),
        ],
        (FinishKind::Overlay, true) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0x000000, 0.4, false),
            sh(0.0, 16.0, 40.0, -10.0, 0x000000, 0.65, false),
        ],
        (FinishKind::Overlay, false) => vec![
            sh(0.0, 1.0, 0.0, 0.0, 0x000000, 0.06, false),
            sh(0.0, 16.0, 34.0, -8.0, 0x000000, 0.12, false),
        ],
    }
}

pub fn apply_finish_style(s: StyleRefinement, kind: FinishKind, is_dark: bool) -> StyleRefinement {
    let mut s = s.shadow(finish_shadows(kind, is_dark));
    match (kind, is_dark) {
        (
            FinishKind::Raised
            | FinishKind::Hover
            | FinishKind::Pressed
            | FinishKind::Pill
            | FinishKind::Thumb
            | FinishKind::On,
            _,
        ) => {
            s = s.border_color(AdaptiveColor::new(c(0x000000, 0.18), c(0x000000, 0.5)));
        }
        (FinishKind::Accent, _) => {
            s = s.border_color(AdaptiveColor::new(c(0x4a7600, 0.4), c(0x283c00, 0.55)));
        }
        (FinishKind::Stop | FinishKind::StopHover | FinishKind::StopPressed, _) => {
            s = s.border_color(AdaptiveColor::new(c(0x700c16, 0.45), c(0x500a12, 0.65)));
        }
        (FinishKind::Track, _) => {
            s = s.border_color(Palette::TRACK_BORDER);
        }
        (FinishKind::Fill, _) => {
            s = s.border_color(AdaptiveColor::rgb(0x88b030, 0x8db536));
        }
        (FinishKind::Knob, _) => {
            s = s.border_color(AdaptiveColor::rgb(0xd4d6d9, 0xc6c8cc));
        }
        (FinishKind::KnobOn, _) => {
            s = s.border_color(AdaptiveColor::rgb(0x84ad2a, 0x8db536));
        }
        (FinishKind::Menu, _) => {
            s = s.border_color(Palette::BORDER);
        }
        _ => {}
    }
    match kind {
        FinishKind::Raised | FinishKind::Pill | FinishKind::Thumb => s.bg(Palette::RAISED),
        FinishKind::Hover => s.bg(Palette::RAISED_HOVER),
        FinishKind::Pressed => s.bg(Palette::RAISED_PRESSED),
        FinishKind::Accent => s.bg(Palette::BRAND_FILL),
        FinishKind::Stop => s.bg(Palette::STOP_FILL),
        FinishKind::StopHover => s.bg(Palette::STOP_HOVER),
        FinishKind::StopPressed => s.bg(Palette::STOP_PRESSED),
        FinishKind::Knob => s.bg(Palette::KNOB),
        FinishKind::KnobOn => s.bg(AdaptiveColor::rgb(0xffffff, 0xffffff)),
        FinishKind::On => s.bg(AdaptiveColor::rgb(0xffffff, 0x4b4f57)),
        FinishKind::Menu => s.bg(Palette::POPOVER),
        _ => s,
    }
}

pub fn apply_finish<E: Styled>(mut el: E, kind: FinishKind) -> E {
    let is_dark = dark();
    let style = el.style();
    let next = apply_finish_style(std::mem::take(style), kind, is_dark);
    *style = next;
    el
}

pub fn focus_ring(s: StyleRefinement) -> StyleRefinement {
    s.border_color(Palette::RING)
}

pub fn section_header(
    title: impl Into<String>,
    caption: Option<&str>,
    trailing: Option<AnyElement>,
) -> AnyElement {
    let title_str = title.into();
    let caption_el = caption.map(|cap| {
        text(cap.to_owned())
            .text_size(px(font_note()))
            .line_height(px(if pointer() { 18.0 } else { 19.0 }))
            .text_color(Palette::MUTED)
            .into_element()
    });
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(spacing::SM))
        .px(px(spacing::XXS))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(px(spacing::XXS))
                .child(
                    text(title_str)
                        .role(AccessibilityRole::Header)
                        .text_size(px(font_section()))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .children(caption_el),
        )
        .children(trailing)
        .into_element()
}

pub fn section_header_reactive(
    title: impl Into<String>,
    caption: impl Fn() -> String + 'static,
    trailing: Option<AnyElement>,
) -> AnyElement {
    let title_str = title.into();
    let cap_memo = computed(caption);
    let caption_el = when(
        move || !cap_memo.with(String::is_empty),
        move || {
            text(move || cap_memo.get())
                .text_size(px(font_note()))
                .line_height(px(if pointer() { 18.0 } else { 19.0 }))
                .tabular_nums()
                .text_color(Palette::MUTED)
        },
    );
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(spacing::SM))
        .px(px(spacing::XXS))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(px(spacing::XXS))
                .child(
                    text(title_str)
                        .role(AccessibilityRole::Header)
                        .text_size(px(font_section()))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(caption_el),
        )
        .children(trailing)
        .into_element()
}

pub fn icon_tile(name: IconName, selected: bool, tint: Option<AdaptiveColor>) -> AnyElement {
    let sz = if pointer() { 28.0 } else { 32.0 };
    let icon_sz = if pointer() { 15.0 } else { 17.0 };
    let col = tint.unwrap_or(if selected {
        Palette::ACCENT
    } else {
        Palette::TEXT
    });
    let mut box_el = view()
        .w(px(sz))
        .h(px(sz))
        .rounded(px(if pointer() { 7.0 } else { radius_md() }))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .items_center()
        .justify_center()
        .child(icon(name, icon_sz, col));
    box_el = apply_finish(box_el, FinishKind::Raised);
    box_el.into_element()
}

pub fn soft_icon_badge(name: IconName, bg: AdaptiveColor, fg: AdaptiveColor) -> AnyElement {
    let sz = if pointer() { 28.0 } else { 32.0 };
    let icon_sz = if pointer() { 15.0 } else { 16.5 };
    let r = if pointer() { 7.5 } else { 8.5 };
    view()
        .w(px(sz))
        .h(px(sz))
        .flex_shrink_0()
        .rounded(px(r))
        .border_curve(BorderCurve::Continuous)
        .bg(bg)
        .items_center()
        .justify_center()
        .child(icon(name, icon_sz, fg))
        .into_element()
}

pub fn grouped_inset_surface(
    test_id: Option<&str>,
    rows: Vec<AnyElement>,
    divider_inset: f32,
) -> AnyElement {
    let count = rows.len();
    let mut children = Vec::with_capacity(count * 2);
    for (idx, row) in rows.into_iter().enumerate() {
        children.push(row);
        if idx + 1 < count {
            children.push(
                view()
                    .w_full()
                    .pl(px(divider_inset))
                    .child(separator())
                    .into_element(),
            );
        }
    }
    let mut el = view()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_1()
        .border_color(AdaptiveColor::new(rgba(0x10131912), rgba(0xffffff16)))
        .children(children);
    el = apply_finish(el, FinishKind::Card);
    if let Some(id) = test_id {
        el = el.test_id(id);
    }
    el.into_element()
}

pub fn list_surface(test_id: Option<&str>, children: Vec<AnyElement>) -> AnyElement {
    let mut el = view()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_1()
        .border_color(Palette::BORDER)
        .children(children);
    el = apply_finish(el, FinishKind::Card);
    if let Some(id) = test_id {
        el = el.test_id(id);
    }
    el.into_element()
}

#[derive(Default)]
pub struct ListRowProps {
    pub test_id: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub value: Option<String>,
    pub icon: Option<IconName>,
    pub selected: bool,
    pub disclosure: bool,
    pub divider: bool,
    pub disabled: bool,
    pub trailing: Option<AnyElement>,
    pub on_press: Option<Box<dyn Fn()>>,
}

pub fn list_row(props: ListRowProps) -> AnyElement {
    let mut inner = view()
        .flex_1()
        .min_w_0()
        .flex_row()
        .items_center()
        .gap(px(if pointer() { 10.0 } else { spacing::MD }));

    if let Some(ic) = props.icon {
        inner = inner.child(icon_tile(ic, props.selected, None));
    }

    let mut text_col = view().flex_1().min_w_0().gap(px(2.0)).child(
        text(props.title.clone())
            .number_of_lines(1)
            .text_size(px(font_sm()))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(Palette::TEXT),
    );
    if let Some(ref sub) = props.subtitle
        && !sub.is_empty()
    {
        text_col = text_col.child(
            text(sub.clone())
                .number_of_lines(2)
                .text_size(px(font_note()))
                .line_height(px(if pointer() { 17.0 } else { 18.0 }))
                .text_color(Palette::MUTED),
        );
    }
    inner = inner.child(text_col);

    if let Some(ref val) = props.value
        && !val.is_empty()
    {
        inner = inner.child(
            text(val.clone())
                .number_of_lines(1)
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .tabular_nums()
                .text_color(if props.selected {
                    Palette::ACCENT
                } else {
                    Palette::MUTED
                }),
        );
    }

    if let Some(tr) = props.trailing {
        inner = inner.child(tr);
    } else if props.disclosure {
        inner = inner.child(icon(IconName::ChevronRight, 16.0, Palette::FAINT));
    }

    let apply_base = |v: View| -> View {
        let mut v = v
            .w_full()
            .min_w_0()
            .min_h(px(control_row()))
            .px(px(spacing::MD))
            .py(px(control_row_padding()))
            .justify_center()
            .bg(if props.selected {
                Palette::accent_fill()
            } else {
                AdaptiveColor::TRANSPARENT
            });
        if props.divider {
            v = v.border_b_1().border_color(Palette::LINE);
        }
        v.child(inner)
    };

    if let Some(cb) = props.on_press {
        let mut row = apply_base(view())
            .role(AccessibilityRole::Button)
            .label(props.title)
            .disabled(props.disabled)
            .focus_visible(focus_ring)
            .on_press(move || cb());
        if !props.disabled {
            row = row
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT));
        }
        if props.disabled {
            row = row.opacity(0.5);
        }
        if let Some(ref id) = props.test_id {
            row = row.test_id(id);
        }
        row.into_element()
    } else {
        let mut row = apply_base(view());
        if let Some(ref id) = props.test_id {
            row = row.test_id(id);
        }
        row.into_element()
    }
}

pub fn meter_bar(ratio: f32) -> AnyElement {
    let pct = ratio.clamp(0.0, 1.0) * 100.0;
    let mut track = view()
        .w_full()
        .h(px(7.0))
        .rounded(px(9999.0))
        .overflow_hidden()
        .bg(Palette::TRACK)
        .border_1();
    track = apply_finish(track, FinishKind::Track);

    let mut fill = view()
        .h_full()
        .w(percentage(pct))
        .rounded(px(9999.0))
        .bg(Palette::BRAND_FILL)
        .border_1();
    fill = apply_finish(fill, FinishKind::Fill);

    track.child(fill).into_element()
}

pub struct SpeedCell {
    pub label: String,
    pub value: String,
    pub total: String,
    pub upload: bool,
}

fn split_rate(text_val: &str) -> (String, Option<String>) {
    if let Some(pos) = text_val.rfind(' ') {
        (text_val[..pos].to_owned(), Some(text_val[pos..].to_owned()))
    } else {
        (text_val.to_owned(), None)
    }
}

pub fn speed_grid(down: SpeedCell, up: SpeedCell) -> AnyElement {
    let stacked = window().width.0 < 340.0 || font_scale() > 1.35;
    let make_cell = |cell: SpeedCell, has_divider: bool| -> AnyElement {
        let (num, unit) = split_rate(&cell.value);
        let arrow = if cell.upload {
            IconName::ArrowUp
        } else {
            IconName::ArrowDown
        };
        let col = if cell.upload {
            Palette::CHART_UPLOAD
        } else {
            Palette::CHART_DOWNLOAD
        };
        let mut rate_row = view().flex_row().items_baseline().gap(px(4.0)).child(
            text(num)
                .number_of_lines(1)
                .text_size(px(if pointer() { 20.0 } else { 22.0 }))
                .line_height(px(if pointer() { 26.0 } else { 28.0 }))
                .font_weight(FontWeight::BOLD)
                .tabular_nums()
                .text_color(Palette::TEXT),
        );
        if let Some(u) = unit {
            rate_row = rate_row.child(
                text(u.trim().to_owned())
                    .text_size(px(font_xs()))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .tabular_nums()
                    .text_color(Palette::MUTED),
            );
        }
        let mut cell_view = view()
            .flex_1()
            .min_w_0()
            .px(px(spacing::LG))
            .py(px(spacing::MD))
            .gap(px(spacing::XXS));
        if has_divider {
            cell_view = if stacked {
                cell_view.border_b_1().border_color(Palette::LINE)
            } else {
                cell_view.border_r_1().border_color(Palette::LINE)
            };
        }
        cell_view
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(spacing::XS))
                    .child(icon(arrow, 14.0, col))
                    .child(
                        text(cell.label)
                            .text_size(px(font_xs()))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Palette::MUTED),
                    ),
            )
            .child(rate_row)
            .child(
                text(cell.total)
                    .number_of_lines(1)
                    .text_size(px(font_xs()))
                    .line_height(px(16.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED),
            )
            .into_element()
    };

    let mut box_el = view()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_1()
        .border_color(Palette::BORDER);
    box_el = if stacked {
        box_el.flex_col()
    } else {
        box_el.flex_row()
    };
    box_el = apply_finish(box_el, FinishKind::Card);
    box_el
        .child(make_cell(down, true))
        .child(make_cell(up, false))
        .into_element()
}

pub struct ReactiveSpeedCell {
    pub label: String,
    pub rate: Rc<dyn Fn() -> String>,
    pub total: Rc<dyn Fn() -> String>,
    pub upload: bool,
}

pub fn speed_grid_reactive(
    down: ReactiveSpeedCell,
    up: ReactiveSpeedCell,
    stacked: bool,
) -> AnyElement {
    let make_cell = |cell: ReactiveSpeedCell, has_divider: bool| -> AnyElement {
        let rate_fn = cell.rate;
        let parts = computed(move || {
            let v = rate_fn();
            let (num, unit) = split_rate(&v);
            (num, unit.map(|u| u.trim().to_owned()).unwrap_or_default())
        });
        let total_fn = cell.total;
        let arrow = if cell.upload {
            IconName::ArrowUp
        } else {
            IconName::ArrowDown
        };
        let col = if cell.upload {
            Palette::CHART_UPLOAD
        } else {
            Palette::CHART_DOWNLOAD
        };
        let rate_row = view()
            .flex_row()
            .items_baseline()
            .gap(px(4.0))
            .child(
                text(move || parts.with(|p| p.0.clone()))
                    .number_of_lines(1)
                    .text_size(px(if pointer() { 20.0 } else { 22.0 }))
                    .line_height(px(if pointer() { 26.0 } else { 28.0 }))
                    .font_weight(FontWeight::BOLD)
                    .tabular_nums()
                    .text_color(Palette::TEXT),
            )
            .child(
                text(move || parts.with(|p| p.1.clone()))
                    .text_size(px(font_xs()))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .tabular_nums()
                    .text_color(Palette::MUTED),
            );
        let mut cell_view = view()
            .flex_1()
            .min_w_0()
            .px(px(spacing::LG))
            .py(px(spacing::MD))
            .gap(px(spacing::XXS));
        if has_divider {
            cell_view = if stacked {
                cell_view.border_b_1().border_color(Palette::LINE)
            } else {
                cell_view.border_r_1().border_color(Palette::LINE)
            };
        }
        cell_view
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(spacing::XS))
                    .child(icon(arrow, 14.0, col))
                    .child(
                        text(cell.label)
                            .text_size(px(font_xs()))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Palette::MUTED),
                    ),
            )
            .child(rate_row)
            .child(
                text(move || total_fn())
                    .number_of_lines(1)
                    .text_size(px(font_xs()))
                    .line_height(px(16.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED),
            )
            .into_element()
    };

    let mut box_el = view()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_1()
        .border_color(Palette::BORDER);
    box_el = if stacked {
        box_el.flex_col()
    } else {
        box_el.flex_row()
    };
    box_el = apply_finish(box_el, FinishKind::Card);
    box_el
        .child(make_cell(down, true))
        .child(make_cell(up, false))
        .into_element()
}

pub fn card(
    title: Option<&str>,
    subtitle: Option<&str>,
    action: Option<AnyElement>,
    flush: bool,
    children: Vec<AnyElement>,
) -> AnyElement {
    let mut wrap = view().w_full().min_w_0().gap(px(spacing::SM));
    if title.is_some() || subtitle.is_some() || action.is_some() {
        let mut head_left = view().flex_1().min_w_0().gap(px(spacing::XXS));
        if let Some(t) = title {
            head_left = head_left.child(
                text(t.to_owned())
                    .role(AccessibilityRole::Header)
                    .text_size(px(font_section()))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Palette::TEXT),
            );
        }
        if let Some(sub) = subtitle
            && !sub.is_empty()
        {
            head_left = head_left.child(
                text(sub.to_owned())
                    .text_size(px(font_note()))
                    .line_height(px(18.0))
                    .text_color(Palette::MUTED),
            );
        }
        wrap = wrap.child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(spacing::SM))
                .px(px(spacing::XXS))
                .child(head_left)
                .children(action),
        );
    }

    let mut surface = view()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_1()
        .border_color(Palette::BORDER);
    if !flush {
        surface = surface.p(px(spacing::LG)).gap(px(spacing::MD));
    }
    surface = apply_finish(surface, FinishKind::Card);
    surface = surface.children(children);
    wrap.child(surface).into_element()
}

pub fn separator() -> AnyElement {
    view().w_full().h(px(1.0)).bg(Palette::LINE).into_element()
}

pub fn badge(
    test_id: Option<&str>,
    label: impl Into<String>,
    tone: Option<StatusTone>,
    accent: bool,
    info: bool,
) -> AnyElement {
    let (fg, bg, border) = if let Some(t) = tone {
        let sc = status_colors(t);
        (sc.text, sc.background, sc.border)
    } else if accent {
        (Palette::ACCENT, Palette::accent_fill(), Palette::BORDER)
    } else if info {
        (Palette::INFO, Palette::info_fill(), Palette::BORDER)
    } else {
        (Palette::TEXT, Palette::SOFT, Palette::BORDER)
    };
    let label_str = label.into();
    let mut el = view()
        .min_h(px(22.0))
        .px(px(spacing::SM))
        .py(px(2.0))
        .rounded(px(radius_sm()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(border)
        .bg(bg)
        .items_center()
        .justify_center()
        .label(label_str.clone())
        .child(
            text(label_str)
                .number_of_lines(1)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg),
        );
    el = apply_finish(el, FinishKind::Chip);
    if let Some(id) = test_id {
        el = el.test_id(id);
    }
    el.into_element()
}

pub fn or_rule(label: impl Into<String>) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(spacing::MD))
        .child(view().flex_1().h(px(1.0)).bg(Palette::LINE))
        .child(
            text(label.into())
                .text_size(px(font_xs()))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::FAINT),
        )
        .child(view().flex_1().h(px(1.0)).bg(Palette::LINE))
        .into_element()
}

pub fn well(children: Vec<AnyElement>) -> AnyElement {
    let mut el = view()
        .w_full()
        .min_w_0()
        .p(px(spacing::MD))
        .gap(px(spacing::XS))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::LINE)
        .bg(Palette::INSET)
        .children(children);
    el = apply_finish(el, FinishKind::Inset);
    el.into_element()
}

pub fn chevron(expanded: bool, size: f32) -> AnyElement {
    icon(
        if expanded {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        },
        size,
        Palette::MUTED,
    )
}

pub fn detail_row(
    test_id: Option<&str>,
    label: impl Into<String>,
    value: impl Into<String>,
    tone: Option<StatusTone>,
    mono: bool,
    stacked: bool,
) -> AnyElement {
    let is_stacked = stacked || font_scale() > 1.3 || window().width.0 < 360.0;
    let val_color = tone.map(|t| status_colors(t).text).unwrap_or(Palette::TEXT);
    let label_str = label.into();
    let value_str = value.into();

    let mut label_txt = text(label_str)
        .min_w_0()
        .text_size(px(font_note()))
        .line_height(px(20.0))
        .text_color(Palette::MUTED);
    if !is_stacked {
        label_txt = label_txt.flex_1();
    }

    let mut val_txt = text(value_str)
        .selectable(true)
        .w_full()
        .min_w_0()
        .text_size(px(if mono { 12.0 } else { font_sm() }))
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
        .tabular_nums()
        .text_color(val_color);
    val_txt = if is_stacked {
        val_txt.text_left()
    } else {
        val_txt.text_right()
    };

    let mut val_wrap = view().min_w_0().flex_row().items_start();
    val_wrap = if is_stacked {
        val_wrap.w_full().justify_start()
    } else {
        val_wrap.flex_1().flex_grow(2.0).justify_end()
    };

    let mut row = view().w_full().min_w_0().min_h(px(30.0));
    row = if is_stacked {
        row.flex_col().gap(px(4.0))
    } else {
        row.flex_row().items_start().gap(px(12.0))
    };
    if let Some(id) = test_id {
        row = row.test_id(id);
    }
    row.child(label_txt)
        .child(val_wrap.child(val_txt))
        .into_element()
}

pub fn empty_state(
    ic: IconName,
    title: impl Into<String>,
    subtitle: Option<&str>,
    action: Option<AnyElement>,
) -> AnyElement {
    let mut tile = view()
        .w(px(40.0))
        .h(px(40.0))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .items_center()
        .justify_center()
        .mb(px(spacing::XXS))
        .child(icon(ic, 20.0, Palette::MUTED));
    tile = apply_finish(tile, FinishKind::Raised);

    let mut wrap = view()
        .w_full()
        .items_center()
        .justify_center()
        .px(px(spacing::LG))
        .py(px(spacing::XXL))
        .gap(px(spacing::SM))
        .child(tile)
        .child(
            text(title.into())
                .text_size(px(font_sm()))
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Palette::TEXT),
        );
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        wrap = wrap.child(
            text(sub.to_owned())
                .text_size(px(font_note()))
                .line_height(px(19.0))
                .text_color(Palette::MUTED),
        );
    }
    if let Some(act) = action {
        wrap = wrap.child(view().mt(px(spacing::XS)).child(act));
    }
    wrap.into_element()
}

pub fn body_text(content: impl Into<String>) -> AnyElement {
    text(content.into())
        .text_size(px(font_sm()))
        .line_height(px(22.0))
        .text_color(Palette::TEXT)
        .into_element()
}

pub fn form_footer(children: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .justify_end()
        .gap(px(spacing::SM))
        .pt(px(spacing::SM))
        .children(children)
        .into_element()
}

pub fn loading_view(label: impl Into<String>) -> AnyElement {
    let label_str = label.into();
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(spacing::SM))
        .py(px(spacing::XL))
        .label(label_str.clone())
        .child(spinner_view(16.0, Palette::ACCENT))
        .child(
            text(label_str)
                .text_size(px(font_note()))
                .line_height(px(19.0))
                .text_color(Palette::MUTED),
        )
        .into_element()
}

pub fn hint_text(content: impl Into<String>, danger: bool) -> AnyElement {
    text(content.into())
        .text_size(px(font_note()))
        .line_height(px(18.0))
        .text_color(if danger {
            Palette::DANGER
        } else {
            Palette::MUTED
        })
        .into_element()
}

pub fn code_block(content: impl Into<String>, lines: Option<u32>) -> AnyElement {
    let mut txt = text(content.into())
        .selectable(true)
        .text_size(px(font_xs()))
        .line_height(px(18.0))
        .text_color(Palette::CODE);
    if let Some(n) = lines {
        txt = txt.number_of_lines(n);
    }
    txt.into_element()
}

pub fn spinner_view(size: f32, col: AdaptiveColor) -> AnyElement {
    let a11y = try_use_app()
        .map(|u| u.tr("正在加载", "Loading"))
        .unwrap_or_else(|| "Loading".to_owned());
    view()
        .w(px(size))
        .h(px(size))
        .items_center()
        .justify_center()
        .label(a11y)
        .child(icon(IconName::LoaderCircle, size, col))
        .into_element()
}

pub fn alert_banner(
    tone: StatusTone,
    title: Option<&str>,
    body: impl Into<String>,
    children: Vec<AnyElement>,
) -> AnyElement {
    let sc = status_colors(tone);
    let ic = if tone == StatusTone::Info {
        IconName::Info
    } else {
        IconName::TriangleAlert
    };
    let mut col_box = view().flex_1().min_w_0().gap(px(spacing::XXS));
    if let Some(t) = title
        && !t.is_empty()
    {
        col_box = col_box.child(
            text(t.to_owned())
                .text_size(px(font_sm()))
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Palette::TEXT),
        );
    }
    col_box = col_box.child(
        text(body.into())
            .text_size(px(font_note()))
            .line_height(px(19.0))
            .text_color(Palette::MUTED),
    );
    if !children.is_empty() {
        col_box = col_box.child(view().mt(px(spacing::SM)).children(children));
    }

    view()
        .w_full()
        .min_w_0()
        .flex_row()
        .items_start()
        .gap(px(spacing::SM))
        .p(px(spacing::MD))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(sc.border)
        .bg(sc.background)
        .child(view().pt(px(2.0)).child(icon(ic, 16.0, sc.text)))
        .child(col_box)
        .into_element()
}
