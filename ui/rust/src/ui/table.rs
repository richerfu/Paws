use crate::ui::surface::focus_ring;
use nsh_core::prelude::*;

use crate::locale::{bytes_u64, is_chinese};
use crate::model::{Connection, Preferences};

use super::icons::{IconName, icon};
use super::tokens::{Palette, StatusTone, font_xs, pointer, radius_sm, spacing, status_colors};

pub fn is_blocked_connection(connection: &Connection) -> bool {
    matches!(
        connection.proxy.trim().to_ascii_uppercase().as_str(),
        "REJECT" | "REJECT-DROP" | "BLOCK"
    )
}

pub fn history_status_tone(connection: &Connection) -> StatusTone {
    if is_blocked_connection(connection) {
        return StatusTone::Danger;
    }
    if !connection.active.unwrap_or(true) && connection.updated_at.is_none() {
        return StatusTone::Danger;
    }
    StatusTone::Success
}

pub fn history_status_label(connection: &Connection, is_zh: bool) -> &'static str {
    if is_blocked_connection(connection) {
        return if is_zh { "拦截" } else { "Blocked" };
    }
    if !connection.active.unwrap_or(true) && connection.updated_at.is_none() {
        return if is_zh { "失败" } else { "Failed" };
    }
    if is_zh { "正常" } else { "OK" }
}

pub fn format_activity_time(raw: &str) -> String {
    if let Some(t_idx) = raw.find('T') {
        let rest = &raw[t_idx + 1..];
        if rest.len() >= 8 {
            return rest[..8].to_owned();
        }
    }
    if raw.is_empty() {
        "-".to_owned()
    } else {
        raw.to_owned()
    }
}

pub fn format_activity_elapsed(raw: &str) -> String {
    // Parse RFC3339-ish timestamp down to unix seconds if possible, else fallback.
    let Some(secs) = parse_iso_timestamp_secs(raw) else {
        return format_activity_time(raw);
    };
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if now_secs <= 0 || secs <= 0 {
        return format_activity_time(raw);
    }
    let delta = (now_secs - secs).max(0);
    if delta < 60 {
        format!("{delta}s")
    } else if delta < 3600 {
        format!("{}m", delta / 60)
    } else if delta < 86_400 {
        format!("{}h", delta / 3600)
    } else {
        format_activity_time(raw)
    }
}

fn parse_iso_timestamp_secs(raw: &str) -> Option<i64> {
    if raw.len() < 19 {
        return None;
    }
    let b = raw.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let y: i64 = raw[0..4].parse().ok()?;
    let m: i64 = raw[5..7].parse().ok()?;
    let d: i64 = raw[8..10].parse().ok()?;
    let hh: i64 = raw[11..13].parse().ok()?;
    let mm: i64 = raw[14..16].parse().ok()?;
    let ss: i64 = raw[17..19].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant days-from-civil algorithm
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

pub fn format_route_chain(connection: &Connection) -> String {
    if let Some(ref chains) = connection.chains
        && !chains.is_empty()
    {
        return chains.join(" -> ");
    }
    if !connection.proxy.is_empty() {
        return connection.proxy.clone();
    }
    "DIRECT".to_owned()
}

/// Header and rows must drop the same columns as an inspector takes space.
/// Always reserve the last column for the close button or request time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ActivityColumns {
    history: bool,
    route: bool,
    traffic: bool,
    rule: bool,
}

impl ActivityColumns {
    pub fn for_width(width: f32, history: bool) -> Self {
        Self {
            history,
            route: width >= 440.0,
            traffic: width >= 560.0,
            rule: width >= 760.0,
        }
    }
}

pub fn activity_table_header(prefs: &Preferences, columns: ActivityColumns) -> AnyElement {
    let history = columns.history;
    let zh = is_chinese(prefs);
    let mut row = view()
        .test_id("activity-table-header")
        .w_full()
        .flex_row()
        .items_center()
        .min_h(px(32.0))
        .px(px(spacing::SM))
        .gap(px(spacing::SM))
        .border_b_1()
        .border_color(Palette::LINE)
        .bg(Palette::SOFT)
        .child(view().flex_1().min_w_0().child(header_cell(if zh {
            "目标"
        } else {
            "Destination"
        })));

    if columns.rule {
        row = row.child(
            view()
                .w(px(if history { 150.0 } else { 170.0 }))
                .child(header_cell(if zh { "规则" } else { "Rule" })),
        );
    }

    if columns.route {
        row = row.child(
            view()
                .w(px(if history { 140.0 } else { 150.0 }))
                .child(header_cell(if zh { "出口" } else { "Route" })),
        );
    }

    if columns.traffic {
        row = row.child(
            view()
                .w(px(120.0))
                .items_end()
                .child(header_cell(if history {
                    if zh { "状态" } else { "Status" }
                } else if zh {
                    "流量"
                } else {
                    "Traffic"
                })),
        );
    }

    row.child(
        view()
            .w(px(if history { 74.0 } else { 88.0 }))
            .items_end()
            .child(header_cell(if history {
                if zh { "时间" } else { "Time" }
            } else if zh {
                "操作"
            } else {
                "Actions"
            })),
    )
    .into_element()
}

fn header_cell(label: &str) -> AnyElement {
    text(label.to_owned())
        .number_of_lines(1)
        .text_size(px(font_xs()))
        .line_height(px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Palette::MUTED)
        .into_element()
}

pub fn activity_table_row(
    connection: &Connection,
    prefs: &Preferences,
    divider: bool,
    columns: ActivityColumns,
    selected: bool,
    on_open: impl Fn() + 'static,
    on_close: Option<Box<dyn Fn()>>,
) -> AnyElement {
    let history = columns.history;
    let zh = is_chinese(prefs);
    let host = if !connection.host.is_empty() {
        connection.host.clone()
    } else if !connection.destination_ip.is_empty() {
        connection.destination_ip.clone()
    } else {
        "-".to_owned()
    };
    let port_suffix = if connection.destination_port > 0 {
        format!(":{}", connection.destination_port)
    } else {
        String::new()
    };
    let meta = if !connection.network.is_empty() {
        if let Some(ref ds) = connection.domain_source
            && !ds.is_empty()
        {
            format!(
                "{} · {}{}",
                connection.network.to_ascii_uppercase(),
                ds,
                port_suffix
            )
        } else {
            format!("{}{}", connection.network.to_ascii_uppercase(), port_suffix)
        }
    } else {
        port_suffix
    };
    let rule_str = if !connection.rule.is_empty() {
        if let Some(ref payload) = connection.rule_payload
            && !payload.is_empty()
        {
            format!("{}: {}", connection.rule, payload)
        } else {
            connection.rule.clone()
        }
    } else {
        "MATCH".to_owned()
    };
    let chain = format_route_chain(connection);

    let dest_col = view()
        .test_id(&format!("activity-table-destination-{}", connection.id))
        .label(host.clone())
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            text(host.clone())
                .number_of_lines(1)
                .text_size(px(if pointer() { 13.0 } else { 14.0 }))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::TEXT),
        )
        .child(
            text(meta)
                .number_of_lines(1)
                .text_size(px(font_xs()))
                .line_height(px(15.0))
                .tabular_nums()
                .text_color(Palette::MUTED),
        );

    let mut row = nsh_base::button()
        .test_id(&format!("activity-table-row-{}", connection.id))
        .focus_visible(focus_ring)
        .accessibility_label(host)
        .bg(if selected {
            Palette::accent_fill()
        } else {
            AdaptiveColor::TRANSPARENT
        })
        .w_full()
        .flex_row()
        .items_center()
        .min_h(px(40.0))
        .px(px(spacing::SM))
        .py(px(spacing::XXS))
        .gap(px(spacing::SM))
        .hover(move |s| {
            s.bg(if selected {
                Palette::accent_fill()
            } else {
                Palette::hover()
            })
        })
        .active(|s| s.bg(Palette::SOFT))
        .on_press(on_open);
    if divider {
        row = row.border_b_1().border_color(Palette::LINE);
    }
    row = row.child(dest_col);

    if columns.rule {
        row = row.child(
            view().w(px(if history { 150.0 } else { 170.0 })).child(
                text(rule_str)
                    .number_of_lines(1)
                    .text_size(px(font_xs()))
                    .line_height(px(16.0))
                    .text_color(Palette::MUTED),
            ),
        );
    }

    if columns.route {
        row = row.child(
            view()
                .w(px(if history { 140.0 } else { 150.0 }))
                .label(chain.clone())
                .child(
                    text(chain)
                        .number_of_lines(1)
                        .text_size(px(font_xs()))
                        .line_height(px(16.0))
                        .text_color(Palette::TEXT),
                ),
        );
    }

    if columns.traffic {
        let mut cell = view().w(px(120.0)).items_end();
        if history {
            let tone = history_status_tone(connection);
            let sc = status_colors(tone);
            let lbl = history_status_label(connection, zh);
            cell = cell.child(
                view()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(radius_sm()))
                    .border_1()
                    .border_color(sc.border)
                    .bg(sc.background)
                    .child(
                        text(lbl)
                            .text_size(px(font_xs()))
                            .line_height(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(sc.text),
                    ),
            );
        } else {
            let dl_str = bytes_u64(connection.download_bytes);
            let ul_str = bytes_u64(connection.upload_bytes);
            cell = cell.child(
                text(format!("↓ {dl_str}  ↑ {ul_str}"))
                    .number_of_lines(1)
                    .text_size(px(font_xs()))
                    .line_height(px(16.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED),
            );
        }
        row = row.child(cell);
    }

    let mut action_col = view()
        .test_id(&format!("activity-table-actions-{}", connection.id))
        .w(px(if history { 74.0 } else { 88.0 }))
        .flex_row()
        .items_center()
        .justify_end()
        .gap(px(4.0));
    if history {
        action_col = action_col.child(
            text(format_activity_elapsed(
                connection.started_at.as_deref().unwrap_or(""),
            ))
            .number_of_lines(1)
            .text_size(px(font_xs()))
            .line_height(px(15.0))
            .tabular_nums()
            .text_color(Palette::MUTED),
        );
    } else if let Some(close_cb) = on_close {
        action_col = action_col.child(
            nsh_base::button()
                .test_id(&format!("close-connection-{}", connection.id))
                .focus_visible(focus_ring)
                .accessibility_label(if zh {
                    "断开连接"
                } else {
                    "Close connection"
                })
                .size(px(super::tokens::control_icon()))
                .rounded(px(radius_sm()))
                .items_center()
                .justify_center()
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT))
                .on_press(close_cb)
                .child(icon(IconName::X, 14.0, Palette::MUTED)),
        );
    }
    row.child(action_col).into_element()
}
