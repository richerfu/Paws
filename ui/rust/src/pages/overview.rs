use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nsh_core::prelude::*;
use serde_json::json;

use crate::connection_state::{ConnectionState, connection_state};
use crate::locale::{bytes, bytes_u64};
use crate::model::{DomainInput, DomainName};
use crate::proxy_groups::primary_selected_group;
use crate::ui::context::{
    AppContext, ConfirmationOptions, Page, confirm_action, use_app, use_domain_interests,
    use_layout,
};
use crate::ui::controls::{
    ActionKind, ActionProps, TabOption, action_button, action_row, segmented_tabs,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, ListRowProps, SpeedCell, apply_finish, badge, detail_row, empty_state, hint_text,
    icon_tile, list_row, list_surface, section_header, speed_grid,
};
use crate::ui::tokens::{
    Palette, StatusTone, control_row, font_note, font_sm, radius_card, spacing, status_colors,
};

use super::proxies::summary_policy_groups;

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn engine_display_name(engine: Option<&str>) -> String {
    match engine {
        None | Some("") => String::new(),
        Some("mihomo") => "Mihomo".to_owned(),
        Some("singbox" | "sing-box") => "sing-box".to_owned(),
        Some("meow") => "Meow".to_owned(),
        Some(other) => other.to_owned(),
    }
}

fn format_connection_duration(elapsed_ms: u64) -> String {
    let total_seconds = elapsed_ms / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

fn delay_status_tone(delay_ms: u64) -> StatusTone {
    if delay_ms < 150 {
        StatusTone::Success
    } else if delay_ms < 400 {
        StatusTone::Warning
    } else {
        StatusTone::Danger
    }
}

fn country_code_flag(code: &str) -> String {
    let mut out = String::new();
    for ch in code.trim().to_ascii_uppercase().chars() {
        if ch.is_ascii_uppercase()
            && let Some(emoji) = char::from_u32(127_397 + ch as u32)
        {
            out.push(emoji);
        }
    }
    out
}

fn schedule_second_tick(
    alive: Rc<std::cell::Cell<bool>>,
    active: Rc<dyn Fn() -> bool>,
    now_sig: Signal<u64>,
    holder: Rc<RefCell<Option<Spawned<()>>>>,
) {
    if !alive.get() || !active() {
        return;
    }
    let alive_t = alive.clone();
    let holder_t = holder.clone();
    let active_t = active.clone();
    let handle = set_timeout(Duration::from_secs(1), move || {
        if alive_t.get() && active_t() {
            now_sig.set(now_epoch_ms());
            schedule_second_tick(alive_t, active_t, now_sig, holder_t);
        }
    });
    *holder.borrow_mut() = Some(handle);
}

pub fn dashboard_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    use_domain_interests(|| vec![DomainInput::from(DomainName::Traffic)]);

    let now_sig = signal(now_epoch_ms());
    let tick_holder: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    let timer_alive = Rc::new(std::cell::Cell::new(true));
    {
        let u_eff = ui.clone();
        let holder_eff = tick_holder.clone();
        let alive_eff = timer_alive.clone();
        effect(move || {
            if let Some(prev) = holder_eff.borrow_mut().take() {
                prev.cancel();
            }
            let st = u_eff.client.state();
            let connected_at = st.as_ref().and_then(|s| s.vpn_connected_at);
            let vpn_state = st.as_ref().map(|s| {
                connection_state(
                    &s.vpn_lifecycle,
                    s.vpn_running,
                    s.network_protected,
                    u_eff.client.vpn_operation().map(Into::into),
                )
            });
            if u_eff.page() != Page::Dashboard
                || vpn_state != Some(ConnectionState::Protected)
                || connected_at.is_none()
            {
                return;
            }
            now_sig.set(now_epoch_ms());
            let u_check = u_eff.clone();
            schedule_second_tick(
                alive_eff.clone(),
                Rc::new(move || {
                    u_check.page() == Page::Dashboard
                        && u_check.client.state().is_some_and(|s| {
                            s.vpn_connected_at.is_some()
                                && connection_state(
                                    &s.vpn_lifecycle,
                                    s.vpn_running,
                                    s.network_protected,
                                    u_check.client.vpn_operation().map(Into::into),
                                ) == ConnectionState::Protected
                        })
                }),
                now_sig,
                holder_eff.clone(),
            );
        });
    }
    cleanup(move || {
        timer_alive.set(false);
        if let Some(prev) = tick_holder.borrow_mut().take() {
            prev.cancel();
        }
    });

    let ui_dyn = ui;
    scroll()
        .test_id("dashboard-scroll")
        .flex_1()
        .child(dynamic(move || {
            let u = ui_dyn.clone();
            let l = layout.get();
            let Some(current) = u.client.state() else {
                return view().into_element();
            };
            let home = u.client.domains().summary().unwrap_or_default();

            let vpn_state = connection_state(
                &current.vpn_lifecycle,
                current.vpn_running,
                current.network_protected,
                u.client.vpn_operation().map(Into::into),
            );
            let unconfirmed = u.client.vpn_unconfirmed().is_some();

            let duration_str = if vpn_state == ConnectionState::Protected
                && let Some(cat) = current.vpn_connected_at
            {
                let elapsed = now_sig.get().saturating_sub(cat);
                format_connection_duration(elapsed)
            } else {
                String::new()
            };

            let active_engine_badge = if vpn_state == ConnectionState::Protected {
                engine_display_name(current.active_engine.as_deref())
            } else {
                String::new()
            };

            let node_delay_ms = if current.mode == "direct" {
                None
            } else if current.mode == "global" {
                home.global_selected_delay_ms.filter(|&d| d > 0)
            } else {
                home.primary_selected_delay_ms.filter(|&d| d > 0)
            };

            let dot_color = if vpn_state == ConnectionState::Protected {
                Palette::SUCCESS
            } else if vpn_state == ConnectionState::Failed {
                Palette::DANGER
            } else if matches!(
                vpn_state,
                ConnectionState::Connecting
                    | ConnectionState::Stopping
                    | ConnectionState::Unprotected
            ) || unconfirmed
            {
                Palette::WARNING
            } else {
                Palette::FAINT
            };

            let status_label = if unconfirmed {
                u.tr("操作待确认", "Operation unconfirmed")
            } else {
                match vpn_state {
                    ConnectionState::Connecting => u.tr("正在连接", "Connecting"),
                    ConnectionState::Stopping => u.tr("正在断开", "Disconnecting"),
                    ConnectionState::Failed => u.tr("连接失败", "Connection failed"),
                    ConnectionState::Protected => u.tr("已连接", "Connected"),
                    ConnectionState::Unprotected => u.tr("保护未确认", "Protection unconfirmed"),
                    ConnectionState::Idle => u.tr("未连接", "Disconnected"),
                }
            };

            let profile_name = home
                .active_profile_name
                .clone()
                .unwrap_or_else(|| u.tr("连接前请选择配置", "Choose a profile before connecting"));
            let profile_summary = if duration_str.is_empty() {
                profile_name
            } else {
                format!("{profile_name} · {duration_str}")
            };

            let is_connecting = vpn_state == ConnectionState::Connecting;
            let is_stopping = vpn_state == ConnectionState::Stopping;
            let unavailable = unconfirmed
                || u.client.vpn_operation() == Some(crate::model::VpnAction::Stop)
                || (!current.vpn_running
                    && !is_connecting
                    && (current.active_profile.is_none() || u.client.pending() > 0));

            let mut conn_row = view()
                .test_id("connection-row")
                .flex_row()
                .items_center()
                .gap(px(spacing::MD))
                .min_w_0()
                .child(
                    view()
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(9.0))
                        .bg(if vpn_state == ConnectionState::Protected {
                            Palette::success_fill()
                        } else {
                            AdaptiveColor::new(hsla(0.0, 0.0, 0.0, 0.0), hsla(0.0, 0.0, 0.0, 0.0))
                        })
                        .items_center()
                        .justify_center()
                        .child(
                            view()
                                .w(px(10.0))
                                .h(px(10.0))
                                .rounded(px(5.0))
                                .bg(dot_color),
                        ),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            text(status_label)
                                .test_id("vpn-status")
                                .text_size(px(20.0))
                                .line_height(px(26.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if vpn_state == ConnectionState::Failed {
                                    Palette::DANGER
                                } else {
                                    Palette::TEXT
                                }),
                        )
                        .child(
                            text(profile_summary)
                                .test_id("home-profile-summary")
                                .number_of_lines(1)
                                .min_w_0()
                                .text_size(px(font_note()))
                                .line_height(px(18.0))
                                .tabular_nums()
                                .text_color(Palette::MUTED),
                        ),
                );
            if !active_engine_badge.is_empty() {
                conn_row = conn_row.child(badge(
                    Some("home-engine-badge"),
                    active_engine_badge,
                    Some(StatusTone::Brand),
                    false,
                    false,
                ));
            }

            let cur_mode = current.mode.clone();
            let cur_mode_cmp = current.mode.clone();
            let u_mode = u.clone();
            let mode_tabs = segmented_tabs(
                vec![
                    TabOption::simple("rule", u.tr("规则", "Rule")),
                    TabOption::simple("global", u.tr("全局", "Global")),
                    TabOption::simple("direct", u.tr("直连", "Direct")),
                ],
                move || cur_mode.clone(),
                move |m| {
                    if m != cur_mode_cmp {
                        let c = u_mode.client.clone();
                        let zh_mode = match m.as_str() {
                            "rule" => "规则",
                            "global" => "全局",
                            _ => "直连",
                        };
                        let msg = u_mode.tr(
                            &format!("运行模式已切换为{zh_mode}"),
                            &format!("Mode changed to {m}"),
                        );
                        let c_s = c.clone();
                        c_s.spawn_task(async move {
                            let _ = c.run_raw("mode.set", json!({ "mode": m }), Some(msg)).await;
                        });
                    }
                },
                Some("mode"),
                u.client.pending() > 0,
                None,
                false,
                false,
            );

            let mut cta_col = view().gap(px(spacing::SM));
            if current.active_profile.is_some() {
                let c_tog = u.client.clone();
                let cmd = if current.vpn_running || is_connecting {
                    "vpn.stop"
                } else {
                    "vpn.start"
                };
                let is_stop_style = current.vpn_running || is_connecting || is_stopping;
                cta_col = cta_col.child(action_button(ActionProps {
                    id: Some("home-connection-action".to_owned()),
                    label: if is_stopping {
                        u.tr("正在停止", "Stopping")
                    } else if current.vpn_running || is_connecting {
                        u.tr("停止", "Stop")
                    } else {
                        u.tr("连接", "Connect")
                    },
                    icon: if is_connecting || is_stopping {
                        None
                    } else if current.vpn_running {
                        Some(IconName::Stop)
                    } else {
                        Some(IconName::Power)
                    },
                    kind: if is_stop_style {
                        ActionKind::Stop
                    } else {
                        ActionKind::Primary
                    },
                    fill: true,
                    loading: is_connecting || is_stopping,
                    disabled: unavailable,
                    on_press: Rc::new(move || {
                        let c = c_tog.clone();
                        let c_s = c.clone();
                        c_s.spawn_task(async move {
                            let _ = c.run(cmd, json!({})).await;
                        });
                    }),
                    ..Default::default()
                }));
            } else {
                let u_add = u.clone();
                cta_col = cta_col.child(action_button(ActionProps {
                    id: Some("home-add-profile".to_owned()),
                    label: u.tr("添加订阅…", "Add subscription…"),
                    icon: Some(IconName::Plus),
                    kind: ActionKind::Primary,
                    fill: true,
                    on_press: Rc::new(move || {
                        u_add.navigate(Page::Profiles, None);
                        u_add.import_intent.update(|v| *v += 1);
                    }),
                    ..Default::default()
                }));
            }

            if vpn_state == ConnectionState::Failed {
                let u_diag = u.clone();
                cta_col = cta_col.child(action_button(ActionProps {
                    label: u.tr("打开诊断", "Open diagnostics"),
                    kind: ActionKind::Secondary,
                    fill: true,
                    on_press: Rc::new(move || u_diag.navigate(Page::Diagnostics, None)),
                    ..Default::default()
                }));
            }

            if vpn_state == ConnectionState::Unprotected && !unconfirmed {
                let u_chk = u.clone();
                cta_col = cta_col.child(action_button(ActionProps {
                    label: u.tr("确认状态", "Check status"),
                    kind: ActionKind::Secondary,
                    fill: true,
                    on_press: Rc::new(move || {
                        u_chk
                            .client
                            .retry_domains(&[DomainName::Config, DomainName::Status]);
                    }),
                    ..Default::default()
                }));
            }

            let mut status_card = view()
                .p(px(spacing::LG))
                .gap(px(12.0))
                .rounded(px(radius_card()))
                .border_curve(BorderCurve::Continuous)
                .bg(Palette::PANEL)
                .border_1()
                .border_color(Palette::BORDER)
                .child(conn_row)
                .child(mode_tabs)
                .child(cta_col);
            status_card = apply_finish(status_card, FinishKind::Card);

            let mut left_panel = view()
                .test_id("dashboard-status-panel")
                .min_w_0()
                .gap(px(spacing::SECTION))
                .child(status_card);
            if l.overview {
                left_panel = left_panel.w(px(l.connection));
            } else {
                left_panel = left_panel.w_full();
            }

            if let Some(ref protect_err) = current.network_protect_error
                && !protect_err.is_empty()
            {
                left_panel = left_panel.child(page_error(
                    Some("home-protection-error"),
                    protect_err.clone(),
                    true,
                ));
            }

            let node_name = if current.mode == "direct" {
                u.tr("直连", "Direct")
            } else if current.mode == "global" {
                home.global_selected_node
                    .clone()
                    .unwrap_or_else(|| u.tr("未选择", "Not selected"))
            } else {
                home.primary_selected_node
                    .clone()
                    .or(home.latest_rule_node.clone())
                    .unwrap_or_else(|| u.tr("未选择", "Not selected"))
            };
            let node_sub = if current.mode == "direct" {
                u.tr("直连模式", "Direct mode")
            } else if current.mode == "global" {
                u.tr("全局模式", "Global mode")
            } else if let Some(ref exp) = home.primary_selected_group
                && !exp.is_empty()
            {
                exp.clone()
            } else {
                primary_selected_group(&home.groups)
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| u.tr("规则模式", "Rule mode"))
            };

            let exit_val = if !current.vpn_running {
                u.tr("连接后显示", "Shown when connected")
            } else if !current.exit_location.ip.is_empty() {
                let mut parts = vec![current.exit_location.ip.clone()];
                let flag = country_code_flag(&current.exit_location.country_code);
                if !flag.is_empty() {
                    parts.push(flag);
                }
                if !current.exit_location.country.is_empty() {
                    parts.push(current.exit_location.country.clone());
                }
                parts.join(" · ")
            } else if current.exit_location.error.is_some() {
                u.tr("获取失败", "Lookup failed")
            } else {
                u.tr("正在获取…", "Fetching…")
            };

            let desktop = is_desktop();
            let u_nav_prox = u.clone();
            let mut node_row = view()
                .role(AccessibilityRole::Button)
                .test_id("all-proxies")
                .label(u.tr("代理节点", "Proxy nodes"))
                .min_h(px(control_row()))
                .px(px(if desktop { 14.0 } else { 16.0 }))
                .py(px(if desktop { 6.0 } else { 8.0 }))
                .flex_row()
                .items_center()
                .gap(px(if desktop { 10.0 } else { spacing::MD }))
                .border_b_1()
                .border_color(Palette::LINE)
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT))
                .on_press(move || u_nav_prox.navigate(Page::Proxies, None))
                .child(icon_tile(IconName::GitBranch, false, None))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            text(node_name.clone())
                                .test_id("home-node-value")
                                .label(node_name)
                                .number_of_lines(1)
                                .text_size(px(font_sm()))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Palette::TEXT),
                        )
                        .child(
                            text(node_sub)
                                .number_of_lines(1)
                                .text_size(px(font_note()))
                                .line_height(px(18.0))
                                .text_color(Palette::MUTED),
                        ),
                );
            if let Some(delay) = node_delay_ms {
                node_row = node_row.child(
                    text(format!("{delay} ms"))
                        .test_id("home-node-delay")
                        .text_size(px(font_note()))
                        .line_height(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .tabular_nums()
                        .text_color(status_colors(delay_status_tone(delay)).text),
                );
            }
            node_row = node_row.child(icon(IconName::ChevronRight, 16.0, Palette::FAINT));

            let exit_row = list_row(ListRowProps {
                icon: Some(IconName::Globe),
                title: u.tr("出口 IP", "Exit IP"),
                value: Some(exit_val),
                ..Default::default()
            });

            left_panel = left_panel.child(
                view()
                    .gap(px(spacing::SM))
                    .child(section_header(u.tr("节点", "Node"), None, None))
                    .child(list_surface(None, vec![node_row.into_element(), exit_row])),
            );

            let session_total = current
                .traffic
                .upload_bytes
                .saturating_add(current.traffic.download_bytes);
            let meta_speed = (vpn_state == ConnectionState::Protected)
                .then(|| format!("{} {}", u.t("本次", "Session"), bytes_u64(session_total)));
            let traffic_loaded = u.client.domains().has(&[DomainName::Traffic]);
            let show_rate = vpn_state == ConnectionState::Protected && traffic_loaded;

            let down_cell = SpeedCell {
                label: u.tr("下载", "Download"),
                value: if show_rate {
                    format!("{}/s", bytes(current.traffic.download_speed))
                } else {
                    "—".to_owned()
                },
                total: if show_rate {
                    bytes_u64(current.traffic.download_bytes)
                } else {
                    String::new()
                },
                upload: false,
            };
            let up_cell = SpeedCell {
                label: u.tr("上传", "Upload"),
                value: if show_rate {
                    format!("{}/s", bytes(current.traffic.upload_speed))
                } else {
                    "—".to_owned()
                },
                total: if show_rate {
                    bytes_u64(current.traffic.upload_bytes)
                } else {
                    String::new()
                },
                upload: true,
            };

            let mut rate_sec = view()
                .gap(px(spacing::SM))
                .child(section_header(
                    u.tr("速率", "Speed"),
                    meta_speed.as_deref(),
                    None,
                ))
                .child(speed_grid(down_cell, up_cell));
            let traffic_err = u.client.domain_error(&[DomainName::Traffic]);
            if !traffic_err.is_empty() {
                let u_retry = u.clone();
                rate_sec =
                    rate_sec
                        .child(page_error(None, traffic_err, true))
                        .child(action_button(ActionProps {
                            id: Some("home-traffic-retry".to_owned()),
                            label: u.tr("重新读取速率", "Reload speed"),
                            kind: ActionKind::Secondary,
                            small: true,
                            on_press: Rc::new(move || {
                                u_retry.client.retry_domains(&[DomainName::Traffic]);
                            }),
                            ..Default::default()
                        }));
            }
            left_panel = left_panel.child(rate_sec);

            let groups_meta = (!home.groups.is_empty()).then(|| {
                format!(
                    "{} {} · {} {}",
                    home.group_count,
                    u.t("组", "groups"),
                    home.global_node_count,
                    u.t("节点", "nodes")
                )
            });
            let groups_content = if home.groups.is_empty() {
                let u_add2 = u.clone();
                list_surface(
                    None,
                    vec![empty_state(
                        IconName::Rss,
                        u.tr("尚未选择订阅", "No subscription selected"),
                        Some(u.t(
                            "添加并启用订阅后即可选择节点",
                            "Add and activate a subscription to select nodes",
                        )),
                        Some(action_button(ActionProps {
                            label: u.tr("添加订阅…", "Add subscription…"),
                            icon: Some(IconName::Plus),
                            kind: ActionKind::Primary,
                            on_press: Rc::new(move || {
                                u_add2.navigate(Page::Profiles, None);
                                u_add2.import_intent.update(|v| *v += 1);
                            }),
                            ..Default::default()
                        })),
                    )],
                )
            } else {
                summary_policy_groups()
            };

            let mut right_panel = view()
                .test_id("dashboard-groups-panel")
                .min_w_0()
                .gap(px(spacing::SECTION))
                .child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(
                            u.tr("策略组", "Policy groups"),
                            groups_meta.as_deref(),
                            None,
                        ))
                        .child(groups_content),
                );
            if l.overview {
                right_panel = right_panel.flex_1();
            }

            let mut workspace = view()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(l.inset))
                .gap(px(if l.overview { l.gap } else { spacing::SECTION }))
                .child(left_panel)
                .child(right_panel);
            if l.overview {
                workspace = workspace.flex_row().items_start();
            }
            if desktop {
                workspace = workspace.test_id("desktop-dashboard-workspace");
            }
            workspace.into_element()
        }))
        .into_element()
}

fn legend_item(color: AdaptiveColor, label: String) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(view().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(color))
        .child(
            text(label)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .tabular_nums()
                .text_color(Palette::MUTED),
        )
        .into_element()
}

fn traffic_row(last: bool, child: AnyElement) -> AnyElement {
    let mut row = view().w_full().min_w_0().px(px(spacing::MD)).py(px(10.0));
    if !last {
        row = row.border_b_1().border_color(Palette::LINE);
    }
    row.child(child).into_element()
}

fn dns_sections_view(ui: &AppContext) -> AnyElement {
    let Some(current) = ui.client.state() else {
        return view().into_element();
    };
    let unavailable = ui.tr(
        "当前内核未提供统计",
        "Statistics unavailable from this engine",
    );
    let hijacking = current
        .dns
        .hijacking
        .unwrap_or(current.vpn_options.dns_hijacking);
    let tun_addrs = current
        .dns
        .tun_addresses
        .as_ref()
        .unwrap_or(&current.vpn_options.addresses);
    let policy_count = current
        .dns
        .nameserver_policy
        .as_ref()
        .map(|m| m.len())
        .unwrap_or(0);
    let dns_conf_err = current
        .dns
        .configuration_error
        .as_deref()
        .is_some_and(|s| !s.is_empty());

    let has_recent = current.dns.statistics_available && !current.dns.recent_queries.is_empty();

    let mut dns_rows = vec![
        traffic_row(
            false,
            detail_row(
                None,
                ui.t("DNS 劫持", "DNS hijacking"),
                if hijacking {
                    ui.t("开启", "Enabled")
                } else {
                    ui.t("关闭", "Disabled")
                },
                Some(if hijacking {
                    StatusTone::Success
                } else {
                    StatusTone::Neutral
                }),
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                ui.t("监听", "Listener"),
                if dns_conf_err {
                    &unavailable
                } else if current.dns.listen.is_empty() {
                    "—"
                } else {
                    &current.dns.listen
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                "TUN",
                &if tun_addrs.is_empty() {
                    "—".to_owned()
                } else {
                    tun_addrs.join(", ")
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                ui.t("上游", "Upstreams"),
                &if dns_conf_err {
                    unavailable.clone()
                } else if current.dns.upstreams.is_empty() {
                    "—".to_owned()
                } else {
                    current.dns.upstreams.join("\n")
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                "Fallback",
                &if dns_conf_err {
                    unavailable.clone()
                } else if current.dns.fallbacks.is_empty() {
                    "—".to_owned()
                } else {
                    current.dns.fallbacks.join("\n")
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                ui.t("分流策略", "Nameserver policies"),
                &if dns_conf_err {
                    unavailable.clone()
                } else {
                    policy_count.to_string()
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                ui.t("已处理", "Handled"),
                &if current.dns.statistics_available {
                    current.dns.handled_packets.to_string()
                } else {
                    unavailable.clone()
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            false,
            detail_row(
                None,
                ui.t("缓存命中", "Cache hits"),
                &if current.dns.statistics_available {
                    current.dns.cache_hits.to_string()
                } else {
                    unavailable.clone()
                },
                None,
                false,
                false,
            ),
        ),
        traffic_row(
            !has_recent,
            detail_row(
                None,
                ui.t("缓存回源", "Cache misses"),
                &if current.dns.statistics_available {
                    current.dns.cache_misses.to_string()
                } else {
                    unavailable.clone()
                },
                None,
                false,
                false,
            ),
        ),
    ];

    if has_recent {
        dns_rows.push(
            view()
                .px(px(spacing::MD))
                .pt(px(8.0))
                .child(hint_text(ui.tr("最近查询", "Recent queries"), false))
                .into_element(),
        );
        let q_len = current.dns.recent_queries.len();
        for (idx, q) in current.dns.recent_queries.iter().enumerate() {
            dns_rows.push(traffic_row(
                idx + 1 >= q_len,
                detail_row(
                    None,
                    &q.name,
                    &format!("{} · {}", q.record_type, q.count),
                    None,
                    false,
                    false,
                ),
            ));
        }
    }

    let c_flush = ui.client.clone();
    let msg_flush = ui.tr("DNS 缓存已清空", "DNS cache flushed");
    let u_fake = ui.clone();
    let busy_dns = ui.client.pending() > 0;

    let dns_actions = action_row(vec![
        action_button(ActionProps {
            label: ui.tr("清理 DNS 缓存", "Flush DNS cache"),
            kind: ActionKind::Secondary,
            disabled: busy_dns,
            on_press: Rc::new(move || {
                let c = c_flush.clone();
                let m = msg_flush.clone();
                let c_s = c.clone();
                c_s.spawn_task(async move {
                    let _ = c.run_raw("dns.flush", json!({}), Some(m)).await;
                });
            }),
            ..Default::default()
        }),
        action_button(ActionProps {
            label: ui.tr("清理 Fake-IP…", "Flush Fake-IP cache…"),
            kind: ActionKind::Secondary,
            disabled: busy_dns,
            on_press: Rc::new(move || {
                let u_c = u_fake.clone();
                confirm_action(
                    u_fake.clone(),
                    u_fake.tr("清理 Fake-IP 缓存？", "Flush Fake-IP cache?"),
                    ConfirmationOptions {
                        action_label: u_fake.tr("清理 Fake-IP", "Flush Fake-IP"),
                        cancel_label: None,
                        description: Some(u_fake.tr(
                            "清理后现有 Fake-IP 映射将失效，活动连接可能需要重新解析域名。",
                            "Existing Fake-IP mappings will be cleared; active connections may re-resolve domains.",
                        )),
                        destructive: false,
                    },
                    move || {
                        let c = u_c.client.clone();
                        let m = u_c.tr("Fake-IP 缓存已清空", "Fake-IP cache flushed");
                        let c_s = c.clone();
                        c_s.spawn_task(async move {
                            let _ = c.run_raw("dns.fakeIpFlush", json!({}), Some(m)).await;
                        });
                    },
                );
            }),
            ..Default::default()
        }),
    ]);

    let mem_avail = current.controller_diagnostics.memory_available == Some(true);
    let mem_limit_avail = current.controller_diagnostics.memory_limit_available == Some(true);
    let scope_val = if !mem_avail {
        unavailable.clone()
    } else if current.controller_diagnostics.memory_scope.as_deref() == Some("processResident") {
        ui.tr(
            "VPN 进程驻留内存（含宿主运行时）",
            "VPN process resident memory, including its host runtime",
        )
    } else {
        ui.tr("内核运行时堆内存", "Engine runtime heap")
    };
    let limit_val = if !mem_avail {
        unavailable.clone()
    } else if mem_limit_avail {
        bytes_u64(current.controller_diagnostics.memory_limit_bytes)
    } else {
        ui.tr("未提供", "Not provided")
    };
    let eng_name = engine_display_name(current.active_engine.as_deref());

    let dns_meta = if dns_conf_err {
        unavailable.clone()
    } else {
        current.dns.model.clone()
    };
    let ctrl_meta = current
        .controller_addr
        .clone()
        .unwrap_or_else(|| ui.tr("未启动", "Not started"));

    view()
        .gap(px(spacing::SECTION))
        .child(
            view()
                .gap(px(spacing::SM))
                .child(section_header("DNS", Some(&dns_meta), None))
                .child(list_surface(None, dns_rows))
                .child(dns_actions),
        )
        .child(
            view()
                .gap(px(spacing::SM))
                .child(section_header(
                    ui.tr("控制器", "Controller"),
                    Some(&ctrl_meta),
                    None,
                ))
                .child(list_surface(
                    None,
                    vec![
                        traffic_row(
                            false,
                            detail_row(
                                None,
                                ui.t("内存使用", "Memory in use"),
                                &if mem_avail {
                                    bytes_u64(current.controller_diagnostics.memory_in_use_bytes)
                                } else {
                                    unavailable
                                },
                                None,
                                false,
                                false,
                            ),
                        ),
                        traffic_row(
                            false,
                            detail_row(
                                None,
                                ui.t("内存统计范围", "Memory scope"),
                                &scope_val,
                                None,
                                false,
                                false,
                            ),
                        ),
                        traffic_row(
                            false,
                            detail_row(
                                None,
                                ui.t("内存上限", "Memory limit"),
                                &limit_val,
                                None,
                                false,
                                false,
                            ),
                        ),
                        traffic_row(
                            true,
                            detail_row(
                                None,
                                ui.t("当前内核", "Active engine"),
                                if eng_name.is_empty() {
                                    "—"
                                } else {
                                    &eng_name
                                },
                                None,
                                false,
                                false,
                            ),
                        ),
                    ],
                )),
        )
        .into_element()
}

pub fn traffic_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();

    let ui_dyn = ui;
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let u = ui_dyn.clone();
            let l = layout.get();
            let Some(current) = u.client.state() else {
                return view().into_element();
            };
            let detail = u.client.domains().traffic().unwrap_or_default();
            let connections = &detail.connection_summary;
            let len = current.traffic_history.len();
            let history = &current.traffic_history[len.saturating_sub(24)..];
            let peak_down = history
                .iter()
                .map(|p| p.download_speed)
                .fold(0.0f64, f64::max);
            let peak_up = history
                .iter()
                .map(|p| p.upload_speed)
                .fold(0.0f64, f64::max);
            let peak = peak_down.max(peak_up).max(1.0);
            let vpn_state = connection_state(
                &current.vpn_lifecycle,
                current.vpn_running,
                current.network_protected,
                u.client.vpn_operation().map(Into::into),
            );
            let unavailable = u.tr(
                "当前内核未提供统计",
                "Statistics unavailable from this engine",
            );
            let session_total = current
                .traffic
                .upload_bytes
                .saturating_add(current.traffic.download_bytes);

            let badge_tone = match vpn_state {
                ConnectionState::Protected => StatusTone::Success,
                ConnectionState::Failed => StatusTone::Danger,
                ConnectionState::Connecting
                | ConnectionState::Stopping
                | ConnectionState::Unprotected => StatusTone::Warning,
                ConnectionState::Idle => StatusTone::Neutral,
            };
            let badge_lbl = match vpn_state {
                ConnectionState::Protected => u.tr("已连接", "Connected"),
                ConnectionState::Connecting => u.tr("正在连接", "Connecting"),
                ConnectionState::Stopping => u.tr("正在断开", "Disconnecting"),
                ConnectionState::Failed => u.tr("连接失败", "Connection failed"),
                ConnectionState::Unprotected => u.tr("保护未确认", "Protection unconfirmed"),
                ConnectionState::Idle => u.tr("未连接", "Disconnected"),
            };

            let connected_ok = vpn_state == ConnectionState::Protected;
            let s_grid = speed_grid(
                SpeedCell {
                    label: u.tr("下载", "Download"),
                    value: if connected_ok {
                        format!("{}/s", bytes(current.traffic.download_speed))
                    } else {
                        "—".to_owned()
                    },
                    total: bytes_u64(current.traffic.download_bytes),
                    upload: false,
                },
                SpeedCell {
                    label: u.tr("上传", "Upload"),
                    value: if connected_ok {
                        format!("{}/s", bytes(current.traffic.upload_speed))
                    } else {
                        "—".to_owned()
                    },
                    total: bytes_u64(current.traffic.upload_bytes),
                    upload: true,
                },
            );

            let mut bars = view()
                .test_id("traffic-chart")
                .h(px(108.0))
                .px(px(6.0))
                .pt(px(8.0))
                .border_b_1()
                .border_color(Palette::LINE)
                .flex_row()
                .items_end()
                .gap(px(3.0));
            for pt in history {
                let dh = if pt.download_speed > 0.0 {
                    ((pt.download_speed / peak) * 100.0).max(2.0) as f32
                } else {
                    0.0
                };
                let uh = if pt.upload_speed > 0.0 {
                    ((pt.upload_speed / peak) * 100.0).max(2.0) as f32
                } else {
                    0.0
                };
                bars = bars.child(
                    view()
                        .flex_1()
                        .h_full()
                        .flex_row()
                        .gap(px(1.0))
                        .items_end()
                        .child(
                            view()
                                .flex_1()
                                .rounded_t(px(2.0))
                                .h(px(dh))
                                .bg(Palette::CHART_DOWNLOAD),
                        )
                        .child(
                            view()
                                .flex_1()
                                .rounded_t(px(2.0))
                                .h(px(uh))
                                .bg(Palette::CHART_UPLOAD),
                        ),
                );
            }

            let mut chart_children = vec![
                bars.into_element(),
                view()
                    .flex_row()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(spacing::MD))
                    .child(legend_item(
                        Palette::CHART_DOWNLOAD,
                        format!(
                            "{} {}/s",
                            u.t("下载 峰值", "Download peak"),
                            bytes(peak_down)
                        ),
                    ))
                    .child(legend_item(
                        Palette::CHART_UPLOAD,
                        format!("{} {}/s", u.t("上传 峰值", "Upload peak"), bytes(peak_up)),
                    ))
                    .into_element(),
            ];
            if history.is_empty() {
                chart_children.push(hint_text(
                    u.tr("暂无流量数据", "No traffic data yet"),
                    false,
                ));
            }
            let chart_card = list_surface(
                None,
                vec![
                    view()
                        .p(px(spacing::MD))
                        .gap(px(spacing::SM))
                        .children(chart_children)
                        .into_element(),
                ],
            );

            let left_col = view()
                .min_w_0()
                .gap(px(spacing::SECTION))
                .child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(
                            u.tr("本次会话", "This session"),
                            Some(&format!(
                                "{} {}",
                                u.t("已用", "Used"),
                                bytes_u64(session_total)
                            )),
                            None,
                        ))
                        .child(s_grid),
                )
                .child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(u.tr("速率", "Speed"), None, None))
                        .child(chart_card),
                );
            let left_col = if l.overview {
                left_col.flex_1()
            } else {
                left_col
            };

            let conn_avail = detail.connection_summary_available != Some(false);
            let conn_meta = if conn_avail {
                format!("{} {}", connections.count, u.t("个活跃", "active"))
            } else {
                unavailable.clone()
            };
            let conn_sub = if conn_avail {
                format!(
                    "{} {} · {} {}",
                    u.t("总下载", "Downloaded"),
                    bytes_u64(connections.download_bytes),
                    u.t("总上传", "Uploaded"),
                    bytes_u64(connections.upload_bytes),
                )
            } else {
                unavailable.clone()
            };
            let u_conn = u.clone();
            let mut diag_rows = vec![list_row(ListRowProps {
                test_id: Some("traffic-connections".to_owned()),
                icon: Some(IconName::ListFilter),
                title: u.tr("连接", "Connections"),
                subtitle: Some(conn_sub),
                disclosure: true,
                divider: !l.overview,
                on_press: Some(Box::new(move || u_conn.navigate(Page::Connections, None))),
                ..Default::default()
            })];
            if !l.overview {
                let u_dns = u.clone();
                let dns_sub = if current.dns.statistics_available {
                    format!(
                        "{} {} / {}",
                        u.t("缓存命中", "Cache hits"),
                        current.dns.cache_hits,
                        current.dns.cache_hits + current.dns.cache_misses
                    )
                } else {
                    unavailable
                };
                diag_rows.push(list_row(ListRowProps {
                    test_id: Some("traffic-dns".to_owned()),
                    icon: Some(IconName::Globe),
                    title: u.tr("DNS 与控制器诊断", "DNS and controller diagnostics"),
                    subtitle: Some(dns_sub),
                    disclosure: true,
                    on_press: Some(Box::new(move || u_dns.navigate(Page::DnsDiagnostics, None))),
                    ..Default::default()
                }));
            }

            let mut right_col = view().min_w_0().gap(px(spacing::SECTION));
            if l.overview {
                right_col = right_col.flex_1().child(dns_sections_view(&u));
            }
            right_col = right_col.child(
                view()
                    .gap(px(spacing::SM))
                    .child(section_header(
                        u.tr("连接与诊断", "Connections and diagnostics"),
                        Some(&conn_meta),
                        None,
                    ))
                    .child(list_surface(None, diag_rows)),
            );

            let mut cols_wrap = view()
                .gap(px(if l.overview { l.gap } else { spacing::SECTION }))
                .child(left_col)
                .child(right_col);
            if l.overview {
                cols_wrap = cols_wrap.flex_row().items_start();
            }

            view()
                .p(px(l.inset))
                .gap(px(spacing::SECTION))
                .child(view().flex_row().child(badge(
                    None,
                    badge_lbl,
                    Some(badge_tone),
                    false,
                    false,
                )))
                .child(cols_wrap)
                .into_element()
        }))
        .into_element()
}

pub fn dns_diagnostics_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            view()
                .p(px(l.inset))
                .child(dns_sections_view(&ui))
                .into_element()
        }))
        .into_element()
}
