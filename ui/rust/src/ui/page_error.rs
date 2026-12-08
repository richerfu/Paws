use std::rc::Rc;

use nsh_core::prelude::*;

use super::context::use_app;
use super::controls::{
    ActionKind, ActionProps, DialogProps, action_button, action_row, dialog_modal,
};
use super::tokens::{Palette, StatusTone, pointer, spacing, status_colors};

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

    let summary_el = text(preview_error(&text_val))
        .test_id(&format!("{base_id}-summary"))
        .number_of_lines(3)
        .w_full()
        .min_w_0()
        .text_size(px(if pointer() { 13.0 } else { 14.0 }))
        .line_height(px(20.0))
        .text_color(fg);

    let full_for_btn = text_val.clone();
    let trigger_btn = action_button(ActionProps {
        id: Some(format!("{base_id}-details")),
        label: ui.tr("查看详情…", "View details…"),
        kind: ActionKind::Secondary,
        small: true,
        on_press: Rc::new(move || detail.set(Some(full_for_btn.clone()))),
        ..Default::default()
    });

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
                    virtual_list(count, move |pos| {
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
                        let _ = set_clipboard(full);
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
        .gap(px(spacing::SM))
        .child(summary_el)
        .child(action_row(vec![trigger_btn]))
        .child(modal_el)
        .into_element()
}
