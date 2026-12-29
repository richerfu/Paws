use crate::ui::surface::focus_ring;
use std::collections::HashMap;
use std::rc::Rc;

use nsh_core::element::Reactive;
use nsh_core::prelude::*;
use serde_json::json;

use crate::locale::{bytes_u64, timestamp};
use crate::model::{LogEntry, LogRecording};
use crate::query::matches_log;
use crate::ui::context::{
    AppContext, Page, copy_text, current_route_owner, use_app, use_layout, use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, DialogProps, IconBtnProps, ObjectCommand, SegmentWidth, TabOption,
    action_button, bottom_sheet, dialog_modal, icon_button, item_menu_state, object_menu,
    search_field, segmented_tabs, sheet_action_item,
};
use crate::ui::icons::IconName;
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, apply_finish, badge, code_block, detail_row, empty_state, hint_text, icon_tile,
    list_surface, separator, well,
};
use crate::ui::tokens::{
    Palette, StatusTone, font_note, font_sm, font_xs, radius, radius_card, radius_sm, spacing,
    status_colors,
};

#[derive(Clone, PartialEq)]
struct KeyedLog {
    entry: LogEntry,
    key: String,
}

fn format_log_time(raw: &str) -> String {
    let ts_part = raw.trim();
    if let Some(t_pos) = ts_part.find(['T', ' ']) {
        let time_str = &ts_part[t_pos + 1..];
        if time_str.len() >= 8
            && time_str.as_bytes().get(2) == Some(&b':')
            && time_str.as_bytes().get(5) == Some(&b':')
        {
            return time_str[..8].to_owned();
        }
    }
    let formatted = timestamp(Some(raw));
    formatted
        .split(' ')
        .next_back()
        .unwrap_or(&formatted)
        .to_owned()
}

fn extract_log_target(message: &str) -> Option<String> {
    let lower = message.to_ascii_lowercase();
    for scheme in ["https://", "http://"] {
        if let Some(pos) = lower.find(scheme) {
            let sub = &message[pos..];
            let end = sub
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ']' | ')' | '"' | '\'' | ',' | ';')
                })
                .unwrap_or(sub.len());
            if end > scheme.len() {
                return Some(sub[..end].to_owned());
            }
        }
    }

    for token in message.split(|c: char| {
        c.is_whitespace() || matches!(c, '[' | ']' | '(' | ')' | '"' | '\'' | ',' | ';')
    }) {
        if token.is_empty() {
            continue;
        }
        let host_part = token.rsplit_once(':').map_or(token, |(h, p)| {
            if !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()) {
                h
            } else {
                token
            }
        });
        let segs: Vec<&str> = host_part.split('.').collect();
        if segs.len() >= 2
            && let Some(last) = segs.last()
            && last.len() >= 2
            && last.chars().all(|c| c.is_ascii_alphabetic())
            && segs
                .iter()
                .all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        {
            return Some(token.to_owned());
        }
        if segs.len() == 4
            && segs
                .iter()
                .all(|s| !s.is_empty() && s.len() <= 3 && s.chars().all(|c| c.is_ascii_digit()))
        {
            return Some(token.to_owned());
        }
    }
    None
}

fn contains_ascii_word(haystack_lower: &str, word: &str) -> bool {
    let mut start = 0;
    while let Some(idx) = haystack_lower[start..].find(word) {
        let abs = start + idx;
        let before_ok = abs == 0
            || (!haystack_lower.as_bytes()[abs - 1].is_ascii_alphanumeric()
                && haystack_lower.as_bytes()[abs - 1] != b'_');
        let end = abs + word.len();
        let after_ok = end == haystack_lower.len()
            || (!haystack_lower.as_bytes()[end].is_ascii_alphanumeric()
                && haystack_lower.as_bytes()[end] != b'_');
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn extract_log_module(message: &str, ui: &AppContext) -> String {
    if let Some(rest) = message.strip_prefix('[')
        && let Some(end) = rest.find(']')
        && (2..=32).contains(&end)
    {
        let inner = rest[..end].trim();
        if inner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | ' ' | '-'))
        {
            return inner.to_owned();
        }
    }
    let lower = message.to_ascii_lowercase();
    if contains_ascii_word(&lower, "dns") {
        return "dns".to_owned();
    }
    if contains_ascii_word(&lower, "dial")
        || contains_ascii_word(&lower, "outbound")
        || contains_ascii_word(&lower, "proxy")
    {
        return "outbound".to_owned();
    }
    if contains_ascii_word(&lower, "rule") || contains_ascii_word(&lower, "match") {
        return "rule".to_owned();
    }
    if contains_ascii_word(&lower, "tun")
        || contains_ascii_word(&lower, "vpn")
        || contains_ascii_word(&lower, "route")
    {
        return "tunnel".to_owned();
    }
    ui.tr("核心运行时", "Core runtime")
}

fn to_probe_url(target: Option<&str>) -> String {
    match target {
        None | Some("") => "https://www.gstatic.com/generate_204".to_owned(),
        Some(t) => {
            let lower = t.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                t.to_owned()
            } else {
                let host_only = match t.rsplit_once(':') {
                    Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h,
                    _ => t,
                };
                format!("https://{host_only}")
            }
        }
    }
}

fn level_tone(value: &str) -> StatusTone {
    match value.to_ascii_lowercase().as_str() {
        "error" | "fatal" => StatusTone::Danger,
        "warn" | "warning" => StatusTone::Warning,
        "info" => StatusTone::Info,
        _ => StatusTone::Neutral,
    }
}

fn level_label(value: &str, ui: &AppContext) -> String {
    match value.to_ascii_lowercase().as_str() {
        "error" | "fatal" => ui.tr("错误", "ERROR"),
        "warn" | "warning" => ui.tr("警告", "WARN"),
        "info" => ui.tr("信息", "INFO"),
        "debug" => ui.tr("调试", "DEBUG"),
        other => other.to_ascii_uppercase(),
    }
}

fn log_meta(row: &LogEntry, ui: &AppContext) -> String {
    format!(
        "{}  ·  {}",
        level_label(&row.level, ui),
        timestamp(Some(&row.timestamp))
    )
}

fn log_detail_content(
    ui: &AppContext,
    entry: &LogEntry,
    on_close_btn: Option<Rc<dyn Fn()>>,
    on_probe: Rc<dyn Fn(LogEntry)>,
) -> AnyElement {
    let target = extract_log_target(&entry.message);
    let tone = level_tone(&entry.level);
    let lvl = format!(
        "{} ({})",
        level_label(&entry.level, ui),
        entry.level.to_ascii_uppercase()
    );
    let mod_name = extract_log_module(&entry.message, ui);

    let mut children = Vec::new();
    if use_layout().get().master_detail {
        children.push(
            view()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(spacing::SM))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            text(ui.tr("日志详情", "Log details"))
                                .role(AccessibilityRole::Header)
                                .text_size(px(16.0))
                                .line_height(px(22.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Palette::TEXT),
                        )
                        .child(hint_text(
                            format!(
                                "{} · {}",
                                timestamp(Some(&entry.timestamp)),
                                level_label(&entry.level, ui)
                            ),
                            false,
                        )),
                )
                .children(on_close_btn.as_ref().map(|cbtn| {
                    icon_button(IconBtnProps {
                        id: Some("logs-detail-close".to_owned()),
                        icon: IconName::X,
                        label: ui.tr("关闭详情", "Close details"),
                        large: false,
                        loading: false,
                        disabled: false,
                        on_press: cbtn.clone(),
                    })
                }))
                .into_element(),
        );
    }

    children.push(well(vec![code_block(&entry.message, None)]));
    children.push(list_surface(
        None,
        vec![
            view()
                .p(px(spacing::MD))
                .gap(px(spacing::SM))
                .child(detail_row(
                    None,
                    ui.t("级别", "Level"),
                    &lvl,
                    Some(tone),
                    false,
                    false,
                ))
                .child(separator())
                .child(detail_row(
                    None,
                    ui.t("模块", "Module"),
                    &mod_name,
                    None,
                    false,
                    false,
                ))
                .child(separator())
                .child(detail_row(
                    None,
                    ui.t("关联目标", "Target"),
                    target.as_deref().unwrap_or("—"),
                    None,
                    false,
                    target.as_deref().is_some_and(|t| t.len() > 26),
                ))
                .into_element(),
        ],
    ));

    let ui_cp = ui.clone();
    let msg_cp = entry.message.clone();
    let note_cp = ui.tr("已复制日志", "Log copied");
    let cls_cp = on_close_btn;
    let entry_probe = entry.clone();
    children.push(list_surface(
        None,
        vec![
            view()
                .p(px(6.0))
                .gap(px(2.0))
                .child(sheet_action_item(
                    Some("log-detail-copy"),
                    ui.tr("复制此条日志", "Copy log entry"),
                    Some(IconName::Copy),
                    false,
                    false,
                    false,
                    move || {
                        copy_text(&ui_cp, &msg_cp, &note_cp);
                        if let Some(ref c) = cls_cp {
                            c();
                        }
                    },
                ))
                .child(sheet_action_item(
                    Some("log-detail-probe"),
                    ui.tr("在诊断中探测目标", "Probe target in diagnostics"),
                    Some(IconName::Activity),
                    false,
                    false,
                    false,
                    move || on_probe(entry_probe.clone()),
                ))
                .into_element(),
        ],
    ));

    view()
        .gap(px(spacing::MD))
        .children(children)
        .into_element()
}

pub fn logs_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let owner = current_route_owner();

    let query = signal(String::new());
    let level = signal("all".to_owned());
    let history = ui.log_history;
    let selected: Signal<Option<LogEntry>> = signal(None);
    let paused_scroll = signal(false);
    let at_end = signal(true);
    let seen = signal(String::new());
    let recording = signal(LogRecording::default());
    let list_ref = element_ref();

    let apply_recording: Rc<dyn Fn(Option<LogRecording>)> = {
        let al = alive.clone();
        let lr = ui.log_recording;
        Rc::new(move |data_opt: Option<LogRecording>| {
            if al.get()
                && let Some(data) = data_opt
            {
                let enabled = data.enabled;
                batch(|| {
                    recording.set(data);
                    lr.set(enabled);
                });
            }
        })
    };

    let load_recording: Rc<dyn Fn()> = {
        let u = ui.clone();
        let app_rec = apply_recording.clone();
        Rc::new(move || {
            let c = u.client.clone();
            let cb = app_rec.clone();
            u.client.spawn_task(async move {
                let data = c
                    .run_typed::<LogRecording>("logs.recordingStatus", json!({}), None)
                    .await;
                cb(data);
            });
        })
    };

    load_recording();

    let last_intent = Rc::new(std::cell::Cell::new(
        ui.log_recording_intent.get_untracked(),
    ));
    {
        let u_eff = ui.clone();
        let owner_eff = owner;
        let al_eff = alive;
        let app_rec = apply_recording;
        effect(move || {
            let intent = u_eff.log_recording_intent.get();
            if u_eff.route() != owner_eff {
                return;
            }
            if intent != last_intent.get() {
                last_intent.set(intent);
                let next_enabled = !recording.get_untracked().enabled;
                let u_cmd = u_eff.clone();
                let al_cmd = al_eff.clone();
                let cb = app_rec.clone();
                untracked(|| {
                    u_eff.client.spawn_task(async move {
                        let data = u_cmd
                            .client
                            .run_typed::<LogRecording>(
                                "logs.setRecording",
                                json!({ "enabled": next_enabled }),
                                None,
                            )
                            .await;
                        cb(data.clone());
                        if al_cmd.get()
                            && let Some(d) = data
                        {
                            if let Some(err) = d.last_error.filter(|s| !s.is_empty()) {
                                u_cmd.client.push_error(err);
                            } else {
                                u_cmd.client.push_notice(if d.enabled {
                                    u_cmd.tr("已开始记录日志", "Log recording started")
                                } else {
                                    u_cmd.tr("已停止记录日志", "Log recording stopped")
                                });
                            }
                        }
                    });
                });
            }
        });
    }

    let ui_rows = ui.clone();
    let rows_memo = computed(move || {
        let q = query.get();
        let lvl = level.get();
        ui_rows.client.with_logs(|domain| {
            let Some(domain) = domain else {
                return Vec::new();
            };
            let mut counts: HashMap<String, usize> = HashMap::new();
            domain
                .logs
                .iter()
                .filter_map(|row| {
                    let ident = format!("{}:{}:{}", row.timestamp, row.level, row.message);
                    let c = counts.entry(ident.clone()).or_insert(0);
                    let key = format!("{ident}:{c}");
                    *c += 1;
                    if matches_log(row, &q, &lvl) {
                        Some(KeyedLog {
                            entry: row.clone(),
                            key,
                        })
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        })
    });

    effect(move || {
        let key = rows_memo.with(|r| r.last().map(|l| l.key.clone()).unwrap_or_default());
        if at_end.get() && !paused_scroll.get() {
            seen.set(key);
        }
    });

    let unseen_count = computed(move || {
        let marker = seen.get();
        if marker.is_empty() {
            return 0usize;
        }
        rows_memo.with(|list| {
            if list.is_empty() {
                return 0;
            }
            if let Some(idx) = list.iter().position(|item| item.key == marker) {
                list.len().saturating_sub(1 + idx)
            } else {
                0
            }
        })
    });

    let to_end: Rc<dyn Fn()> = Rc::new(move || {
        let latest_key = rows_memo.with(|r| r.last().map(|l| l.key.clone()).unwrap_or_default());
        batch(|| {
            paused_scroll.set(false);
            at_end.set(true);
            seen.set(latest_key);
        });
        list_ref.scroll_to_end(true);
    });

    let is_filtered = computed(move || !query.get().is_empty() || level.get() != "all");
    let clear_filters: Rc<dyn Fn()> = Rc::new(move || {
        batch(|| {
            query.set(String::new());
            level.set("all".to_owned());
        });
    });

    let close_selected: Rc<dyn Fn()> = Rc::new(move || {
        selected.set(None);
    });

    let probe_in_diagnostics: Rc<dyn Fn(LogEntry)> = {
        let u = ui.clone();
        Rc::new(move |entry| {
            let target = extract_log_target(&entry.message);
            u.view_state.borrow_mut().insert(
                "diagnostics.prefillUrl".to_owned(),
                Rc::new(to_probe_url(target.as_deref())),
            );
            selected.set(None);
            u.navigate(Page::Diagnostics, None);
        })
    };

    let export_archive: Rc<dyn Fn(String)> = {
        let u = ui.clone();
        Rc::new(move |file_name| {
            let u_run = u.clone();
            u.client.spawn_task(async move {
                let text_val: Option<String> = u_run
                    .client
                    .run_typed("logs.readArchive", json!({ "fileName": file_name }), None)
                    .await;
                if u_run.is_alive()
                    && let Some(content) = text_val
                {
                    let msg = u_run.tr(
                        &format!("日志已导出：{file_name}"),
                        &format!("Log exported: {file_name}"),
                    );
                    let _ = u_run
                        .client
                        .run_raw(
                            "platform.export",
                            json!({ "name": file_name, "content": content }),
                            Some(msg),
                        )
                        .await;
                }
            });
        })
    };

    let archive_count_memo =
        computed(move || recording.with(|r| r.archives.as_ref().map_or(0, Vec::len)));
    let rec_enabled_memo = computed(move || recording.with(|r| r.enabled));
    let rec_error_memo = computed({
        let c = ui.client.clone();
        move || {
            c.with_logs(|d| d.and_then(|x| x.recording_error.clone()))
                .or_else(|| recording.with(|r| r.last_error.clone()))
                .unwrap_or_default()
        }
    });
    let top_structure = computed({
        let u = ui.clone();
        move || {
            let inline_toolbar =
                is_desktop() && layout.get().usable >= 720.0 * font_scale().max(1.0);
            (inline_toolbar, u.chinese.get(), dark())
        }
    });

    // Keep logs-search & level filter mounted across keystrokes and streaming log entries.
    let top_bar = {
        let ui_top = ui.clone();
        let load_rec_tab = load_recording;
        let clear_btn = clear_filters;
        dynamic(move || {
            let (inline_toolbar, _zh, _is_dark) = top_structure.get();
            untracked(|| {
                let u = ui_top.clone();
                let u_tabs = u.clone();
                let lr_tab_outer = load_rec_tab.clone();
                let tabs_ctrl = dynamic(move || {
                    let archive_len = archive_count_memo.get();
                    let lr_tab = lr_tab_outer.clone();
                    segmented_tabs(
                        vec![
                            TabOption::simple("current", u_tabs.tr("当前日志", "Current logs")),
                            TabOption::with_count(
                                "history",
                                u_tabs.tr("历史归档", "Archives"),
                                archive_len,
                            ),
                        ],
                        move || {
                            if history.get() {
                                "history".to_owned()
                            } else {
                                "current".to_owned()
                            }
                        },
                        move |val| {
                            let is_hist = val == "history";
                            if history.get_untracked() == is_hist {
                                return;
                            }
                            batch(|| {
                                selected.set(None);
                                history.set(is_hist);
                            });
                            if is_hist {
                                lr_tab();
                            }
                        },
                        Some("logs-tab"),
                        false,
                        SegmentWidth::inline_if(inline_toolbar),
                        false,
                    )
                });

                let u_s = u.clone();
                let search_and_levels = move || {
                    let search_box = search_field(
                        Some("logs-search"),
                        Some(u_s.t("搜索日志", "Search logs")),
                        query,
                        u_s.tr("搜索消息、级别或关键词", "Search message, level or keyword"),
                        false,
                        None,
                    );
                    let lvl_tabs = segmented_tabs(
                        vec![
                            TabOption::simple("all", u_s.tr("全部", "All")),
                            TabOption::simple("info", u_s.tr("信息", "Info")),
                            TabOption::simple("warn", u_s.tr("警告", "Warn")),
                            TabOption::simple("error", u_s.tr("错误", "Error")),
                            TabOption::simple("debug", u_s.tr("调试", "Debug")),
                        ],
                        move || level.get(),
                        move |v| level.set(v),
                        Some("logs-level"),
                        false,
                        SegmentWidth::inline_if(inline_toolbar),
                        true,
                    );
                    (search_box, lvl_tabs)
                };

                let rec_on_lbl = u.tr("正在记录并按天保存", "Recording daily");
                let rec_off_lbl = u.tr("日志记录已关闭", "Log recording off");
                let files_suffix = u.tr("个日志文件", "log files");
                let entries_suffix = u.tr("条", "entries");
                let clear_lbl = u.tr("清除筛选", "Clear filters");
                let clear_cb = clear_btn.clone();

                let note_row =
                    view()
                        .min_h(px(22.0))
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .px(px(2.0))
                        .child(view().w(px(8.0)).h(px(8.0)).rounded(px(radius::FULL)).bg(
                            move || {
                                if rec_enabled_memo.get() {
                                    Palette::SUCCESS
                                } else {
                                    Palette::FAINT
                                }
                            },
                        ))
                        .child(
                            text(move || {
                                if rec_enabled_memo.get() {
                                    rec_on_lbl.clone()
                                } else {
                                    rec_off_lbl.clone()
                                }
                            })
                            .text_size(px(font_note()))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Palette::MUTED),
                        )
                        .child(
                            text("·")
                                .text_size(px(font_note()))
                                .line_height(px(18.0))
                                .text_color(Palette::MUTED),
                        )
                        .child(
                            text(move || format!("{} {files_suffix}", archive_count_memo.get()))
                                .text_size(px(font_note()))
                                .line_height(px(18.0))
                                .tabular_nums()
                                .text_color(Palette::MUTED),
                        )
                        .child(view().flex_1())
                        .child(when(
                            move || !history.get(),
                            move || {
                                let es = entries_suffix.clone();
                                let cl = clear_lbl.clone();
                                let ccb = clear_cb.clone();
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        text(move || {
                                            format!("{} {es}", rows_memo.with(|r| r.len()))
                                        })
                                        .text_size(px(font_note()))
                                        .line_height(px(18.0))
                                        .tabular_nums()
                                        .text_color(Palette::MUTED),
                                    )
                                    .child(when(
                                        move || is_filtered.get(),
                                        move || {
                                            action_button(ActionProps {
                                                id: Some("logs-clear-filters".to_owned()),
                                                label: cl.clone(),
                                                kind: ActionKind::Ghost,
                                                small: true,
                                                on_press: ccb.clone(),
                                                ..Default::default()
                                            })
                                        },
                                    ))
                            },
                        ));

                let mut wrap = view().gap(px(spacing::SM));
                if inline_toolbar {
                    let row = view()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(tabs_ctrl)
                        .child(when(
                            move || !history.get(),
                            move || {
                                let (search_box, lvl_tabs) = search_and_levels();
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(view().flex_1().min_w(px(200.0)).child(search_box))
                                    .child(lvl_tabs)
                            },
                        ));
                    wrap = wrap.child(row).child(note_row);
                } else {
                    wrap = wrap
                        .child(tabs_ctrl)
                        .child(when(
                            move || !history.get(),
                            move || {
                                let (search_box, lvl_tabs) = search_and_levels();
                                view()
                                    .gap(px(spacing::SM))
                                    .child(search_box)
                                    .child(lvl_tabs)
                            },
                        ))
                        .child(note_row);
                }
                wrap = wrap.child(when(
                    move || !rec_error_memo.with(String::is_empty),
                    move || {
                        dynamic(move || page_error(None, rec_error_memo.get(), true)).into_element()
                    },
                ));
                wrap.into_element()
            })
        })
    };

    let active_log_memo = computed(move || {
        if let Some(sel) = selected.get() {
            Some(sel)
        } else if !is_desktop() && layout.get().master_detail {
            rows_memo.with(|r| r.last().map(|x| x.entry.clone()))
        } else {
            None
        }
    });

    let build_stream: Rc<dyn Fn() -> AnyElement> = {
        let ui_stream = ui.clone();
        let probe_row = probe_in_diagnostics.clone();
        let te = to_end;
        Rc::new(move || {
            let ui_cell_outer = ui_stream.clone();
            let probe_outer = probe_row.clone();
            let to_end_btn = te.clone();

            let mut vl = list(
                move || rows_memo.with(|r| r.len()),
                move |pos| {
                    let uc = ui_cell_outer.clone();
                    let pr = probe_outer.clone();
                    // Row-level memos skip rebuilding unchanged visible log entries.
                    let item_memo =
                        computed(move || rows_memo.with(|r| r.get(pos.index()).cloned()));
                    let menu_open = item_menu_state(move || {
                        item_memo.with(|r| r.as_ref().map(|x| x.key.clone()))
                    });
                    let divider_memo =
                        computed(move || pos.index() + 1 < rows_memo.with(|r| r.len()));
                    let sel_memo = computed(move || {
                        let Some(item) = item_memo.get() else {
                            return false;
                        };
                        let split_pad = !is_desktop() && layout.get().master_detail;
                        (selected.with(Option::is_some) || split_pad)
                            && active_log_memo.with(|a| {
                                a.as_ref().is_some_and(|x| {
                                    x.timestamp == item.entry.timestamp
                                        && x.message == item.entry.message
                                })
                            })
                    });
                    dynamic(move || {
                        let Some(item) = item_memo.get() else {
                            return view().into_element();
                        };
                        let divider = divider_memo.get();
                        let is_sel = sel_memo.get();
                        let row = item.entry;
                        let u = uc.clone();

                        let tone = level_tone(&row.level);
                        let badge_bg = status_colors(tone).background;
                        let badge_fg = status_colors(tone).text;
                        let meta_str = log_meta(&row, &u);
                        let time_short = format_log_time(&row.timestamp);
                        let lvl_short = level_label(&row.level, &u);

                        let ui_cp = u.clone();
                        let msg_cp = row.message.clone();
                        let note_cp = u.tr("已复制日志", "Log copied");
                        let pr_cmd = pr.clone();
                        let row_pr = row.clone();
                        let cmds = vec![
                            ObjectCommand {
                                id: format!("log-copy-{}", pos.index()),
                                label: u.tr("复制日志", "Copy log"),
                                icon: Some(IconName::Copy),
                                danger: false,
                                disabled: Reactive::Static(false),
                                run: Rc::new(move || copy_text(&ui_cp, &msg_cp, &note_cp)),
                            },
                            ObjectCommand {
                                id: format!("log-probe-{}", pos.index()),
                                label: u.tr("探测目标", "Probe target"),
                                icon: Some(IconName::Activity),
                                danger: false,
                                disabled: Reactive::Static(false),
                                run: Rc::new(move || pr_cmd(row_pr.clone())),
                            },
                        ];

                        let row_sel = row.clone();
                        let msg_color = if matches!(tone, StatusTone::Danger) {
                            Palette::DANGER
                        } else if matches!(tone, StatusTone::Warning) {
                            Palette::WARNING
                        } else {
                            Palette::TEXT
                        };

                        let btn_row = nsh_base::button()
                            .focus_visible(focus_ring)
                            .test_id(&format!("log-{}", row.timestamp))
                            .accessibility_label(meta_str)
                            .flex_1()
                            .min_w_0()
                            .px(px(14.0))
                            .py(px(9.0))
                            .flex_row()
                            .items_start()
                            .gap(px(spacing::SM))
                            .on_press(move || selected.set(Some(row_sel.clone())))
                            .hover(move |s| {
                                s.bg(if is_sel {
                                    Palette::accent_fill()
                                } else {
                                    Palette::hover()
                                })
                            })
                            .active(move |s| {
                                s.bg(if is_sel {
                                    Palette::accent_fill()
                                } else {
                                    Palette::SOFT
                                })
                            })
                            .child(
                                text(time_short)
                                    .text_size(px(font_xs()))
                                    .line_height(px(18.0))
                                    .font_family("monospace")
                                    .tabular_nums()
                                    .text_color(Palette::MUTED),
                            )
                            .child(
                                view()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(radius_sm()))
                                    .bg(badge_bg)
                                    .child(
                                        text(lvl_short)
                                            .text_size(px(font_xs()))
                                            .line_height(px(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(badge_fg),
                                    ),
                            )
                            .child(
                                text(row.message.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .number_of_lines(2)
                                    .text_size(px(font_note()))
                                    .line_height(px(18.0))
                                    .font_family("monospace")
                                    .text_color(msg_color),
                            );

                        let mut container = view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .pr(px(8.0))
                            .bg(if is_sel {
                                Palette::accent_fill()
                            } else {
                                Palette::PANEL
                            })
                            .child(btn_row)
                            .child(object_menu(
                                Some(&format!("log-menu-{}", pos.index())),
                                u.tr("日志操作", "Log actions"),
                                cmds,
                                true,
                                menu_open,
                            ));
                        if divider {
                            container = container.border_b_1().border_color(Palette::LINE);
                        }
                        container.into_element()
                    })
                },
            )
            .test_id("logs-list")
            .element_ref(&list_ref)
            .keys(move || rows_memo.with(|r| r.iter().map(|i| i.key.clone()).collect::<Vec<_>>()))
            .estimated_item_size(px(48.0))
            .follow_end(move || px(if paused_scroll.get() { 0.0 } else { 24.0 }))
            .on_scroll(move |ev: &ScrollEvent| {
                let bottom = ev.content_size.height.0 - ev.offset.y.0 - ev.size.height.0 <= 24.0;
                let latest_key =
                    rows_memo.with(|r| r.last().map(|x| x.key.clone()).unwrap_or_default());
                batch(|| {
                    at_end.set(bottom);
                    if bottom {
                        paused_scroll.set(false);
                        seen.set(latest_key);
                    } else {
                        paused_scroll.set(true);
                    }
                });
            })
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(Palette::BORDER)
            .rounded(px(radius_card()))
            .border_curve(BorderCurve::Continuous)
            .bg(Palette::PANEL)
            .overflow_hidden();

            vl = apply_finish(vl, FinishKind::Card);

            let ui_empty = ui_stream.clone();
            vl = vl.empty(dynamic(move || {
                let u = ui_empty.clone();
                let filt = is_filtered.get();
                let rec_on = recording.get().enabled;
                let body = if filt {
                    u.tr(
                        "调整筛选条件后继续查看。",
                        "Adjust the filters to continue.",
                    )
                } else if rec_on {
                    u.tr(
                        "核心和 VPN 事件会显示在这里。",
                        "Core and VPN events appear here.",
                    )
                } else {
                    u.tr(
                        "开启记录后，核心和 VPN 事件会显示在这里。",
                        "Start recording to see core and VPN events.",
                    )
                };
                empty_state(
                    IconName::ScrollText,
                    if filt {
                        u.tr("没有匹配日志", "No matching logs")
                    } else {
                        u.tr("暂无日志", "No logs")
                    },
                    Some(&body),
                    None,
                )
            }));

            let ui_pill = ui_stream.clone();
            let unseen_pill = when(
                move || paused_scroll.get() && unseen_count.get() > 0,
                move || {
                    let u = ui_pill.clone();
                    let suffix = u.tr("条新日志 ↓", "new ↓");
                    let te_fn = to_end_btn.clone();
                    let pill = nsh_base::button()
                        .focus_visible(focus_ring)
                        .test_id("logs-jump-bottom")
                        .accessibility_label(u.tr("跳到底部查看新日志", "Scroll to latest logs"))
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(radius::FULL))
                        .bg(Palette::BRAND_FILL)
                        .min_h(px(crate::ui::tokens::control_height()))
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(Palette::BRAND_HOVER))
                        .active(|s| s.bg(Palette::BRAND_PRESSED))
                        .on_press(move || te_fn())
                        .child(
                            text(move || format!("{} {suffix}", unseen_count.get()))
                                .text_size(px(font_xs()))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Palette::PRIMARY_TEXT),
                        );
                    view()
                        .absolute()
                        .bottom(px(14.0))
                        .right(px(14.0))
                        .child(pill)
                        .into_element()
                },
            );

            view()
                .flex_1()
                .min_h_0()
                .relative()
                .child(vl)
                .child(unseen_pill)
                .into_element()
        })
    };

    let build_archives: Rc<dyn Fn() -> AnyElement> = {
        let ui_arch = ui.clone();
        let exp_arch = export_archive;
        Rc::new(move || {
            let u = ui_arch.clone();
            let rec = recording.get();
            let archives = rec.archives.unwrap_or_default();
            if archives.is_empty() {
                let mut card = view()
                    .flex_1()
                    .border_1()
                    .border_color(Palette::BORDER)
                    .rounded(px(radius_card()))
                    .border_curve(BorderCurve::Continuous)
                    .bg(Palette::PANEL)
                    .items_center()
                    .justify_center()
                    .p(px(spacing::LG))
                    .child(empty_state(
                        IconName::FileText,
                        u.tr("暂无归档文件", "No log archives"),
                        Some(u.t(
                            "开启日志记录后，按天切分的日志文件会显示在这里。",
                            "Daily archived log files appear here once recording is enabled.",
                        )),
                        None,
                    ));
                card = apply_finish(card, FinishKind::Card);
                return card.into_element();
            }

            let total = archives.len();
            let mut items = Vec::with_capacity(total);
            for (idx, arch) in archives.into_iter().enumerate() {
                let meta_line = match (&arch.date, arch.bytes) {
                    (Some(d), b) if !d.is_empty() => format!("{d} · {}", bytes_u64(b)),
                    (_, b) => bytes_u64(b),
                };
                let is_active = arch.active == Some(true);
                let mut right_row = view().flex_row().items_center().gap(px(spacing::SM));
                if is_active {
                    right_row = right_row.child(badge(
                        None,
                        u.tr("当前", "Active"),
                        Some(StatusTone::Success),
                        false,
                        false,
                    ));
                }
                let fn_exp = arch.file_name.clone();
                let exp_fn = exp_arch.clone();
                right_row = right_row.child(action_button(ActionProps {
                    id: Some(format!("log-archive-export-{}", arch.file_name)),
                    label: u.tr("导出", "Export"),
                    kind: ActionKind::Secondary,
                    small: true,
                    icon: Some(IconName::Download),
                    on_press: Rc::new(move || exp_fn(fn_exp.clone())),
                    ..Default::default()
                }));

                let mut row = view()
                    .px(px(spacing::LG))
                    .py(px(spacing::MD))
                    .flex_row()
                    .items_center()
                    .gap(px(spacing::MD))
                    .child(icon_tile(IconName::FileText, is_active, None))
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(
                                text(arch.file_name)
                                    .number_of_lines(1)
                                    .text_size(px(font_sm()))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Palette::TEXT),
                            )
                            .child(hint_text(meta_line, false)),
                    )
                    .child(right_row);
                if idx + 1 < total {
                    row = row.border_b_1().border_color(Palette::LINE);
                }
                items.push(row.into_element());
            }
            scroll()
                .flex_1()
                .child(list_surface(Some("log-archives-list"), items))
                .into_element()
        })
    };

    // Mount virtual logs-list persistently while on Current Logs; only swap on history toggle.
    let left_area = {
        let bs = build_stream;
        let ba = build_archives;
        dynamic(move || {
            let show_hist = history.get();
            untracked(|| {
                if show_hist {
                    let ba_dyn = ba.clone();
                    dynamic(move || ba_dyn()).into_element()
                } else {
                    bs()
                }
            })
        })
    };

    let inspector_el = {
        let ui_ws = ui.clone();
        let close_ws = close_selected.clone();
        let probe_ws = probe_in_diagnostics.clone();
        dynamic(move || {
            let l = layout.get();
            let desktop = is_desktop();
            let split_pad = !desktop && l.master_detail;
            let show_desktop_inspector =
                desktop && l.master_detail && selected.with(Option::is_some);
            if history.get() || !(show_desktop_inspector || split_pad) {
                return view().into_element();
            }
            let u = ui_ws.clone();
            let active_entry = active_log_memo.get();
            let mut inspector = view()
                .test_id("logs-detail-panel")
                .w(px(l.inspector_width(if desktop { 360.0 } else { 320.0 })))
                .min_h_0()
                .ml(px(l.gap))
                .rounded(px(radius_card()))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(Palette::BORDER)
                .bg(Palette::PANEL)
                .overflow_hidden();

            if let Some(entry) = active_entry {
                inspector = inspector.child(scroll().flex_1().p(px(spacing::LG)).child(
                    log_detail_content(
                        &u,
                        &entry,
                        if desktop {
                            Some(close_ws.clone())
                        } else {
                            None
                        },
                        probe_ws.clone(),
                    ),
                ));
            } else {
                inspector = inspector
                    .items_center()
                    .justify_center()
                    .p(px(spacing::LG))
                    .child(empty_state(
                        IconName::ScrollText,
                        u.tr("选择一条日志查看详情", "Select a log entry to inspect"),
                        None,
                        None,
                    ));
            }
            inspector = apply_finish(inspector, FinishKind::Card);
            inspector.into_element()
        })
    };

    let workspace = view()
        .flex_1()
        .min_h_0()
        .flex_row()
        .child(view().flex_1().min_w_0().min_h_0().child(left_area))
        .child(inspector_el);

    let ui_modal = ui;
    let close_modal = close_selected;
    let probe_modal = probe_in_diagnostics;
    let overlay_el = dynamic(move || {
        let u = ui_modal.clone();
        let l = layout.get();
        if l.master_detail {
            return view().into_element();
        }
        let Some(entry) = selected.get() else {
            return view().into_element();
        };
        let sub = format!(
            "{} · {}",
            timestamp(Some(&entry.timestamp)),
            level_label(&entry.level, &u)
        );
        let body = log_detail_content(&u, &entry, None, probe_modal.clone());
        if is_desktop() {
            dialog_modal(DialogProps {
                title: u.tr("日志详情", "Log details"),
                subtitle: Some(sub),
                on_close: close_modal.clone(),
                footer: None,
                content: vec![body],
            })
        } else {
            bottom_sheet(
                u.tr("日志详情", "Log details"),
                Some(&sub),
                close_modal.clone(),
                vec![body],
            )
        }
    });

    let content = view()
        .flex_1()
        .min_h_0()
        .p(move || px(layout.get().inset))
        .gap(px(spacing::SM))
        .child(top_bar)
        .child(workspace);

    view()
        .flex_1()
        .min_h_0()
        .child(content)
        .child(overlay_el)
        .into_element()
}
