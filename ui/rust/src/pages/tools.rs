use std::cell::Cell;
use std::rc::Rc;

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::about::ABOUT_LINKS;
use crate::connection_state::connection_state;
use crate::product_copy::copy_pair;
use crate::proxy_groups::is_manual_selector;
use crate::ui::context::{
    ConfirmationOptions, Page, confirm_action, copy_text, use_app, use_draft_guard, use_layout,
    use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, ChoiceOption, FieldProps, action_button, action_row,
    external_link_button, select_menu, text_field, toggle_switch,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, ListRowProps, apply_finish, card, detail_row, hint_text, list_row, list_surface,
    section_header, separator,
};
use crate::ui::tokens::{Palette, StatusTone, font_xs, spacing};

pub fn tools_page() -> AnyElement {
    let ui = use_app();
    let sections: Vec<(&str, &str, Vec<(Page, &str, IconName)>)> = vec![
        (
            "偏好",
            "Preferences",
            vec![
                (Page::Settings, "nav-settings", IconName::SlidersHorizontal),
                (Page::Appearance, "page-tr-001", IconName::Palette),
            ],
        ),
        (
            "网络",
            "Network",
            vec![
                (Page::Connections, "nav-connections", IconName::ListFilter),
                (Page::Resources, "nav-resources", IconName::Layers),
                (Page::Logs, "nav-logs", IconName::FileText),
            ],
        ),
        (
            "工具",
            "Tools",
            vec![
                (
                    Page::Diagnostics,
                    "diagnostics-title",
                    IconName::ShieldCheck,
                ),
                (Page::Backups, "backup-title", IconName::Download),
                (Page::Converter, "page-tr-002", IconName::RefreshCw),
                (Page::About, "nav-about", IconName::Info),
            ],
        ),
    ];

    let layout = use_layout();
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let mut body = view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION));
            for (szh, sen, rows) in &sections {
                let len = rows.len();
                let list_rows: Vec<AnyElement> = rows
                    .iter()
                    .enumerate()
                    .map(|(idx, (pg, copy_key, ic))| {
                        let (zh, en) = copy_pair(copy_key).unwrap_or(("", ""));
                        let u_nav = u.clone();
                        let target_page = *pg;
                        list_row(ListRowProps {
                            test_id: Some(format!("tool-{}", target_page.as_str())),
                            title: u.tr(zh, en),
                            icon: Some(*ic),
                            disclosure: true,
                            divider: idx + 1 < len,
                            on_press: Some(Box::new(move || u_nav.navigate(target_page, None))),
                            ..Default::default()
                        })
                    })
                    .collect();
                body = body.child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(u.tr(szh, sen), None, None))
                        .child(list_surface(None, list_rows)),
                );
            }
            body
        }))
        .into_element()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
struct Health {
    #[serde(default)]
    session: String,
    #[serde(default)]
    engine: String,
    #[serde(default)]
    dns: String,
    #[serde(default)]
    node_tcp: String,
    #[serde(default)]
    https: String,
    #[serde(default)]
    elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
struct Watch {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    group: String,
    #[serde(default)]
    url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
struct ProbeReply {
    #[serde(default)]
    delay: u64,
    #[serde(default)]
    session_id: String,
}

fn valid_https_url(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("https://") else {
        return false;
    };
    let (host_part, _) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    !host_part.is_empty()
        && !host_part.contains(['?', '#', '@'])
        && !raw.contains(['?', '#', ' ', '\t', '\n', '\r'])
}

fn unix_iso_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("t+{secs}s")
}

pub fn diagnostics_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();

    let prefilled = {
        let mut map = ui.view_state.borrow_mut();
        let val = map
            .remove("diagnostics.prefillUrl")
            .and_then(|any| any.downcast::<String>().ok())
            .map(|r| (*r).clone());
        val
    };
    let changed = Rc::new(Cell::new(
        prefilled.as_deref().is_some_and(|s| !s.is_empty()),
    ));
    let probe_route = signal("current".to_owned());
    let group = signal(String::new());
    let url = signal(
        prefilled
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://www.gstatic.com/generate_204".to_owned()),
    );
    let watch = signal(Watch::default());
    let health: Signal<Option<Health>> = signal(None);
    let result = signal(String::new());
    let result_error = signal(String::new());
    let result_session = signal(String::new());
    let result_time = signal(String::new());

    // Initial watch & health loads
    {
        let u_w = ui.clone();
        let al_w = alive.clone();
        let ch_w = changed.clone();
        ui.client.spawn_task(async move {
            let val: Option<Watch> = u_w
                .client
                .run_typed("diagnostics.watchGet", json!({}), None)
                .await;
            if al_w.get()
                && let Some(w) = val
            {
                batch(|| {
                    watch.set(w.clone());
                    if !ch_w.get() {
                        if !w.group.is_empty() {
                            group.set(w.group);
                        }
                        if !w.url.is_empty() {
                            url.set(w.url);
                        }
                    }
                });
            }
        });
    }

    let load_health: Rc<dyn Fn(bool)> = {
        let u_h = ui.clone();
        let al_h = alive.clone();
        Rc::new(move |notify: bool| {
            if untracked(|| u_h.client.is_pending("diagnostics.healthGet")) {
                return;
            }
            let u_r = u_h.clone();
            let al_r = al_h.clone();
            u_h.client.spawn_task(async move {
                let notice = notify.then(|| u_r.tr("检测状态已刷新", "Checks refreshed"));
                let data = u_r
                    .client
                    .run_raw("diagnostics.healthGet", json!({}), notice)
                    .await;
                if al_r.get()
                    && let Some(v) = data
                {
                    health.set(serde_json::from_value::<Health>(v).ok());
                }
            });
        })
    };
    load_health(false);

    let save_watch: Rc<dyn Fn(bool)> = {
        let u_sw = ui.clone();
        let al_sw = alive.clone();
        Rc::new(move |enabled: bool| {
            let payload = if enabled {
                json!({
                    "enabled": true,
                    "group": group.get_untracked(),
                    "url": url.get_untracked(),
                })
            } else {
                json!({ "enabled": false, "group": "", "url": "" })
            };
            let u_r = u_sw.clone();
            let al_r = al_sw.clone();
            u_sw.client.spawn_task(async move {
                let val: Option<Watch> = u_r
                    .client
                    .run_typed(
                        "diagnostics.watchSet",
                        payload,
                        Some(u_r.tr("自动恢复策略已保存", "Recovery policy saved")),
                    )
                    .await;
                if al_r.get()
                    && let Some(w) = val
                {
                    watch.set(w);
                }
            });
        })
    };

    let probe_fn: Rc<dyn Fn()> = {
        let u_p = ui.clone();
        let al_p = alive.clone();
        Rc::new(move || {
            let busy = [
                "diagnostics.probe",
                "diagnostics.watchSet",
                "diagnostics.watchGet",
            ]
            .iter()
            .any(|c| u_p.client.is_pending(c));
            if busy {
                return;
            }
            let Some(cur_st) = u_p.client.state() else {
                return;
            };
            let sub_group = if probe_route.get_untracked() == "group" {
                Some(group.get_untracked())
            } else {
                None
            };
            let sub_url = url.get_untracked();
            let session = cur_st.vpn_session_id.clone();
            let selected_node = sub_group
                .as_deref()
                .and_then(|gname| {
                    u_p.client
                        .domains()
                        .summary()
                        .and_then(|s| s.groups.into_iter().find(|g| g.name == gname))
                        .and_then(|g| g.effective_selected_node.or(g.selected))
                })
                .unwrap_or_else(|| u_p.tr("未知", "Unknown"));
            let target_lbl = if let Some(ref g) = sub_group {
                format!("{g} → {selected_node}")
            } else {
                u_p.tr(
                    "当前连接（遵循当前模式和分流规则）",
                    "Current connection (current mode and rules)",
                )
            };
            batch(|| {
                result.set(String::new());
                result_error.set(String::new());
            });
            let u_r = u_p.clone();
            let al_r = al_p.clone();
            u_p.client.spawn_task(async move {
                let val: Option<ProbeReply> = u_r
                    .client
                    .run_typed(
                        "diagnostics.probe",
                        json!({ "group": sub_group, "url": sub_url }),
                        None,
                    )
                    .await;
                if al_r.get()
                    && u_r
                        .client
                        .state()
                        .is_some_and(|st| st.vpn_session_id == session)
                {
                    batch(|| {
                        let prefix = val
                            .as_ref()
                            .map(|v| format!("{} ms · ", v.delay))
                            .unwrap_or_default();
                        result.set(format!("{prefix}{target_lbl} · {sub_url}"));
                        result_error.set(if val.is_some() {
                            String::new()
                        } else {
                            let err = u_r.client.error_text();
                            if err.is_empty() {
                                u_r.tr("探测失败，请重试。", "Probe failed. Please retry.")
                            } else {
                                err
                            }
                        });
                        result_session
                            .set(val.map(|v| v.session_id).or(session).unwrap_or_default());
                        result_time.set(unix_iso_now());
                    });
                }
            });
        })
    };

    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let current = u.client.state().unwrap_or_default();
            let summary = u.client.domains().summary().unwrap_or_default();
            let busy = ["diagnostics.probe", "diagnostics.watchSet", "diagnostics.watchGet"]
                .iter()
                .any(|c| u.client.is_pending(c));
            let w_now = watch.get();
            let g_now = group.get();
            let url_now = url.get();
            let pr_now = probe_route.get();
            let url_ok = valid_https_url(&url_now);
            let selector = summary
                .groups
                .iter()
                .any(|g| g.name == g_now && is_manual_selector(g));

            let check_tone = |state: &str| -> StatusTone {
                match state {
                    "passed" => StatusTone::Success,
                    "failed" => StatusTone::Danger,
                    "notApplicable" => StatusTone::Neutral,
                    _ => StatusTone::Warning,
                }
            };
            let check_value = |state: &str| -> String {
                match state {
                    "passed" => u.tr("通过", "Passed"),
                    "failed" => u.tr("失败", "Failed"),
                    "notApplicable" => u.tr("不适用", "Not applicable"),
                    _ => u.tr("未测试", "Not tested"),
                }
            };

            let cur_health = health.get().filter(|h| {
                current.vpn_running
                    && current.vpn_session_id.as_deref() == Some(h.session.as_str())
                    && current.active_engine.as_deref() == Some(h.engine.as_str())
            });

            let make_recovery_card = || -> AnyElement {
                let mut items = vec![toggle_switch(
                    None,
                    u.tr("启用自动恢复", "Enable recovery"),
                    Some(u.t("仅支持手动 Selector 策略组", "Manual Selector groups only")),
                    move || w_now.enabled,
                    busy || (!w_now.enabled && (pr_now != "group" || !selector || !url_ok)),
                    false,
                    false,
                    {
                        let sw = save_watch.clone();
                        move |next| sw(next)
                    },
                )];
                if w_now.enabled {
                    items.push(hint_text(format!("{} · {}", w_now.group, w_now.url), false));
                    let sw = save_watch.clone();
                    items.push(action_button(ActionProps {
                        id: None,
                        label: u.tr("保存当前探测目标", "Save current target"),
                        kind: ActionKind::Secondary,
                        disabled: busy
                            || pr_now != "group"
                            || !selector
                            || !url_ok
                            || (w_now.group == g_now && w_now.url == url_now),
                        on_press: Rc::new(move || sw(true)),
                        ..Default::default()
                    }));
                }
                if pr_now != "group" || !selector {
                    items.push(hint_text(
                        u.tr(
                            "请切换到指定策略组检测，并选择手动 Selector 分组来设置自动恢复。",
                            "Choose a specific manual Selector group to configure recovery.",
                        ),
                        false,
                    ));
                }
                card(
                    Some(u.t("自动恢复", "Automatic recovery")),
                    None,
                    None,
                    false,
                    items,
                )
            };

            let vpn_state = connection_state(
                &current.vpn_lifecycle,
                current.vpn_running,
                current.network_protected,
                u.client.vpn_operation().map(Into::into),
            );
            let vpn_tone = if current.vpn_running {
                if current.network_protected && current.network_protect_error.is_none() {
                    StatusTone::Success
                } else {
                    StatusTone::Warning
                }
            } else {
                StatusTone::Neutral
            };
            let vpn_lbl = if vpn_state == crate::connection_state::ConnectionState::Protected {
                u.tr("已连接", "Connected")
            } else if current.vpn_running {
                u.tr("保护未确认", "Protection unconfirmed")
            } else {
                u.tr("未连接", "Disconnected")
            };

            let mut status_items = vec![detail_row(None, "VPN", vpn_lbl, Some(vpn_tone), false, false)];
            if current.vpn_running || current.vpn_lifecycle == "starting" {
                let c_stop = u.client.clone();
                status_items.push(action_button(ActionProps {
                    id: Some("diagnostics-stop".to_owned()),
                    label: u.tr("停止连接", "Stop connection"),
                    icon: Some(IconName::Stop),
                    kind: ActionKind::Stop,
                    loading: u.client.vpn_operation()
                        == Some(crate::model::VpnAction::Stop),
                    on_press: Rc::new(move || {
                        let c = c_stop.clone();
                        let c_s = c_stop.clone();
                        c_s.spawn_task(async move {
                            let _ = c.run("vpn.stop", json!({})).await;
                        });
                    }),
                    ..Default::default()
                }));
            }
            let prot_state = if current.network_protect_error.is_some() {
                "failed"
            } else if current.network_protected {
                "passed"
            } else {
                "notTested"
            };
            let dns_h = cur_health.as_ref().map(|h| h.dns.as_str()).unwrap_or("notTested");
            let tcp_h = cur_health.as_ref().map(|h| h.node_tcp.as_str()).unwrap_or("notTested");
            let https_h = cur_health.as_ref().map(|h| h.https.as_str()).unwrap_or("notTested");
            let cfg_s = if current.engine_loaded { "passed" } else { "notTested" };

            status_items.extend([
                detail_row(
                    None,
                    u.tr("运行内核", "Active engine"),
                    current.active_engine.clone().unwrap_or_else(|| "—".to_owned()),
                    Some(StatusTone::Neutral),
                    false,
                    false,
                ),
                detail_row(
                    None,
                    "DNS",
                    if current.dns.statistics_available {
                        format!(
                            "{} / {} / {}",
                            current.dns.handled_packets,
                            current.dns.cache_hits,
                            current.dns.cache_misses
                        )
                    } else {
                        u.tr("当前内核未提供统计", "Statistics unavailable from the engine")
                    },
                    None,
                    false,
                    false,
                ),
                separator(),
                detail_row(
                    None,
                    u.tr("配置载入", "Configuration"),
                    check_value(cfg_s),
                    Some(check_tone(cfg_s)),
                    false,
                    false,
                ),
                detail_row(
                    None,
                    u.tr("出站保护", "Outbound protection"),
                    check_value(prot_state),
                    Some(check_tone(prot_state)),
                    false,
                    false,
                ),
                detail_row(None, "DNS", check_value(dns_h), Some(check_tone(dns_h)), false, false),
                detail_row(
                    None,
                    u.tr("节点 TCP", "Node TCP"),
                    check_value(tcp_h),
                    Some(check_tone(tcp_h)),
                    false,
                    false,
                ),
                detail_row(
                    None,
                    "HTTPS",
                    check_value(https_h),
                    Some(check_tone(https_h)),
                    false,
                    false,
                ),
                action_button(ActionProps {
                    id: Some("refresh-checks".to_owned()),
                    label: u.tr("刷新检测状态", "Refresh checks"),
                    icon: Some(IconName::RefreshCw),
                    kind: ActionKind::Secondary,
                    loading: u.client.is_pending("diagnostics.healthGet"),
                    disabled: busy,
                    on_press: {
                        let lh = load_health.clone();
                        Rc::new(move || lh(true))
                    },
                    ..Default::default()
                }),
            ]);
            if let Some(ref err) = current.network_protect_error
                && !err.is_empty()
            {
                status_items.push(page_error(
                    Some("diagnostics-protection-error"),
                    err.clone(),
                    true,
                ));
            }

            let mut col1 = view().min_w_0().gap(px(spacing::SECTION)).child(card(
                Some(u.t("连接状态", "Connection status")),
                None,
                None,
                false,
                status_items,
            ));
            if l.overview {
                col1 = col1.flex_1().child(make_recovery_card());
            } else {
                col1 = col1.w_full();
            }

            // Probe card
            let mut probe_items = vec![select_menu(
                None,
                u.tr("检测路径", "Probe route"),
                move || probe_route.get(),
                vec![
                    ChoiceOption::simple("current", u.tr("当前连接", "Current connection")),
                    ChoiceOption::simple("group", u.tr("指定策略组", "Specific proxy group")),
                ],
                busy,
                move |next| probe_route.set(next),
            )];

            if pr_now == "group" {
                let g_opts: Vec<ChoiceOption> = summary
                    .groups
                    .iter()
                    .map(|g| ChoiceOption::simple(g.name.clone(), g.name.clone()))
                    .collect();
                let ch_g = changed.clone();
                probe_items.push(select_menu(
                    None,
                    u.tr("策略组", "Proxy group"),
                    move || group.get(),
                    g_opts,
                    busy,
                    move |val| {
                        ch_g.set(true);
                        group.set(val);
                    },
                ));
                let sel_node = summary
                    .groups
                    .iter()
                    .find(|g| g.name == g_now)
                    .and_then(|g| {
                        g.effective_selected_node
                            .clone()
                            .or_else(|| g.selected.clone())
                    })
                    .unwrap_or_else(|| u.tr("未知", "Unknown"));
                let cur_sel_val = if g_now.is_empty() {
                    u.tr("请选择策略组", "Select a proxy group")
                } else {
                    format!("{g_now} → {sel_node}")
                };
                probe_items.push(detail_row(
                    None,
                    u.tr("当前选择", "Current selection"),
                    cur_sel_val,
                    None,
                    false,
                    false,
                ));
                probe_items.push(hint_text(
                    u.tr(
                        "仅检测该组的当前选择，不代表规则模式下的实际出口。套餐信息等占位节点通常无法连接。",
                        "Tests only this group's selection, which may differ from rule-based routing. Subscription information placeholders usually cannot connect.",
                    ),
                    false,
                ));
            }

            let preset_opts = vec![
                ChoiceOption::simple("https://www.gstatic.com/generate_204", "Gstatic 204"),
                ChoiceOption::simple("https://cp.cloudflare.com/generate_204", "Cloudflare"),
                ChoiceOption::simple("https://github.com/robots.txt", "GitHub"),
                ChoiceOption::simple("custom", u.tr("自定义", "Custom")),
            ];
            let ch_p = changed.clone();
            probe_items.push(select_menu(
                None,
                u.tr("预设目标", "Target preset"),
                move || {
                    let cur = url.get();
                    if matches!(
                        cur.as_str(),
                        "https://www.gstatic.com/generate_204"
                            | "https://cp.cloudflare.com/generate_204"
                            | "https://github.com/robots.txt"
                    ) {
                        cur
                    } else {
                        "custom".to_owned()
                    }
                },
                preset_opts,
                busy,
                move |val| {
                    if val != "custom" {
                        ch_p.set(true);
                        url.set(val);
                    }
                },
            ));

            let mut url_fp = FieldProps::with_signal(u.tr("探测地址", "Probe URL"), url);
            url_fp.keyboard_type = KeyboardType::Url;
            url_fp.disabled = busy;
            {
                let ch_u = changed.clone();
                url_fp.on_change = Rc::new(move |val| {
                    ch_u.set(true);
                    url.set(val);
                });
            }
            probe_items.push(text_field(url_fp));
            if !url_ok {
                probe_items.push(hint_text(
                    u.tr(
                        "请输入不含凭据、查询参数或片段的 HTTPS 地址。",
                        "Enter an HTTPS URL without credentials, query or fragment.",
                    ),
                    true,
                ));
            }
            probe_items.push(action_button(ActionProps {
                id: Some("diagnostics-probe".to_owned()),
                label: if current.vpn_running {
                    u.tr("开始探测", "Run probe")
                } else {
                    u.tr("请先连接 VPN", "Connect VPN first")
                },
                kind: ActionKind::Primary,
                loading: u.client.is_pending("diagnostics.probe"),
                disabled: busy || !current.vpn_running || (pr_now == "group" && g_now.is_empty()) || !url_ok,
                on_press: probe_fn.clone(),
                ..Default::default()
            }));

            let r_str = result.get();
            let r_err = result_error.get();
            if !r_str.is_empty() {
                let same_sess =
                    current.vpn_running && current.vpn_session_id.as_deref() == Some(result_session.get().as_str());
                let r_tone = if same_sess {
                    if !r_err.is_empty() {
                        StatusTone::Danger
                    } else {
                        StatusTone::Success
                    }
                } else {
                    StatusTone::Neutral
                };
                let sess_txt = if same_sess {
                    u.tr("当前会话", "Current session")
                } else {
                    u.tr("历史会话结果", "Previous session result")
                };
                probe_items.push(detail_row(
                    None,
                    u.tr("最近探测", "Last probe"),
                    format!("{r_str}\n{}\n{sess_txt}", result_time.get()),
                    Some(r_tone),
                    false,
                    true,
                ));
            }
            if !r_err.is_empty() {
                probe_items.push(hint_text(
                    u.tr(
                        "目标探测失败，请检查上方检测路径、所选节点及目标网址。",
                        "Target probe failed. Check the route, selected node and target URL above.",
                    ),
                    true,
                ));
                probe_items.push(page_error(Some("diagnostics-probe-error"), r_err, true));
            }

            let mut col2 = view().min_w_0().gap(px(spacing::SECTION)).child(card(
                Some(u.t("目标服务探测", "Target service probe")),
                None,
                None,
                false,
                probe_items,
            ));
            if !l.overview {
                col2 = col2.w_full().child(make_recovery_card());
            } else {
                col2 = col2.flex_1();
            }

            let mut cols = view().w_full().items_start();
            if l.overview {
                cols = cols.flex_row().gap(px(l.gap));
            } else {
                cols = cols.flex_col().gap(px(spacing::SECTION));
            }

            let u_adv = u.clone();
            view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION))
                .child(action_row(vec![action_button(ActionProps {
                    id: Some("diagnostics-advanced".to_owned()),
                    label: u.tr("高级诊断", "Advanced diagnostics"),
                    icon: Some(IconName::Stethoscope),
                    kind: ActionKind::Secondary,
                    small: true,
                    on_press: Rc::new(move || u_adv.navigate(Page::AdvancedDiagnostics, None)),
                    ..Default::default()
                })]))
                .child(cols.child(col1).child(col2))
        }))
        .into_element()
}

pub fn advanced_diagnostics_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let init_g = ui
        .client
        .domains()
        .summary()
        .and_then(|s| s.groups.into_iter().next())
        .map(|g| g.name)
        .unwrap_or_default();
    let group = signal(init_g);
    let domains = signal(String::new());
    let report = signal(String::new());
    let report_ro = signal(String::new());
    effect(move || report_ro.set(report.get()));

    let u_busy = ui.clone();
    use_draft_guard(
        move || !domains.get().trim().is_empty(),
        move || domains.set(String::new()),
        move || u_busy.client.is_pending("diagnostics.serviceDns"),
    );

    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let busy = u.client.pending() > 0;
            let groups = u
                .client
                .domains()
                .summary()
                .map(|s| s.groups)
                .unwrap_or_default();
            let opts: Vec<ChoiceOption> = groups
                .into_iter()
                .map(|g| ChoiceOption::simple(g.name.clone(), g.name))
                .collect();

            let mut dom_fp = FieldProps::with_signal(u.tr("域名列表", "Domains"), domains);
            dom_fp.placeholder = Some("example.com, example.net".to_owned());
            dom_fp.disabled = busy;

            let u_doh = u.clone();
            let al_doh = alive.clone();
            let apply_btn = action_button(ActionProps {
                id: None,
                label: u.tr("应用 DoH 策略", "Apply DoH policy"),
                kind: ActionKind::Primary,
                loading: u.client.is_pending("diagnostics.serviceDns"),
                disabled: busy || group.get().is_empty() || domains.get().trim().is_empty(),
                on_press: Rc::new(move || {
                    let submitted = domains.get_untracked();
                    let g = group.get_untracked();
                    let rev = u_doh.client.state().map(|s| s.config_revision).unwrap_or(0);
                    let u_r = u_doh.clone();
                    let al_r = al_doh.clone();
                    u_doh.client.spawn_task(async move {
                        let res = u_r
                            .client
                            .run_raw(
                                "diagnostics.serviceDns",
                                json!({
                                    "domains": submitted,
                                    "group": g,
                                    "expectedRevision": rev,
                                }),
                                Some(u_r.tr("域名 DoH 策略已应用", "Domain DoH policy applied")),
                            )
                            .await;
                        if al_r.get() && res.is_some() && domains.get_untracked() == submitted {
                            domains.set(String::new());
                        }
                    });
                }),
                ..Default::default()
            });

            let u_gen = u.clone();
            let al_gen = alive.clone();
            let mut rep_items = vec![action_button(ActionProps {
                id: Some("generate-report".to_owned()),
                label: u.tr("生成报告", "Generate report"),
                kind: ActionKind::Secondary,
                loading: u.client.is_pending("diagnostics.report"),
                disabled: busy,
                on_press: Rc::new(move || {
                    let u_r = u_gen.clone();
                    let al_r = al_gen.clone();
                    u_gen.client.spawn_task(async move {
                        let val: Option<String> = u_r
                            .client
                            .run_typed("diagnostics.report", json!({}), None)
                            .await;
                        if al_r.get()
                            && let Some(r) = val
                        {
                            report.set(r);
                        }
                    });
                }),
                ..Default::default()
            })];

            let rep_now = report.get();
            if !rep_now.is_empty() {
                let mut rep_fp =
                    FieldProps::with_signal(u.tr("报告预览", "Report preview"), report_ro);
                rep_fp.multiline = true;
                rep_fp.disabled = true;
                rep_fp.on_change = Rc::new(|_| {});
                let u_cp = u.clone();
                let r_cp = rep_now.clone();
                let u_ex = u.clone();
                let r_ex = rep_now;
                rep_items.push(text_field(rep_fp));
                rep_items.push(action_row(vec![
                    action_button(ActionProps {
                        id: None,
                        label: u.tr("复制报告", "Copy report"),
                        icon: Some(IconName::FileText),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || {
                            copy_text(
                                &u_cp,
                                &r_cp,
                                &u_cp.tr("已复制诊断报告", "Diagnostic report copied"),
                            );
                        }),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        id: None,
                        label: u.tr("导出报告", "Export report"),
                        icon: Some(IconName::Download),
                        kind: ActionKind::Secondary,
                        disabled: busy,
                        on_press: Rc::new(move || {
                            let c = u_ex.client.clone();
                            let c_s = u_ex.client.clone();
                            let body = r_ex.clone();
                            c_s.spawn_task(async move {
                                let _ = c
                                    .run(
                                        "platform.export",
                                        json!({ "name": "Paws-diagnostics.json", "content": body }),
                                    )
                                    .await;
                            });
                        }),
                        ..Default::default()
                    }),
                ]));
            }

            view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION))
                .child(card(
                    Some(u.t("域名 DoH 策略", "Domain DoH policy")),
                    Some(u.t(
                        "通过所选策略组的 Cloudflare DoH 解析",
                        "Resolve with Cloudflare DoH via the selected group",
                    )),
                    None,
                    false,
                    vec![
                        select_menu(
                            None,
                            u.tr("策略组", "Proxy group"),
                            move || group.get(),
                            opts,
                            busy,
                            move |val| group.set(val),
                        ),
                        text_field(dom_fp),
                        hint_text(
                            u.tr("用逗号分隔多个域名", "Separate domains with commas"),
                            false,
                        ),
                        apply_btn,
                    ],
                ))
                .child(card(
                    Some(u.t("脱敏诊断报告", "Redacted diagnostic report")),
                    Some(u.t("不包含订阅密钥", "Subscription secrets are excluded")),
                    None,
                    false,
                    rep_items,
                ))
        }))
        .into_element()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportedFile {
    name: String,
    content: String,
}

pub fn backups_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let url = signal(String::new());
    let username = signal(String::new());
    let password = signal(String::new());

    let u_bg = ui.clone();
    use_draft_guard(
        move || !(url.get().is_empty() && username.get().is_empty() && password.get().is_empty()),
        move || {
            batch(|| {
                url.set(String::new());
                username.set(String::new());
                password.set(String::new());
            });
        },
        move || {
            u_bg.client.is_pending("backups.webdavRestore")
                || u_bg.client.is_pending("backups.webdavUpload")
        },
    );

    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let busy = u.client.pending() > 0;
            let url_now = url.get();
            let url_ok = valid_https_url(&url_now);
            let two_cols = is_desktop() && l.overview;

            let u_exp = u.clone();
            let al_exp = alive.clone();
            let export_btn = action_button(ActionProps {
                id: None,
                label: u.tr("导出备份文件…", "Export backup file…"),
                icon: Some(IconName::Download),
                kind: ActionKind::Secondary,
                loading: u.client.is_pending("backups.export"),
                disabled: busy,
                on_press: Rc::new(move || {
                    let u_r = u_exp.clone();
                    let al_r = al_exp.clone();
                    u_exp.client.spawn_task(async move {
                        let content: Option<String> =
                            u_r.client.run_typed("backups.export", json!({}), None).await;
                        if al_r.get()
                            && let Some(c) = content
                        {
                            let _ = u_r
                                .client
                                .run(
                                    "platform.export",
                                    json!({ "name": "Paws-backup.json", "content": c }),
                                )
                                .await;
                        }
                    });
                }),
                ..Default::default()
            });

            let u_rest = u.clone();
            let al_rest = alive.clone();
            let restore_btn = action_button(ActionProps {
                id: None,
                label: u.tr("选择备份文件…", "Choose a backup file…"),
                icon: Some(IconName::FileUp),
                kind: ActionKind::Secondary,
                loading: u.client.is_pending("backups.restore"),
                disabled: busy,
                on_press: Rc::new(move || {
                    let u_r = u_rest.clone();
                    let al_r = al_rest.clone();
                    u_rest.client.spawn_task(async move {
                        let file: Option<ImportedFile> = u_r
                            .client
                            .run_typed("platform.importFile", json!({}), None)
                            .await;
                        if al_r.get()
                            && let Some(f) = file
                        {
                            let title = if u_r.chinese.get() {
                                format!("从“{}”恢复配置？", f.name)
                            } else {
                                format!("Restore profiles from “{}”?", f.name)
                            };
                            let desc = u_r.tr(
                                "来源：本地文件。备份格式未记录生成时间。将新建配置副本，保留现有订阅和当前连接。",
                                "Source: local file. The backup format has no creation timestamp. Creates profile copies and keeps existing subscriptions and the current connection.",
                            );
                            let u_c = u_r.clone();
                            let f_content = f.content;
                            confirm_action(
                                u_r.clone(),
                                title,
                                ConfirmationOptions {
                                    action_label: u_r.tr("恢复配置副本", "Restore profile copies"),
                                    cancel_label: None,
                                    description: Some(desc),
                                    destructive: false,
                                },
                                move || {
                                    let c_s = u_c.client.clone();
                                    c_s.spawn_task(async move {
                                        let _ = u_c
                                            .client
                                            .run_raw(
                                                "backups.restore",
                                                json!({ "content": f_content }),
                                                Some(u_c.tr("备份已恢复", "Backup restored")),
                                            )
                                            .await;
                                    });
                                },
                            );
                        }
                    });
                }),
                ..Default::default()
            });

            let local_card = card(
                Some(u.t("本地备份", "Local backup")),
                None,
                None,
                false,
                vec![
                    hint_text(
                        u.tr(
                            "备份包含订阅地址、覆写与节点密钥，请妥善保管。",
                            "Backups include subscription URLs, overrides and node secrets. Store them securely.",
                        ),
                        false,
                    ),
                    export_btn,
                    separator(),
                    hint_text(
                        u.tr(
                            "恢复时新建配置副本，保留当前配置与连接状态。",
                            "Restoring creates profile copies and preserves the active profile and connection.",
                        ),
                        false,
                    ),
                    restore_btn,
                ],
            );

            let mut url_fp = FieldProps::with_signal(u.tr("备份文件地址", "Backup file URL"), url);
            url_fp.keyboard_type = KeyboardType::Url;
            url_fp.placeholder = Some("https://example.com/Paws-backup.json".to_owned());
            let user_fp = FieldProps::with_signal(u.tr("用户名", "Username"), username);
            let mut pass_fp = FieldProps::with_signal(
                u.tr("密码或应用专用密码", "Password or app password"),
                password,
            );
            pass_fp.password = true;

            let webdav_run = {
                let u_w = u.clone();
                Rc::new(move |cmd: &'static str| {
                    let u_r = u_w.clone();
                    let payload = json!({
                        "url": url.get_untracked(),
                        "username": username.get_untracked(),
                        "password": password.get_untracked(),
                    });
                    u_w.client.spawn_task(async move {
                        let _ = u_r
                            .client
                            .run_raw(cmd, payload, Some(u_r.tr("操作已完成", "Operation completed")))
                            .await;
                    });
                })
            };

            let mut dav_items = vec![text_field(url_fp), text_field(user_fp)];
            if !url_now.is_empty() && !url_ok {
                dav_items.push(hint_text(
                    u.tr(
                        "请输入不含凭据、查询参数或片段的 HTTPS 地址。",
                        "Enter an HTTPS URL without credentials, query or fragment.",
                    ),
                    true,
                ));
            }
            dav_items.push(text_field(pass_fp));

            let wr_up = webdav_run.clone();
            let wr_dl = webdav_run;
            let u_dl = u.clone();
            let url_dl = url_now;
            dav_items.push(action_row(vec![
                action_button(ActionProps {
                    id: None,
                    label: u.tr("上传备份", "Upload backup"),
                    kind: ActionKind::Primary,
                    loading: u.client.is_pending("backups.webdavUpload"),
                    disabled: !url_ok || busy,
                    on_press: Rc::new(move || wr_up("backups.webdavUpload")),
                    ..Default::default()
                }),
                action_button(ActionProps {
                    id: None,
                    label: u.tr("下载并恢复…", "Download and restore…"),
                    kind: ActionKind::Secondary,
                    loading: u.client.is_pending("backups.webdavRestore"),
                    disabled: !url_ok || busy,
                    on_press: Rc::new(move || {
                        let wr = wr_dl.clone();
                        let note = u_dl.tr(
                            "将新建配置副本，保留现有订阅与连接。服务器未在恢复前提供备份时间或内容预览。",
                            "Creates profile copies and keeps existing subscriptions and connections. The server provides no timestamp or content preview before restore.",
                        );
                        confirm_action(
                            u_dl.clone(),
                            u_dl.tr("下载远程备份并恢复？", "Download and restore the remote backup?"),
                            ConfirmationOptions {
                                action_label: u_dl.tr("下载并恢复", "Download and restore"),
                                cancel_label: None,
                                description: Some(format!("{url_dl}\n{note}")),
                                destructive: false,
                            },
                            move || wr("backups.webdavRestore"),
                        );
                    }),
                    ..Default::default()
                }),
            ]));

            let dav_card = card(
                Some(u.t("WebDAV 备份", "WebDAV backup")),
                Some(u.t(
                    "凭据仅保存在当前页面内存中",
                    "Credentials remain in memory only",
                )),
                None,
                false,
                dav_items,
            );

            let mut col1 = view().min_w_0().child(local_card);
            let mut col2 = view().min_w_0().child(dav_card);
            let mut grid = view().w_full().items_start();
            if two_cols {
                col1 = col1.flex_1();
                col2 = col2.flex_1();
                grid = grid.flex_row().gap(px(l.gap));
            } else {
                col1 = col1.w_full();
                col2 = col2.w_full();
                grid = grid.flex_col().gap(px(spacing::SECTION));
            }
            view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .child(grid.child(col1).child(col2))
        }))
        .into_element()
}

pub fn about_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();

    scroll()
        .test_id("about-scroll")
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let about = u
                .client
                .state()
                .map(|s| s.about)
                .unwrap_or_default();

            let render_component = |name: &str,
                                    version: Option<&str>,
                                    license: &str,
                                    index: usize|
             -> AnyElement {
                let mut col = view()
                    .test_id(&format!("about-component-{index}"))
                    .min_w_0()
                    .gap(px(spacing::SM))
                    .child(
                        text(name.to_owned())
                            .test_id(&format!("about-name-{index}"))
                            .min_w_0()
                            .text_size(px(if is_desktop() { 14.0 } else { 15.0 }))
                            .line_height(px(20.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Palette::TEXT),
                    );
                if let Some(v) = version {
                    let ver_display = if v.is_empty() {
                        u.tr("未知版本", "Unknown version")
                    } else {
                        v.to_owned()
                    };
                    col = col.child(
                        text(ver_display)
                            .test_id(&format!("about-version-{index}"))
                            .selectable(true)
                            .min_w_0()
                            .max_w(percentage(100.0))
                            .text_size(px(13.0))
                            .line_height(px(20.0))
                            .text_color(Palette::MUTED),
                    );
                }
                col.child(
                    view()
                        .test_id(&format!("about-actions-{index}"))
                        .child(action_row(vec![
                            external_link_button(
                                Some(&format!("about-source-{index}")),
                                u.tr("源代码", "Source code"),
                                ABOUT_LINKS[index].url,
                                true,
                            ),
                            external_link_button(
                                Some(&format!("about-license-{index}")),
                                license,
                                ABOUT_LINKS[index + 1].url,
                                true,
                            ),
                        ])),
                )
                .into_element()
            };

            let mut badge_tile = view()
                .w(px(56.0))
                .h(px(56.0))
                .border_1()
                .rounded(px(16.0))
                .border_curve(BorderCurve::Continuous)
                .items_center()
                .justify_center()
                .child(icon(IconName::PawPrint, 26.0, Palette::ACCENT));
            badge_tile = apply_finish(badge_tile, FinishKind::Raised);

            let hero = view()
                .items_center()
                .gap(px(spacing::SM))
                .pt(px(spacing::SM))
                .pb(px(spacing::LG))
                .child(badge_tile)
                .child(
                    text("Paws")
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(hint_text(
                    u.tr(
                        "HarmonyOS 原生多内核代理客户端",
                        "A native multi-engine proxy client for HarmonyOS",
                    ),
                    false,
                ));

            let u_cp = u.clone();
            let copy_str = format!(
                "Paws {}\nCore {}\nUI {} {}\nRust {}",
                about.app_version,
                about.core_version,
                about.ui_runtime,
                about.ui_runtime_version,
                about.rust_version
            );
            let version_card = view().test_id("about-version-section").child(card(
                Some(u.t("版本", "Version")),
                None,
                None,
                false,
                vec![
                    detail_row(
                        None,
                        u.tr("应用版本", "App version"),
                        about.app_version.clone(),
                        None,
                        false,
                        true,
                    ),
                    action_row(vec![action_button(ActionProps {
                        id: None,
                        label: u.tr("复制版本信息", "Copy version info"),
                        icon: Some(IconName::Copy),
                        kind: ActionKind::Secondary,
                        small: true,
                        on_press: Rc::new(move || {
                            copy_text(
                                &u_cp,
                                &copy_str,
                                &u_cp.tr("版本信息已复制", "Version info copied"),
                            );
                        }),
                        ..Default::default()
                    })]),
                ],
            ));

            let engines_card = view().test_id("about-engine-section").child(card(
                Some(u.t("代理内核", "Proxy engines")),
                None,
                None,
                false,
                vec![
                    render_component("Mihomo", Some(&about.mihomo_version), "GPL-3.0", 0),
                    separator(),
                    render_component(
                        "sing-box",
                        Some(&about.sing_box_version),
                        "GPL-3.0-or-later",
                        2,
                    ),
                    separator(),
                    render_component("meow-rs", Some(&about.meow_rs_version), "MIT", 4),
                ],
            ));

            let ack_card = view().test_id("about-ack-section").child(card(
                Some(u.t("开源致谢", "Open source acknowledgements")),
                None,
                None,
                false,
                vec![
                    render_component("Native Shell", None, &u.tr("许可证", "License"), 6),
                    separator(),
                    view()
                        .test_id("about-component-flclash")
                        .min_w_0()
                        .gap(px(spacing::SM))
                        .child(
                            text("FlClash")
                                .text_size(px(if is_desktop() { 14.0 } else { 15.0 }))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Palette::TEXT),
                        )
                        .child(hint_text(
                            u.tr(
                                "Mihomo 的 HarmonyOS 桥接源自 FlClash，使用 GPL-3.0 许可证。",
                                "The HarmonyOS bridge for Mihomo originates from FlClash and is licensed under GPL-3.0.",
                            ),
                            false,
                        ))
                        .child(action_row(vec![
                            external_link_button(
                                Some("about-source-8"),
                                u.tr("源代码", "Source code"),
                                ABOUT_LINKS[8].url,
                                true,
                            ),
                            external_link_button(
                                Some("about-adaptations"),
                                u.tr(
                                    "第三方组件与适配说明",
                                    "Third-party components and adaptations",
                                ),
                                ABOUT_LINKS[9].url,
                                true,
                            ),
                        ]))
                        .into_element(),
                ],
            ));

            let u_priv = u.clone();
            let privacy_card = view().test_id("about-privacy-section").child(card(
                Some(u.t("隐私与数据", "Privacy and data")),
                None,
                None,
                false,
                vec![action_button(ActionProps {
                    id: Some("about-privacy".to_owned()),
                    label: u.tr("隐私说明", "Privacy notice"),
                    icon: Some(IconName::ShieldCheck),
                    kind: ActionKind::Secondary,
                    on_press: Rc::new(move || u_priv.navigate(Page::Privacy, None)),
                    ..Default::default()
                })],
            ));

            view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION))
                .child(hero)
                .child(version_card)
                .child(engines_card)
                .child(ack_card)
                .child(privacy_card)
        }))
        .into_element()
}

pub fn privacy_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();

    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let about = u.client.state().map(|s| s.about).unwrap_or_default();
            let _ = font_xs;

            let summary_rows: Vec<AnyElement> = about
                .privacy_summary
                .into_iter()
                .map(|line| {
                    view()
                        .flex_row()
                        .items_start()
                        .gap(px(spacing::SM))
                        .child(
                            text(line)
                                .selectable(true)
                                .flex_1()
                                .text_size(px(14.0))
                                .line_height(px(24.0))
                                .text_color(Palette::TEXT),
                        )
                        .into_element()
                })
                .collect();

            let svc_rows: Vec<AnyElement> = about
                .exit_ip_services
                .into_iter()
                .map(|svc| external_link_button(None, svc.name, svc.documentation_url, false))
                .collect();

            view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION))
                .child(card(
                    Some(u.t("隐私与数据处理", "Privacy & data handling")),
                    None,
                    None,
                    false,
                    summary_rows,
                ))
                .child(card(
                    Some(u.t("出口 IP 服务", "Exit IP services")),
                    None,
                    None,
                    false,
                    svc_rows,
                ))
        }))
        .into_element()
}
