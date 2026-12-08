use std::rc::Rc;

use nsh_core::prelude::*;
use serde_json::json;

use crate::locale::bytes_u64;
use crate::model::{Connection, DomainName};
use crate::query::matches_connection;
use crate::ui::context::{
    AppContext, Page, copy_text, use_app, use_layout, use_lifetime, use_view_state,
};
use crate::ui::controls::{
    ActionKind, ActionProps, ChoiceOption, DialogProps, IconBtnProps, ObjectCommand, TabOption,
    action_button, bottom_sheet, compact_picker, dialog_modal, icon_button, object_menu,
    search_field, segmented_tabs, sheet_action_item,
};
use crate::ui::icons::IconName;
use crate::ui::manual_rule::{ManualRuleContext, manual_rule_dialog};
use crate::ui::surface::{
    FinishKind, apply_finish, detail_row, empty_state, hint_text, list_surface, separator, well,
};
use crate::ui::table::{
    activity_table_header, activity_table_row, format_activity_elapsed, format_activity_time,
    format_route_chain, history_status_label, history_status_tone, is_blocked_connection,
};
use crate::ui::tokens::{Palette, StatusTone, font_note, font_sm, radius_card, spacing};

struct ActivityViewState {
    query: Signal<String>,
    network: Signal<String>,
    status: Signal<String>,
    sort: Signal<String>,
    selected_id: Signal<String>,
    captured: Signal<Option<Connection>>,
}

fn parse_iso_utc_ms(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.len() < 19 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(b'T' | b' '))
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let year: i64 = trimmed[0..4].parse().ok()?;
    let month: i64 = trimmed[5..7].parse().ok()?;
    let day: i64 = trimmed[8..10].parse().ok()?;
    let hour: i64 = trimmed[11..13].parse().ok()?;
    let min: i64 = trimmed[14..16].parse().ok()?;
    let sec: i64 = trimmed[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut y = year;
    let m = if month <= 2 {
        y -= 1;
        month + 9
    } else {
        month - 3
    };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hour * 3_600 + min * 60 + sec;
    let mut ms = (secs as f64) * 1000.0;
    let rest = &trimmed[19..];
    if let Some(frac_rest) = rest.strip_prefix('.') {
        let end = frac_rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(frac_rest.len());
        if end > 0 {
            let digits = &frac_rest[..end.min(3)];
            if let Ok(mut frac) = digits.parse::<f64>() {
                if digits.len() == 1 {
                    frac *= 100.0;
                } else if digits.len() == 2 {
                    frac *= 10.0;
                }
                ms += frac;
            }
        }
    }
    Some(ms)
}

fn parse_connection_ms(raw: Option<&str>) -> f64 {
    let Some(s) = raw else {
        return 0.0;
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    if let Ok(numeric) = trimmed.parse::<f64>()
        && numeric.is_finite()
    {
        return if numeric > 1e17 {
            numeric / 1e6
        } else if numeric > 1e14 {
            numeric / 1e3
        } else if numeric > 1e11 {
            numeric
        } else {
            numeric * 1000.0
        };
    }
    parse_iso_utc_ms(trimmed).unwrap_or(0.0)
}

fn destination_label(conn: &Connection) -> String {
    if !conn.domain.is_empty() {
        conn.domain.clone()
    } else if !conn.host.is_empty() {
        conn.host.clone()
    } else if !conn.destination_ip.is_empty() {
        conn.destination_ip.clone()
    } else {
        "-".to_owned()
    }
}

fn close_connection_action(ui: &AppContext, id: String, on_after: Option<Rc<dyn Fn()>>) {
    let c = ui.client.clone();
    let msg = ui.tr("连接已断开", "Connection closed");
    ui.client.spawn_task(async move {
        let _ = c
            .run_raw("connections.close", json!({ "id": id }), Some(msg))
            .await;
    });
    if let Some(cb) = on_after {
        cb();
    }
}

fn connection_details_rows(
    ui: &AppContext,
    conn: &Connection,
    history: bool,
    live: bool,
) -> Vec<AnyElement> {
    let zh = !ui.t("1", "").is_empty();
    let route = format_route_chain(conn);
    let rule_text = if let Some(ref payload) = conn.rule_payload
        && !payload.is_empty()
    {
        format!("{} · {payload}", conn.rule)
    } else if !conn.rule.is_empty() {
        conn.rule.clone()
    } else {
        "—".to_owned()
    };
    let status_val = if history {
        history_status_label(conn, zh).to_owned()
    } else if live && conn.active == Some(true) {
        ui.tr("活跃", "Active")
    } else {
        ui.tr("已结束", "Ended")
    };
    let status_tone = if history {
        Some(history_status_tone(conn))
    } else if live && conn.active == Some(true) {
        Some(StatusTone::Success)
    } else {
        Some(StatusTone::Neutral)
    };
    let ip_val = if conn.destination_port > 0 {
        format!("{}:{}", conn.destination_ip, conn.destination_port)
    } else if conn.destination_ip.is_empty() {
        "—".to_owned()
    } else {
        conn.destination_ip.clone()
    };
    let started_str = format_activity_time(conn.started_at.as_deref().unwrap_or(""));
    let dest = destination_label(conn);
    vec![
        detail_row(
            None,
            ui.t("状态", "Status"),
            &status_val,
            status_tone,
            false,
            false,
        ),
        detail_row(
            None,
            ui.t("目标地址", "Destination"),
            &dest,
            None,
            false,
            true,
        ),
        detail_row(
            None,
            ui.t("目标 IP", "Destination IP"),
            &ip_val,
            None,
            false,
            false,
        ),
        detail_row(
            None,
            ui.t("协议", "Protocol"),
            &conn.network.to_ascii_uppercase(),
            None,
            false,
            false,
        ),
        detail_row(None, ui.t("路由", "Route"), &route, None, false, true),
        detail_row(None, ui.t("规则", "Rule"), &rule_text, None, false, true),
        detail_row(
            None,
            ui.t("流量", "Traffic"),
            &format!(
                "↓ {} · ↑ {}",
                bytes_u64(conn.download_bytes),
                bytes_u64(conn.upload_bytes)
            ),
            None,
            false,
            false,
        ),
        detail_row(
            None,
            ui.t("时间", "Started"),
            &started_str,
            None,
            false,
            false,
        ),
    ]
}

fn activity_detail_view(
    ui: &AppContext,
    conn: &Connection,
    history: bool,
    live: bool,
    on_close_pane: Option<Rc<dyn Fn()>>,
    on_open_rule: Rc<dyn Fn(Connection)>,
) -> AnyElement {
    let dest = destination_label(conn);
    let zh = !ui.t("1", "").is_empty();
    let mode = if history { "request" } else { "connection" };
    let status_lbl = if history {
        history_status_label(conn, zh).to_owned()
    } else if live && conn.active == Some(true) {
        ui.tr("活跃", "Active")
    } else {
        ui.tr("已结束", "Ended")
    };
    let subtitle = format!(
        "{} · {} · {} {}",
        conn.network.to_ascii_uppercase(),
        status_lbl,
        ui.t("建立于", "Started"),
        format_activity_time(conn.started_at.as_deref().unwrap_or("")),
    );

    let mut children = Vec::new();
    if let Some(ref close_fn) = on_close_pane {
        let close_btn = close_fn.clone();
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
                        .gap(px(spacing::XXS))
                        .child(
                            text(dest.clone())
                                .role(AccessibilityRole::Header)
                                .text_size(px(16.0))
                                .line_height(px(22.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Palette::TEXT),
                        )
                        .child(hint_text(subtitle, false)),
                )
                .child(icon_button(IconBtnProps {
                    id: Some("activity-detail-close".to_owned()),
                    icon: IconName::X,
                    label: ui.tr("关闭详情", "Close details"),
                    large: false,
                    loading: false,
                    disabled: false,
                    on_press: close_btn,
                }))
                .into_element(),
        );
    }

    if !live {
        children.push(hint_text(
            ui.tr(
                "此记录已离开当前列表，以下为打开时的详情。",
                "This record left the list. Details below were captured when opened.",
            ),
            false,
        ));
    }

    children.push(well(connection_details_rows(ui, conn, history, live)));

    let domain_check = if history {
        DomainName::Requests
    } else {
        DomainName::Connections
    };
    let can_close = live && (!history || conn.active == Some(true));
    let can_run_close = !ui.client.is_pending("connections.close")
        && ui.client.domains().fresh_domains(&[domain_check]);

    let dest_copy = dest;
    let notice_copy = ui.tr("已复制地址", "Address copied");
    let ui_copy = ui.clone();
    let close_after_copy = on_close_pane.clone();
    let conn_rule = conn.clone();
    let open_rule = on_open_rule;
    let mut actions = vec![
        sheet_action_item(
            Some(&format!("copy-for-{}", conn.id)),
            ui.tr("复制目标地址", "Copy destination"),
            Some(IconName::Copy),
            false,
            false,
            false,
            move || {
                copy_text(&ui_copy, &dest_copy, &notice_copy);
                if let Some(ref c) = close_after_copy {
                    c();
                }
            },
        ),
        sheet_action_item(
            Some(&format!("rule-for-{}", conn.id)),
            ui.tr("以此域名添加规则…", "Add rule for this host…"),
            Some(IconName::Plus),
            false,
            false,
            false,
            move || {
                open_rule(conn_rule.clone());
            },
        ),
    ];

    if can_close {
        actions.push(separator());
        let ui_cls = ui.clone();
        let cid = conn.id.clone();
        let after_cls = on_close_pane;
        actions.push(sheet_action_item(
            Some(&format!("activity-close-{mode}-{}", conn.id)),
            ui.tr("关闭此连接", "Close connection"),
            Some(IconName::X),
            true,
            false,
            !can_run_close,
            move || {
                close_connection_action(&ui_cls, cid.clone(), after_cls.clone());
            },
        ));
    }

    children.push(list_surface(None, actions));
    view()
        .gap(px(spacing::MD))
        .children(children)
        .into_element()
}

pub fn connections_page() -> AnyElement {
    activity_page(false)
}

pub fn requests_page() -> AnyElement {
    activity_page(true)
}

pub fn activity_detail_page() -> AnyElement {
    let ui = use_app();
    let manual: Signal<Option<ManualRuleContext>> = signal(None);
    let raw_query = ui.query();
    let (force_history, target_id) = if let Some(rest) = raw_query.strip_prefix("request:") {
        (Some(true), rest.to_owned())
    } else if let Some(rest) = raw_query.strip_prefix("connection:") {
        (Some(false), rest.to_owned())
    } else {
        (None, raw_query)
    };

    let ui_dyn = ui;
    let open_rule: Rc<dyn Fn(Connection)> = Rc::new(move |row| {
        manual.set(Some(ManualRuleContext {
            domain: if row.domain.is_empty() {
                None
            } else {
                Some(row.domain)
            },
            destination_ip: if row.destination_ip.is_empty() {
                None
            } else {
                Some(row.destination_ip)
            },
            proxy: if row.proxy.is_empty() {
                None
            } else {
                Some(row.proxy)
            },
            connection_id: if row.active == Some(true) {
                Some(row.id)
            } else {
                None
            },
        }));
    });

    view()
        .flex_1()
        .min_h_0()
        .child(scroll().flex_1().child(dynamic(move || {
            let u = ui_dyn.clone();
            let st = u.client.state();
            let found: Option<(Connection, bool)> = st.and_then(|s| match force_history {
                Some(true) => s
                    .request_history
                    .into_iter()
                    .find(|c| c.id == target_id)
                    .map(|c| (c, true)),
                Some(false) => s
                    .connections
                    .into_iter()
                    .find(|c| c.id == target_id)
                    .map(|c| (c, false)),
                None => s
                    .connections
                    .into_iter()
                    .find(|c| c.id == target_id)
                    .map(|c| (c, false))
                    .or_else(|| {
                        s.request_history
                            .into_iter()
                            .find(|c| c.id == target_id)
                            .map(|c| (c, true))
                    }),
            });

            if let Some((conn, is_hist)) = found {
                view()
                    .p(px(spacing::LG))
                    .child(activity_detail_view(
                        &u,
                        &conn,
                        is_hist,
                        true,
                        None,
                        open_rule.clone(),
                    ))
                    .into_element()
            } else {
                view()
                    .p(px(spacing::LG))
                    .child(empty_state(
                        IconName::Activity,
                        u.tr("连接已结束", "Connection unavailable"),
                        Some(u.t(
                            "当前列表中未找到此连接记录。",
                            "This activity record is no longer in the list.",
                        )),
                        None,
                    ))
                    .into_element()
            }
        })))
        .child(when(
            move || manual.get().is_some(),
            move || manual_rule_dialog(manual.get(), Rc::new(move || manual.set(None))),
        ))
        .into_element()
}

fn activity_page(history: bool) -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let _alive = use_lifetime();
    let state_key = if history {
        "activity.requests"
    } else {
        "activity.connections"
    };
    let saved = use_view_state(&ui, state_key, || ActivityViewState {
        query: signal(ui.query()),
        network: signal("all".to_owned()),
        status: signal("all".to_owned()),
        sort: signal("traffic".to_owned()),
        selected_id: signal(String::new()),
        captured: signal(None),
    });

    let query = saved.query;
    let network = saved.network;
    let status = saved.status;
    let sort = saved.sort;
    let selected_id = saved.selected_id;
    let captured = saved.captured;
    let manual: Signal<Option<ManualRuleContext>> = signal(None);

    let ui_rows = ui.clone();
    let rows_memo = computed(move || {
        let st = ui_rows.client.state();
        let source = match st {
            Some(s) => {
                if history {
                    s.request_history
                } else {
                    s.connections
                }
            }
            None => Vec::new(),
        };
        let q = query.get();
        let net = network.get();
        let st_filter = status.get();
        let mut matched: Vec<Connection> = source
            .into_iter()
            .filter(|row| {
                if !matches_connection(row, &q) {
                    return false;
                }
                if net != "all" && row.network.to_ascii_lowercase() != net {
                    return false;
                }
                if !history || st_filter == "all" {
                    return true;
                }
                let active = row.active == Some(true);
                let blocked = is_blocked_connection(row);
                match st_filter.as_str() {
                    "active" => active,
                    "blocked" => blocked,
                    _ => !active && !blocked,
                }
            })
            .collect();

        if !history {
            if sort.get() == "time" {
                matched.sort_by(|a, b| {
                    parse_connection_ms(b.started_at.as_deref())
                        .partial_cmp(&parse_connection_ms(a.started_at.as_deref()))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            } else {
                matched.sort_by(|a, b| {
                    let tb = b.download_bytes.saturating_add(b.upload_bytes);
                    let ta = a.download_bytes.saturating_add(a.upload_bytes);
                    tb.cmp(&ta)
                });
            }
        }
        matched
    });

    let is_filtered = computed(move || {
        !query.get().is_empty() || network.get() != "all" || (history && status.get() != "all")
    });

    let clear_filters: Rc<dyn Fn()> = Rc::new(move || {
        batch(|| {
            query.set(String::new());
            network.set("all".to_owned());
            status.set("all".to_owned());
        });
    });

    let select_row: Rc<dyn Fn(Connection)> = Rc::new(move |row| {
        batch(|| {
            selected_id.set(row.id.clone());
            captured.set(Some(row));
        });
    });

    let clear_selection: Rc<dyn Fn()> = Rc::new(move || {
        batch(|| {
            selected_id.set(String::new());
            captured.set(None);
        });
    });

    let open_rule_for: Rc<dyn Fn(Connection)> = Rc::new(move |row| {
        manual.set(Some(ManualRuleContext {
            domain: if row.domain.is_empty() {
                None
            } else {
                Some(row.domain)
            },
            destination_ip: if row.destination_ip.is_empty() {
                None
            } else {
                Some(row.destination_ip)
            },
            proxy: if row.proxy.is_empty() {
                None
            } else {
                Some(row.proxy)
            },
            connection_id: if !history || row.active == Some(true) {
                Some(row.id)
            } else {
                None
            },
        }));
    });

    let build_top: Rc<dyn Fn() -> AnyElement> = {
        let ui_top = ui.clone();
        let clear_btn_fn = clear_filters.clone();
        Rc::new(move || {
            let u = ui_top.clone();
            let l = layout.get();
            let desktop = is_desktop();
            let wide_desktop = desktop && l.usable >= 720.0;
            let st = u.client.state();
            let conn_count = st.as_ref().map(|s| s.connections.len()).unwrap_or(0);
            let req_count = st.as_ref().map(|s| s.request_history.len()).unwrap_or(0);

            let u_tab = u.clone();
            let mode_tabs = segmented_tabs(
                vec![
                    TabOption::with_count("connections", u.tr("活动连接", "Active"), conn_count),
                    TabOption::with_count("requests", u.tr("请求历史", "History"), req_count),
                ],
                move || {
                    if history {
                        "requests".to_owned()
                    } else {
                        "connections".to_owned()
                    }
                },
                move |val| {
                    u_tab.switch_activity(if val == "requests" {
                        Page::Requests
                    } else {
                        Page::Connections
                    });
                },
                Some("activity-view"),
                false,
                Some(wide_desktop),
                false,
                false,
            );

            let search_box = search_field(
                Some("activity-search"),
                Some(u.t("搜索活动", "Search activity")),
                query,
                u.tr(
                    "搜索域名、IP、规则或节点",
                    "Search domain, IP, rule or node",
                ),
                false,
                None,
            );

            let net_tabs = segmented_tabs(
                vec![
                    TabOption::simple("all", u.tr("全部", "All")),
                    TabOption::simple("tcp", "TCP"),
                    TabOption::simple("udp", "UDP"),
                ],
                move || network.get(),
                move |v| network.set(v),
                Some("activity-net"),
                false,
                if wide_desktop { Some(true) } else { None },
                !wide_desktop,
                true,
            );

            let picker = if history {
                compact_picker(
                    Some("activity-status"),
                    u.tr("状态筛选", "Status filter"),
                    move || status.get(),
                    vec![
                        ChoiceOption::simple("all", u.tr("全部状态", "All status")),
                        ChoiceOption::simple("active", u.tr("活跃", "Active")),
                        ChoiceOption::simple("ended", u.tr("已结束", "Ended")),
                        ChoiceOption::simple("blocked", u.tr("已拦截", "Blocked")),
                    ],
                    move |v| status.set(v),
                )
            } else {
                compact_picker(
                    Some("activity-sort"),
                    u.tr("排序方式", "Sort by"),
                    move || sort.get(),
                    vec![
                        ChoiceOption::simple("traffic", u.tr("按流量", "By traffic")),
                        ChoiceOption::simple("time", u.tr("按时间", "By time")),
                    ],
                    move |v| sort.set(v),
                )
            };

            let filter_bar = view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(if wide_desktop {
                    view().child(net_tabs).into_element()
                } else {
                    view().flex_1().min_w_0().child(net_tabs).into_element()
                })
                .child(picker)
                .into_element();

            let count_now = rows_memo.with(|r| r.len());
            let filt_now = is_filtered.get();
            let count_label = if filt_now {
                format!("{count_now} {}", u.tr("条匹配记录", "matching records"))
            } else if history {
                format!("{count_now} {}", u.tr("条请求记录", "requests"))
            } else {
                format!("{count_now} {}", u.tr("条活跃连接", "active"))
            };

            let mut count_bar = view()
                .min_h(px(20.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(spacing::SM))
                .px(px(2.0))
                .child(
                    text(count_label)
                        .text_size(px(font_note()))
                        .line_height(px(18.0))
                        .tabular_nums()
                        .text_color(Palette::MUTED),
                );
            if filt_now {
                count_bar = count_bar.child(action_button(ActionProps {
                    id: Some("activity-clear-filters".to_owned()),
                    label: u.tr("清除筛选条件", "Clear filters"),
                    kind: ActionKind::Ghost,
                    small: true,
                    on_press: clear_btn_fn.clone(),
                    ..Default::default()
                }));
            }

            let mut wrap = view().gap(px(spacing::SM));
            if wide_desktop {
                wrap = wrap
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(mode_tabs)
                            .child(view().flex_1().min_w(px(200.0)).child(search_box))
                            .child(filter_bar),
                    )
                    .child(count_bar);
            } else {
                wrap = wrap
                    .child(mode_tabs)
                    .child(search_box)
                    .child(filter_bar)
                    .child(count_bar);
            }
            wrap.into_element()
        })
    };

    let build_list: Rc<dyn Fn() -> AnyElement> = {
        let ui_list = ui.clone();
        let sel_list = select_row;
        let rule_list = open_rule_for.clone();
        let clear_list = clear_filters;
        Rc::new(move || {
            let ui_head = ui_list.clone();
            let ui_empty = ui_list.clone();
            let ui_row_outer = ui_list.clone();
            let sel_outer = sel_list.clone();
            let rule_outer = rule_list.clone();
            let clear_empty = clear_list.clone();
            let est_size = if is_desktop() { 48.0 } else { 58.0 };

            let mut vl = virtual_list(
                move || rows_memo.with(|r| r.len()),
                move |pos| {
                    let ui_cell = ui_row_outer.clone();
                    let sel_cell = sel_outer.clone();
                    let rule_cell = rule_outer.clone();
                    dynamic(move || {
                        let row_opt = rows_memo.with(|r| r.get(pos.index()).cloned());
                        let Some(row) = row_opt else {
                            return view().into_element();
                        };
                        let u = ui_cell.clone();
                        let desktop = is_desktop();
                        let l = layout.get();
                        if desktop {
                            let split_open = l.master_detail && !selected_id.get().is_empty();
                            let table_usable = if split_open {
                                (l.usable - 330.0 - l.gap).max(320.0)
                            } else {
                                l.usable
                            };
                            let show_rule = table_usable >= 760.0;
                            let show_traffic = table_usable >= 560.0;
                            let count_total = rows_memo.with(|r| r.len());
                            let divider = pos.index() + 1 < count_total;
                            let prefs = u.prefs();
                            let row_open = row.clone();
                            let sel_fn = sel_cell.clone();
                            let close_cb: Option<Box<dyn Fn()>> =
                                if !history || row.active == Some(true) {
                                    let uc = u.clone();
                                    let rid = row.id.clone();
                                    Some(Box::new(move || {
                                        close_connection_action(&uc, rid.clone(), None);
                                    }))
                                } else {
                                    None
                                };
                            return activity_table_row(
                                &row,
                                history,
                                &prefs,
                                divider,
                                show_rule,
                                show_traffic,
                                move || sel_fn(row_open.clone()),
                                close_cb,
                            );
                        }

                        let split_pad = !desktop && l.master_detail;
                        let active_id = if !selected_id.get().is_empty() {
                            Some(selected_id.get())
                        } else if split_pad {
                            rows_memo.with(|r| r.first().map(|f| f.id.clone()))
                        } else {
                            None
                        };
                        let is_selected =
                            (desktop || split_pad) && active_id.as_deref() == Some(row.id.as_str());
                        let host = destination_label(&row);
                        let mode = if history { "request" } else { "connection" };
                        let zh = !u.t("1", "").is_empty();
                        let elapsed =
                            format_activity_elapsed(row.started_at.as_deref().unwrap_or(""));
                        let rule_str = if row.rule.is_empty() {
                            "—".to_owned()
                        } else {
                            row.rule.clone()
                        };
                        let route_str = format_route_chain(&row);

                        let ui_d = u.clone();
                        let sel_d = sel_cell.clone();
                        let row_d = row.clone();
                        let host_c = host.clone();
                        let notice_c = u.tr("已复制地址", "Address copied");
                        let ui_r = u.clone();
                        let rule_r = rule_cell.clone();
                        let row_r = row.clone();
                        let ui_cls = u.clone();
                        let cls_id = row.id.clone();
                        let domain_check = if history {
                            DomainName::Requests
                        } else {
                            DomainName::Connections
                        };
                        let can_close = (!history || row.active == Some(true))
                            && ui_d.client.pending() == 0
                            && ui_d.client.domains().fresh_domains(&[domain_check]);

                        let cmds = vec![
                            ObjectCommand {
                                id: format!("activity-details-{}", row.id),
                                label: u.tr("连接详情…", "Connection details…"),
                                icon: Some(IconName::Info),
                                danger: false,
                                disabled: false,
                                run: Rc::new(move || sel_d(row_d.clone())),
                            },
                            ObjectCommand {
                                id: format!("activity-copy-{}", row.id),
                                label: u.tr("复制目标地址", "Copy destination"),
                                icon: Some(IconName::Copy),
                                danger: false,
                                disabled: false,
                                run: Rc::new(move || copy_text(&ui_d, &host_c, &notice_c)),
                            },
                            ObjectCommand {
                                id: format!("activity-rule-{}", row.id),
                                label: u.tr("以此域名添加规则…", "Add rule…"),
                                icon: Some(IconName::Plus),
                                danger: false,
                                disabled: false,
                                run: Rc::new(move || rule_r(row_r.clone())),
                            },
                            ObjectCommand {
                                id: format!("activity-close-{mode}-{}", row.id),
                                label: ui_r.tr("关闭此连接", "Close connection"),
                                icon: Some(IconName::Unplug),
                                danger: true,
                                disabled: !can_close,
                                run: Rc::new(move || {
                                    close_connection_action(&ui_cls, cls_id.clone(), None);
                                }),
                            },
                        ];

                        let sel_press = sel_cell.clone();
                        let row_press = row.clone();
                        let divider = pos.index() + 1 < rows_memo.with(|r| r.len());

                        let mut main_btn = view()
                            .role(AccessibilityRole::Button)
                            .test_id(&format!("activity-row-{mode}-{}", row.id))
                            .label(host.clone())
                            .flex_1()
                            .min_w_0()
                            .px(px(14.0))
                            .py(px(10.0))
                            .min_h(px(58.0))
                            .flex_row()
                            .items_center()
                            .gap(px(spacing::MD))
                            .on_press(move || sel_press(row_press.clone()))
                            .hover(move |s| {
                                s.bg(if is_selected {
                                    Palette::accent_fill()
                                } else {
                                    Palette::hover()
                                })
                            })
                            .active(move |s| {
                                s.bg(if is_selected {
                                    Palette::accent_fill()
                                } else {
                                    Palette::SOFT
                                })
                            })
                            .child(
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.0))
                                    .child(
                                        text(host.clone())
                                            .number_of_lines(1)
                                            .text_size(px(font_sm()))
                                            .line_height(px(20.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(Palette::TEXT),
                                    )
                                    .child(
                                        text(format!(
                                            "{} · {} · {}",
                                            row.network.to_ascii_uppercase(),
                                            rule_str,
                                            route_str
                                        ))
                                        .number_of_lines(1)
                                        .text_size(px(font_note()))
                                        .line_height(px(18.0))
                                        .text_color(Palette::MUTED),
                                    ),
                            );

                        let right_col = if history {
                            let tone = history_status_tone(&row);
                            let fg = tone.text_color();
                            view()
                                .items_end()
                                .gap(px(2.0))
                                .child(
                                    text(history_status_label(&row, zh))
                                        .text_size(px(font_note()))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg),
                                )
                                .child(
                                    text(elapsed)
                                        .text_size(px(font_note()))
                                        .tabular_nums()
                                        .text_color(Palette::MUTED),
                                )
                        } else {
                            view()
                                .items_end()
                                .gap(px(2.0))
                                .child(
                                    text(format!(
                                        "↓ {}",
                                        bytes_u64(
                                            row.download_bytes.saturating_add(row.upload_bytes)
                                        )
                                    ))
                                    .text_size(px(font_note()))
                                    .font_weight(FontWeight::MEDIUM)
                                    .tabular_nums()
                                    .text_color(Palette::TEXT),
                                )
                                .child(
                                    text(elapsed)
                                        .text_size(px(font_note()))
                                        .tabular_nums()
                                        .text_color(Palette::MUTED),
                                )
                        };
                        main_btn = main_btn.child(right_col);

                        let mut container = view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .pr(px(8.0))
                            .bg(if is_selected {
                                Palette::accent_fill()
                            } else {
                                Palette::PANEL
                            })
                            .child(main_btn)
                            .child(object_menu(
                                Some(&format!("activity-menu-{}", row.id)),
                                host,
                                cmds,
                                true,
                            ));
                        if divider {
                            container = container.border_b_1().border_color(Palette::LINE);
                        }
                        container.into_element()
                    })
                },
            )
            .keys(move || rows_memo.with(|r| r.iter().map(|c| c.id.clone()).collect::<Vec<_>>()))
            .estimated_item_size(px(est_size))
            .content_padding_bottom(px(spacing::XXS))
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(Palette::BORDER)
            .rounded(px(if is_desktop() { 12.0 } else { radius_card() }))
            .border_curve(BorderCurve::Continuous)
            .bg(Palette::PANEL)
            .overflow_hidden();

            vl = apply_finish(vl, FinishKind::Card);

            if is_desktop() {
                let uh = ui_head.clone();
                vl = vl.header(dynamic(move || {
                    let l = layout.get();
                    let split_open = l.master_detail && !selected_id.get().is_empty();
                    let table_usable = if split_open {
                        (l.usable - 330.0 - l.gap).max(320.0)
                    } else {
                        l.usable
                    };
                    let show_rule = table_usable >= 760.0;
                    let show_traffic = table_usable >= 560.0;
                    activity_table_header(history, &uh.prefs(), show_rule, show_traffic)
                }));
            }

            vl = vl.empty(dynamic(move || {
                let u = ui_empty.clone();
                let filt = is_filtered.get();
                let title = if filt {
                    u.tr("没有匹配记录", "No matches")
                } else {
                    u.tr("暂无记录", "No records")
                };
                let body = if filt {
                    if history {
                        u.tr(
                            "当前协议与状态筛选下没有匹配的请求历史。",
                            "No request history matches the current filters.",
                        )
                    } else {
                        u.tr(
                            "当前协议筛选下没有匹配的活动连接。",
                            "No active connections match the current filters.",
                        )
                    }
                } else {
                    u.tr(
                        "连接活动出现后将在这里显示",
                        "Connection activity will appear here",
                    )
                };
                let btn = filt.then(|| {
                    action_button(ActionProps {
                        label: u.tr("清除筛选条件", "Clear filters"),
                        kind: ActionKind::Secondary,
                        small: true,
                        on_press: clear_empty.clone(),
                        ..Default::default()
                    })
                });
                empty_state(
                    if filt {
                        IconName::Search
                    } else {
                        IconName::Activity
                    },
                    title,
                    Some(&body),
                    btn,
                )
            }));

            vl.into_element()
        })
    };

    let build_workspace: Rc<dyn Fn() -> AnyElement> =
        {
            let ui_ws = ui.clone();
            let clear_pane = clear_selection.clone();
            let rule_pane = open_rule_for.clone();
            let bl = build_list;
            Rc::new(move || {
                let u = ui_ws.clone();
                let l = layout.get();
                let desktop = is_desktop();
                let split_pad = !desktop && l.master_detail;
                let sel_id = selected_id.get();

                let source = u
                    .client
                    .state()
                    .map(|s| {
                        if history {
                            s.request_history
                        } else {
                            s.connections
                        }
                    })
                    .unwrap_or_default();
                let live_sel = if sel_id.is_empty() {
                    None
                } else {
                    source.into_iter().find(|r| r.id == sel_id)
                };
                let is_live = live_sel.is_some();
                let active_sel = if !sel_id.is_empty() {
                    live_sel.or_else(|| captured.get())
                } else if split_pad {
                    rows_memo.with(|r| r.first().cloned())
                } else {
                    None
                };
                let split_desktop =
                    desktop && l.master_detail && !sel_id.is_empty() && active_sel.is_some();

                let mut row_wrap = view().flex_1().min_h_0().flex_row().child(bl());
                if (split_desktop || split_pad)
                    && let Some(sel) = active_sel
                {
                    let mut inspector =
                        view()
                            .w(px(if desktop { 330.0 } else { 320.0 }))
                            .min_h_0()
                            .ml(px(l.gap))
                            .rounded(px(radius_card()))
                            .border_curve(BorderCurve::Continuous)
                            .border_1()
                            .border_color(Palette::BORDER)
                            .bg(Palette::PANEL)
                            .overflow_hidden()
                            .child(scroll().flex_1().p(px(spacing::LG)).child(
                                activity_detail_view(
                                    &u,
                                    &sel,
                                    history,
                                    if sel_id.is_empty() { true } else { is_live },
                                    if desktop {
                                        Some(clear_pane.clone())
                                    } else {
                                        None
                                    },
                                    rule_pane.clone(),
                                ),
                            ));
                    inspector = apply_finish(inspector, FinishKind::Card);
                    row_wrap = row_wrap.child(inspector);
                } else if split_pad {
                    let mut empty_pane = view()
                        .w(px(320.0))
                        .min_h_0()
                        .ml(px(l.gap))
                        .rounded(px(radius_card()))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(Palette::BORDER)
                        .bg(Palette::PANEL)
                        .items_center()
                        .justify_center()
                        .p(px(spacing::LG))
                        .child(empty_state(
                            IconName::Activity,
                            u.tr("选择一条连接查看详情", "Select a record to view details"),
                            None,
                            None,
                        ));
                    empty_pane = apply_finish(empty_pane, FinishKind::Card);
                    row_wrap = row_wrap.child(empty_pane);
                }
                row_wrap.into_element()
            })
        };

    let ui_modal = ui;
    let clear_modal = clear_selection;
    let rule_modal = open_rule_for;
    let overlay_el = dynamic(move || {
        let u = ui_modal.clone();
        let l = layout.get();
        if l.master_detail {
            return view().into_element();
        }
        let sel_id = selected_id.get();
        if sel_id.is_empty() {
            return view().into_element();
        }
        let source = u
            .client
            .state()
            .map(|s| {
                if history {
                    s.request_history
                } else {
                    s.connections
                }
            })
            .unwrap_or_default();
        let live_sel = source.into_iter().find(|r| r.id == sel_id);
        let is_live = live_sel.is_some();
        let Some(conn) = live_sel.or_else(|| captured.get()) else {
            return view().into_element();
        };

        let dest = destination_label(&conn);
        let zh = !u.t("1", "").is_empty();
        let status_lbl = if history {
            history_status_label(&conn, zh).to_owned()
        } else if is_live && conn.active == Some(true) {
            u.tr("活跃", "Active")
        } else {
            u.tr("已结束", "Ended")
        };
        let subtitle = format!(
            "{} · {} · {} {}",
            conn.network.to_ascii_uppercase(),
            status_lbl,
            u.t("建立于", "Started"),
            format_activity_time(conn.started_at.as_deref().unwrap_or("")),
        );

        let body = activity_detail_view(
            &u,
            &conn,
            history,
            is_live,
            Some(clear_modal.clone()),
            rule_modal.clone(),
        );
        if is_desktop() {
            dialog_modal(DialogProps {
                title: dest,
                subtitle: Some(subtitle),
                on_close: clear_modal.clone(),
                footer: None,
                content: vec![body],
            })
        } else {
            bottom_sheet(dest, Some(&subtitle), clear_modal.clone(), vec![body])
        }
    });

    let content = dynamic(move || {
        let l = layout.get();
        view()
            .flex_1()
            .min_h_0()
            .p(px(l.inset))
            .gap(px(spacing::SM))
            .child(dynamic({
                let bt = build_top.clone();
                move || bt()
            }))
            .child(dynamic({
                let bw = build_workspace.clone();
                move || bw()
            }))
            .into_element()
    });

    view()
        .flex_1()
        .min_h_0()
        .child(content)
        .child(overlay_el)
        .child(when(
            move || manual.get().is_some(),
            move || manual_rule_dialog(manual.get(), Rc::new(move || manual.set(None))),
        ))
        .into_element()
}
