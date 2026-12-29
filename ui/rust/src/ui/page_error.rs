use std::rc::Rc;

use nsh_core::prelude::*;

use super::context::{copy_text, use_app};
use super::controls::{
    ActionKind, ActionProps, DialogProps, action_button, action_row, dialog_modal,
};
use super::icons::{IconName, icon};
use super::tokens::{Palette, StatusTone, pointer, radius_lg, status_colors};

const SUMMARY_SCALARS: usize = 160;
const DETAIL_SCALARS: usize = 48;
const DETAIL_LINE_HEIGHT: f32 = 20.0;
const DETAIL_ROW_HEIGHT: f32 = 40.0;
const DETAIL_VIEWPORT_HEIGHT: f32 = 320.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorRow {
    pub key: usize,
    pub text: String,
    pub raw: String,
}

fn detail_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.max(1.0)
    } else {
        1.0
    }
}

fn is_hard_break(ch: char) -> bool {
    matches!(
        ch,
        '\n' | '\r' | '\u{000b}' | '\u{000c}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

/// Keeps the exact source separately from each bounded display row. Hard line
/// separators belong to `raw`; no scalar or CRLF sequence is split.
pub fn error_text_rows(source: &str, scale: f32) -> Vec<ErrorRow> {
    let mut rows = Vec::new();
    let chunk_scalars = ((DETAIL_SCALARS as f32) / detail_scale(scale))
        .floor()
        .max(1.0) as usize;
    let mut start = 0usize;
    let mut scalars = 0usize;

    let mut iter = source.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        if is_hard_break(ch) {
            let mut end = idx + ch.len_utf8();
            if ch == '\r' && matches!(iter.peek(), Some((_, '\n'))) {
                let (_, lf) = iter.next().unwrap();
                end += lf.len_utf8();
            }
            rows.push(ErrorRow {
                key: rows.len(),
                text: source[start..idx].to_owned(),
                raw: source[start..end].to_owned(),
            });
            start = end;
            scalars = 0;
            continue;
        }
        if scalars == chunk_scalars {
            rows.push(ErrorRow {
                key: rows.len(),
                text: source[start..idx].to_owned(),
                raw: source[start..idx].to_owned(),
            });
            start = idx;
            scalars = 0;
        }
        scalars += 1;
    }

    if start < source.len() {
        rows.push(ErrorRow {
            key: rows.len(),
            text: source[start..].to_owned(),
            raw: source[start..].to_owned(),
        });
    } else if !source.is_empty() {
        rows.push(ErrorRow {
            key: rows.len(),
            text: String::new(),
            raw: String::new(),
        });
    }
    rows
}

pub fn preview_error(source: &str) -> String {
    let mut end = 0usize;
    let mut count = 0usize;
    for ch in source.chars() {
        end += ch.len_utf8();
        count += 1;
        if count == SUMMARY_SCALARS {
            break;
        }
    }
    if end < source.len() {
        format!("{}…", &source[..end])
    } else {
        source[..end].to_owned()
    }
}

pub fn page_error(id: Option<&str>, text_val: String, danger: bool) -> AnyElement {
    let ui = use_app();
    let base_id = id.unwrap_or("page-error").to_owned();
    let detail: Signal<Option<String>> = signal(None);
    let rows = computed(move || {
        detail
            .get()
            .as_deref()
            .map(|src| error_text_rows(src, font_scale()))
            .unwrap_or_default()
    });
    let row_height = DETAIL_ROW_HEIGHT * detail_scale(font_scale());
    let fg = if danger {
        status_colors(StatusTone::Danger).text
    } else {
        Palette::MUTED
    };
    let bg_col = if danger {
        Palette::danger_fill()
    } else {
        Palette::INSET
    };
    let border_col = if danger {
        AdaptiveColor::new(rgba(0xd43a4a33), rgba(0xff61703d))
    } else {
        Palette::LINE
    };
    let icon_col = if danger {
        Palette::DANGER
    } else {
        Palette::MUTED
    };
    let icon_name = if danger {
        IconName::TriangleAlert
    } else {
        IconName::Info
    };

    let preview_str = preview_error(&text_val);
    let cols: usize = text_val
        .chars()
        .map(|c| if c.is_ascii() { 1 } else { 2 })
        .sum();
    let needs_details = preview_str != text_val
        || text_val.lines().count() > 2
        || (cols as f32 * detail_scale(font_scale())) > 88.0;

    let summary_el = text(preview_str)
        .test_id(&format!("{base_id}-summary"))
        .number_of_lines(3)
        .w_full()
        .min_w_0()
        .text_size(px(13.0))
        .line_height(px(19.0))
        .text_color(fg);

    let mut content_col = view().flex_1().min_w_0().gap(px(8.0)).child(summary_el);

    if needs_details {
        let full_for_btn = text_val.clone();
        let trigger_btn = action_button(ActionProps {
            id: Some(format!("{base_id}-details")),
            label: ui.tr("查看详情…", "View details…"),
            kind: ActionKind::Secondary,
            small: true,
            on_press: Rc::new(move || detail.set(Some(full_for_btn.clone()))),
            ..Default::default()
        });
        content_col = content_col.child(action_row(vec![trigger_btn]));
    }

    let id_for_dlg = base_id.clone();
    let modal_el = when(
        move || detail.get().is_some(),
        move || {
            let ui_m = ui.clone();
            let id_m = id_for_dlg.clone();
            let rows_now = rows.get();
            let count = rows_now.len();
            let rows_rc = Rc::new(rows_now);
            let id_list = id_m.clone();
            let vp_h = (window().height.0 * 0.4)
                .min(DETAIL_VIEWPORT_HEIGHT)
                .max(20.0);

            let list_el = view()
                .test_id(&format!("{id_m}-list"))
                .h(px(vp_h))
                .w_full()
                .child(
                    list(count, move |pos| {
                        let row = &rows_rc[pos.index()];
                        text(row.text.clone())
                            .test_id(&format!("{id_list}-chunk-{}", row.key))
                            .label(row.raw.clone())
                            .selectable(true)
                            .min_w_0()
                            .min_h(px(row_height))
                            .text_size(px(if pointer() { 13.0 } else { 14.0 }))
                            .line_height(px(DETAIL_LINE_HEIGHT))
                            .text_color(Palette::TEXT)
                    })
                    .flex_1()
                    .estimated_item_size(px(row_height)),
                )
                .into_element();

            let id_close = format!("{id_m}-close");
            let id_copy = format!("{id_m}-copy");
            let detail_sig = detail;
            let ui_copy = ui_m.clone();
            let copy_notice = if danger {
                ui_m.tr("已复制完整错误", "Full error copied")
            } else {
                ui_m.tr("已复制完整信息", "Full information copied")
            };
            let footer_el = action_row(vec![
                action_button(ActionProps {
                    id: Some(id_close),
                    label: ui_m.tr("关闭", "Close"),
                    kind: ActionKind::Secondary,
                    on_press: Rc::new(move || detail_sig.set(None)),
                    ..Default::default()
                }),
                action_button(ActionProps {
                    id: Some(id_copy),
                    label: if danger {
                        ui_m.tr("复制完整错误", "Copy full error")
                    } else {
                        ui_m.tr("复制完整信息", "Copy full information")
                    },
                    kind: ActionKind::Secondary,
                    on_press: Rc::new(move || {
                        let full = detail_sig.get().unwrap_or_default();
                        copy_text(&ui_copy, &full, &copy_notice);
                    }),
                    ..Default::default()
                }),
            ]);

            dialog_modal(DialogProps {
                title: if danger {
                    ui_m.tr("错误详情", "Error details")
                } else {
                    ui_m.tr("详细信息", "Details")
                },
                subtitle: None,
                on_close: Rc::new(move || detail_sig.set(None)),
                footer: Some(footer_el),
                content: vec![list_el],
            })
        },
    );

    view()
        .test_id(&base_id)
        .w_full()
        .min_w_0()
        .p(px(12.0))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(border_col)
        .bg(bg_col)
        .flex_row()
        .items_start()
        .gap(px(10.0))
        .child(
            view()
                .pt(px(2.0))
                .flex_shrink_0()
                .child(icon(icon_name, 15.5, icon_col)),
        )
        .child(content_col)
        .child(modal_el)
        .into_element()
}
