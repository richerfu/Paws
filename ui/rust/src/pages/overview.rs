use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nsh_base::button;
use nsh_base::plot::{Curve, Scale, area, grid, line, plot};
use nsh_core::element::{RowAccessor, Rows};
use nsh_core::prelude::*;
use serde_json::json;

use crate::connection_state::{ConnectionState, connection_state};
use crate::locale::{bytes, bytes_u64};
use crate::model::{DomainInput, DomainName, TrafficPoint};
use crate::proxy_groups::primary_selected_group;
use crate::ui::context::{
    AppContext, ConfirmationOptions, Page, confirm_action, use_app, use_domain_interests,
    use_layout,
};
use crate::ui::controls::{
    ActionKind, ActionProps, SegmentWidth, TabOption, action_button, action_row, segmented_tabs,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, ListRowProps, ReactiveSpeedCell, apply_finish, badge, detail_row, empty_state,
    focus_ring, grouped_inset_surface, hint_text, icon_tile, list_row, list_surface,
    section_header, section_header_reactive, soft_icon_badge, speed_grid_reactive,
};
use crate::ui::tokens::{
    Palette, StatusTone, color_with_alpha, control_row, font_note, font_sm, font_xl, font_xs,
    pointer, radius, radius_card, radius_lg, spacing, status_colors,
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
            let op = u_eff.client.vpn_operation().map(Into::into);
            let (connected_at, vpn_state) = u_eff.client.with_status(|st| {
                st.map(|s| {
                    (
                        s.vpn_connected_at,
                        Some(connection_state(
                            &s.vpn_lifecycle,
                            s.vpn_running,
                            s.network_protected,
                            op,
                        )),
                    )
                })
                .unwrap_or((None, None))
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
                    u_check
                        .current_route
                        .with_untracked(|r| r.name == Page::Dashboard)
                        && u_check.client.with_status_untracked(|st| {
                            st.is_some_and(|s| {
                                s.vpn_connected_at.is_some()
                                    && connection_state(
                                        &s.vpn_lifecycle,
                                        s.vpn_running,
                                        s.network_protected,
                                        u_check.client.vpn_operation().map(Into::into),
                                    ) == ConnectionState::Protected
                            })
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

    // Rebuild outer dashboard scaffold only when breakpoint/inset/locale/theme changes.
    let dash_structure = computed({
        let ui_s = ui.clone();
        move || {
            let l = layout.get();
            let stacked_speed = window().width.0 < 340.0 || font_scale() > 1.35;
            (
                l.overview,
                l.inset.to_bits(),
                l.gap.to_bits(),
                l.connection.to_bits(),
                ui_s.chinese.get(),
                stacked_speed,
                dark(),
            )
        }
    });

    let ui_page = ui;
    scroll()
        .test_id("dashboard-scroll")
        .flex_1()
        .child(dynamic(move || {
            let (overview, inset_bits, gap_bits, conn_bits, _zh, stacked_speed, _is_dark) =
                dash_structure.get();
            let inset = f32::from_bits(inset_bits);
            let gap = f32::from_bits(gap_bits);
            let conn_w = f32::from_bits(conn_bits);

            untracked(|| {
                let u = ui_page.clone();

                // Fine-grained VPN connection state memo (tracks ONLY Status + vpn_operation).
                let vpn_state_memo = computed({
                    let u_vs = u.clone();
                    move || {
                        let op = u_vs.client.vpn_operation().map(Into::into);
                        u_vs.client
                            .with_status(|st| {
                                st.map(|s| {
                                    connection_state(
                                        &s.vpn_lifecycle,
                                        s.vpn_running,
                                        s.network_protected,
                                        op,
                                    )
                                })
                            })
                            .unwrap_or(ConnectionState::Idle)
                    }
                });

                // 1Hz uptime text leaf — updates ONLY this single text node every second.
                let profile_summary_el = {
                    let u_ps = u.clone();
                    text(move || {
                        let profile_name = u_ps
                            .client
                            .with_summary(|s| s.and_then(|x| x.active_profile_name.clone()))
                            .unwrap_or_else(|| {
                                u_ps.tr("连接前请选择配置", "Choose a profile before connecting")
                            });
                        let vs = vpn_state_memo.get();
                        if vs == ConnectionState::Protected
                            && let Some(cat) = u_ps
                                .client
                                .with_status(|s| s.and_then(|x| x.vpn_connected_at))
                        {
                            let elapsed = now_sig.get().saturating_sub(cat);
                            format!("{profile_name} · {}", format_connection_duration(elapsed))
                        } else {
                            profile_name
                        }
                    })
                    .test_id("home-profile-summary")
                    .number_of_lines(1)
                    .min_w_0()
                    .text_size(px(font_note()))
                    .line_height(px(18.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED)
                };

                // Status indicator + title + engine badge — tracks ONLY Status/unconfirmed, NEVER Traffic or now_sig.
                let status_dot_el = {
                    let u_dot = u.clone();
                    dynamic(move || {
                        let vs = vpn_state_memo.get();
                        let unconfirmed = u_dot.client.vpn_unconfirmed().is_some();
                        let dot_color = if vs == ConnectionState::Protected {
                            Palette::SUCCESS
                        } else if vs == ConnectionState::Failed {
                            Palette::DANGER
                        } else if matches!(
                            vs,
                            ConnectionState::Connecting
                                | ConnectionState::Stopping
                                | ConnectionState::Unprotected
                        ) || unconfirmed
                        {
                            Palette::WARNING
                        } else {
                            Palette::FAINT
                        };
                        view()
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(radius::FULL))
                            .bg(if vs == ConnectionState::Protected {
                                Palette::success_fill()
                            } else {
                                AdaptiveColor::TRANSPARENT
                            })
                            .items_center()
                            .justify_center()
                            .child(
                                view()
                                    .w(px(10.0))
                                    .h(px(10.0))
                                    .rounded(px(radius::FULL))
                                    .bg(dot_color),
                            )
                            .into_element()
                    })
                };

                let status_label_el = {
                    let u_lbl = u.clone();
                    dynamic(move || {
                        let vs = vpn_state_memo.get();
                        let unconfirmed = u_lbl.client.vpn_unconfirmed().is_some();
                        let status_label = if unconfirmed {
                            u_lbl.tr("操作待确认", "Operation unconfirmed")
                        } else {
                            match vs {
                                ConnectionState::Connecting => u_lbl.tr("正在连接", "Connecting"),
                                ConnectionState::Stopping => u_lbl.tr("正在断开", "Disconnecting"),
                                ConnectionState::Failed => {
                                    u_lbl.tr("连接失败", "Connection failed")
                                }
                                ConnectionState::Protected => u_lbl.tr("已连接", "Connected"),
                                ConnectionState::Unprotected => {
                                    u_lbl.tr("保护未确认", "Protection unconfirmed")
                                }
                                ConnectionState::Idle => u_lbl.tr("未连接", "Disconnected"),
                            }
                        };
                        text(status_label)
                            .test_id("vpn-status")
                            .text_size(px(font_xl()))
                            .line_height(px(26.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if vs == ConnectionState::Failed {
                                Palette::DANGER
                            } else {
                                Palette::TEXT
                            })
                            .into_element()
                    })
                };

                let engine_badge_memo = computed({
                    let u_eng = u.clone();
                    move || {
                        if vpn_state_memo.get() == ConnectionState::Protected {
                            u_eng.client.with_status(|st| {
                                engine_display_name(st.and_then(|s| s.active_engine.as_deref()))
                            })
                        } else {
                            String::new()
                        }
                    }
                });
                let engine_badge_el = when(
                    move || !engine_badge_memo.with(String::is_empty),
                    move || {
                        badge(
                            Some("home-engine-badge"),
                            engine_badge_memo.get(),
                            Some(StatusTone::Brand),
                            false,
                            false,
                        )
                    },
                );

                let conn_row = view()
                    .test_id("connection-row")
                    .flex_row()
                    .items_center()
                    .gap(px(spacing::MD))
                    .min_w_0()
                    .child(status_dot_el)
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(status_label_el)
                            .child(profile_summary_el),
                    )
                    .child(engine_badge_el);

                // Persistent mode segmented tabs — only rebuilds if pending busy flag toggles.
                let mode_busy = computed({
                    let c = u.client.clone();
                    move || c.pending() > 0
                });
                let mode_tabs = {
                    let u_tabs = u.clone();
                    dynamic(move || {
                        let busy = mode_busy.get();
                        let u_sel = u_tabs.clone();
                        let u_mode = u_tabs.clone();
                        segmented_tabs(
                            vec![
                                TabOption::simple("rule", u_tabs.tr("规则", "Rule")),
                                TabOption::simple("global", u_tabs.tr("全局", "Global")),
                                TabOption::simple("direct", u_tabs.tr("直连", "Direct")),
                            ],
                            move || {
                                u_sel
                                    .client
                                    .with_config(|c| c.map(|x| x.mode.clone()).unwrap_or_default())
                            },
                            move |m| {
                                let cur = u_mode.client.with_config_untracked(|c| {
                                    c.map(|x| x.mode.clone()).unwrap_or_default()
                                });
                                if m != cur {
                                    if m != "rule" && u_mode.client.with_config_untracked(|c| c.is_some_and(|c| c.vpn_options.bypass_easy_tier)) {
                                        u_mode.client.push_notice(u_mode.tr(
                                            "组网需要规则模式。请先在「配置覆写 → 组网」停用服务。",
                                            "Mesh needs rule mode. Disable the services in Overrides → Mesh first.",
                                        ));
                                        return;
                                    }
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
                                        let _ = c
                                            .run_raw("mode.set", json!({ "mode": m }), Some(msg))
                                            .await;
                                    });
                                }
                            },
                            Some("mode"),
                            busy,
                            SegmentWidth::Full,
                            false,
                        )
                    })
                };

                // Only a change to the actual action should replace its native spinner.
                let cta_state = computed({
                    let c = u.client.clone();
                    move || {
                        let state = vpn_state_memo.get();
                        let unconfirmed = c.vpn_unconfirmed().is_some();
                        let running = c.with_status(|st| st.is_some_and(|s| s.vpn_running));
                        let has_profile =
                            c.with_config(|cfg| cfg.is_some_and(|x| x.active_profile.is_some()));
                        let unavailable = unconfirmed || (!running && c.pending() > 0);
                        (state, running, has_profile, unconfirmed, unavailable)
                    }
                });
                let cta_el = {
                    let u_cta = u.clone();
                    dynamic(move || {
                        let (vs, vpn_running, has_profile, unconfirmed, unavailable) =
                            cta_state.get();
                        let mut cta_col = view().gap(px(spacing::SM));
                        if has_profile {
                            let c_tog = u_cta.client.clone();
                            let (label, stop, loading) = match vs {
                                ConnectionState::Connecting => {
                                    (u_cta.tr("正在连接", "Connecting"), false, true)
                                }
                                ConnectionState::Stopping => {
                                    (u_cta.tr("正在断开", "Disconnecting"), true, true)
                                }
                                _ if vpn_running => (u_cta.tr("停止", "Stop"), true, false),
                                _ => (u_cta.tr("连接", "Connect"), false, false),
                            };
                            let cmd = if stop { "vpn.stop" } else { "vpn.start" };
                            cta_col = cta_col.child(action_button(ActionProps {
                                id: Some("home-connection-action".to_owned()),
                                label,
                                icon: Some(if stop {
                                    IconName::Stop
                                } else {
                                    IconName::Power
                                }),
                                kind: if stop {
                                    ActionKind::Stop
                                } else {
                                    ActionKind::Primary
                                },
                                fill: true,
                                loading,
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
                            let u_add = u_cta.clone();
                            cta_col = cta_col.child(action_button(ActionProps {
                                id: Some("home-add-profile".to_owned()),
                                label: u_cta.tr("添加订阅…", "Add subscription…"),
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

                        if vs == ConnectionState::Failed {
                            let u_diag = u_cta.clone();
                            cta_col = cta_col.child(action_button(ActionProps {
                                label: u_cta.tr("打开诊断", "Open diagnostics"),
                                kind: ActionKind::Secondary,
                                fill: true,
                                on_press: Rc::new(move || u_diag.navigate(Page::Diagnostics, None)),
                                ..Default::default()
                            }));
                        }

                        if vs == ConnectionState::Unprotected && !unconfirmed {
                            let u_chk = u_cta.clone();
                            cta_col = cta_col.child(action_button(ActionProps {
                                label: u_cta.tr("确认状态", "Check status"),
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

                        cta_col.into_element()
                    })
                };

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
                    .child(cta_el);
                status_card = apply_finish(status_card, FinishKind::Card);

                // Protection error banner — tracks ONLY Status.network_protect_error.
                let protect_err_memo = computed({
                    let u_pe = u.clone();
                    move || {
                        u_pe.client.with_status(|st| {
                            st.and_then(|s| s.network_protect_error.clone())
                                .map(|err| if err.contains("VPN extension did not reach a terminal state") {
                                    u_pe.tr("系统 VPN 启动超时，请检查 VPN 授权和设备支持情况。","System VPN startup timed out. Check permission and device support.")
                                } else {err})
                                .filter(|e| !e.is_empty())
                                .unwrap_or_default()
                        })
                    }
                });
                let protect_err_el = when(
                    move || !protect_err_memo.with(String::is_empty),
                    move || {
                        dynamic(move || {
                            page_error(Some("home-protection-error"), protect_err_memo.get(), true)
                        })
                        .into_element()
                    },
                );

                // Node & Exit IP section — tracks ONLY Config, Summary, Status (NEVER Traffic or now_sig).
                let node_sec = {
                    let u_node = u.clone();
                    dynamic(move || {
                        let mode = u_node
                            .client
                            .with_config(|c| c.map(|x| x.mode.clone()).unwrap_or_default());
                        let (node_name, node_sub, node_delay_ms) =
                            u_node.client.with_summary(|h| {
                                let Some(home) = h else {
                                    return (
                                        u_node.tr("未选择", "Not selected"),
                                        u_node.tr("规则模式", "Rule mode"),
                                        None,
                                    );
                                };
                                let delay = if mode == "direct" {
                                    None
                                } else if mode == "global" {
                                    home.global_selected_delay_ms.filter(|&d| d > 0)
                                } else {
                                    home.primary_selected_delay_ms.filter(|&d| d > 0)
                                };
                                let name = if mode == "direct" {
                                    u_node.tr("直连", "Direct")
                                } else if mode == "global" {
                                    home.global_selected_node
                                        .clone()
                                        .unwrap_or_else(|| u_node.tr("未选择", "Not selected"))
                                } else {
                                    home.primary_selected_node
                                        .clone()
                                        .or_else(|| home.latest_rule_node.clone())
                                        .unwrap_or_else(|| u_node.tr("未选择", "Not selected"))
                                };
                                let sub = if mode == "direct" {
                                    u_node.tr("直连模式", "Direct mode")
                                } else if mode == "global" {
                                    u_node.tr("全局模式", "Global mode")
                                } else if let Some(ref exp) = home.primary_selected_group
                                    && !exp.is_empty()
                                {
                                    exp.clone()
                                } else {
                                    primary_selected_group(&home.groups)
                                        .map(|g| g.name.clone())
                                        .unwrap_or_else(|| u_node.tr("规则模式", "Rule mode"))
                                };
                                (name, sub, delay)
                            });

                        let exit_val = u_node.client.with_status(|st| {
                            let Some(s) = st else {
                                return u_node.tr("连接后显示", "Shown when connected");
                            };
                            if !s.vpn_running {
                                u_node.tr("连接后显示", "Shown when connected")
                            } else if !s.exit_location.ip.is_empty() {
                                let mut parts = vec![s.exit_location.ip.clone()];
                                let flag = country_code_flag(&s.exit_location.country_code);
                                if !flag.is_empty() {
                                    parts.push(flag);
                                }
                                if !s.exit_location.country.is_empty() {
                                    parts.push(s.exit_location.country.clone());
                                }
                                parts.join(" · ")
                            } else if s.exit_location.error.is_some() {
                                u_node.tr("获取失败", "Lookup failed")
                            } else {
                                u_node.tr("正在获取…", "Fetching…")
                            }
                        });

                        let desktop = is_desktop();
                        let u_nav_prox = u_node.clone();
                        let mut node_row = nsh_base::button()
                            .focus_visible(focus_ring)
                            .test_id("all-proxies")
                            .accessibility_label(u_node.tr("代理节点", "Proxy nodes"))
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
                        node_row =
                            node_row.child(icon(IconName::ChevronRight, 16.0, Palette::FAINT));

                        let exit_row = list_row(ListRowProps {
                            icon: Some(IconName::Globe),
                            title: u_node.tr("出口 IP", "Exit IP"),
                            value: Some(exit_val),
                            ..Default::default()
                        });

                        view()
                            .gap(px(spacing::SM))
                            .child(section_header(u_node.tr("节点", "Node"), None, None))
                            .child(list_surface(None, vec![node_row.into_element(), exit_row]))
                            .into_element()
                    })
                };

                // Persistent Speed grid — updates ONLY leaf text nodes on 1Hz Traffic ticks.
                let traffic_loaded_memo = computed({
                    let c = u.client.clone();
                    move || c.domains().has(&[DomainName::Traffic])
                });
                let show_rate_memo = computed(move || {
                    vpn_state_memo.get() == ConnectionState::Protected && traffic_loaded_memo.get()
                });
                let traffic_retry_el = when(
                    {
                        let c = u.client.clone();
                        move || !c.domain_error(&[DomainName::Traffic]).is_empty()
                    },
                    {
                        let u_retry = u.clone();
                        move || {
                            let u_r = u_retry.clone();
                            action_button(ActionProps {
                                id: Some("home-traffic-retry".to_owned()),
                                label: u_retry.tr("重试", "Retry"),
                                icon: Some(IconName::RefreshCw),
                                kind: ActionKind::Ghost,
                                small: true,
                                on_press: Rc::new(move || {
                                    u_r.client.domains().retry_domains(&[DomainName::Traffic]);
                                }),
                                ..Default::default()
                            })
                        }
                    },
                );
                let rate_header = section_header_reactive(
                    u.tr("速率", "Speed"),
                    {
                        let u_meta = u.clone();
                        move || {
                            if vpn_state_memo.get() != ConnectionState::Protected {
                                return String::new();
                            }
                            let session_total = u_meta.client.with_traffic(|t| {
                                t.map_or(0, |d| {
                                    d.traffic
                                        .upload_bytes
                                        .saturating_add(d.traffic.download_bytes)
                                })
                            });
                            format!(
                                "{} {}",
                                u_meta.t("本次", "Session"),
                                bytes_u64(session_total)
                            )
                        }
                    },
                    Some(traffic_retry_el.into_element()),
                );
                let down_cell = ReactiveSpeedCell {
                    label: u.tr("下载", "Download"),
                    rate: {
                        let c = u.client.clone();
                        Rc::new(move || {
                            if show_rate_memo.get() {
                                c.with_traffic(|t| {
                                    format!(
                                        "{}/s",
                                        bytes(t.map_or(0.0, |d| d.traffic.download_speed))
                                    )
                                })
                            } else {
                                "—".to_owned()
                            }
                        })
                    },
                    total: {
                        let c = u.client.clone();
                        Rc::new(move || {
                            if show_rate_memo.get() {
                                c.with_traffic(|t| {
                                    bytes_u64(t.map_or(0, |d| d.traffic.download_bytes))
                                })
                            } else {
                                String::new()
                            }
                        })
                    },
                    upload: false,
                };
                let up_cell = ReactiveSpeedCell {
                    label: u.tr("上传", "Upload"),
                    rate: {
                        let c = u.client.clone();
                        Rc::new(move || {
                            if show_rate_memo.get() {
                                c.with_traffic(|t| {
                                    format!(
                                        "{}/s",
                                        bytes(t.map_or(0.0, |d| d.traffic.upload_speed))
                                    )
                                })
                            } else {
                                "—".to_owned()
                            }
                        })
                    },
                    total: {
                        let c = u.client.clone();
                        Rc::new(move || {
                            if show_rate_memo.get() {
                                c.with_traffic(|t| {
                                    bytes_u64(t.map_or(0, |d| d.traffic.upload_bytes))
                                })
                            } else {
                                String::new()
                            }
                        })
                    },
                    upload: true,
                };
                let rate_sec = view()
                    .gap(px(spacing::SM))
                    .child(rate_header)
                    .child(speed_grid_reactive(down_cell, up_cell, stacked_speed));

                let mut left_panel = view()
                    .test_id("dashboard-status-panel")
                    .min_w_0()
                    .gap(px(spacing::SECTION))
                    .child(status_card)
                    .child(protect_err_el)
                    .child(node_sec)
                    .child(rate_sec);
                if overview {
                    left_panel = left_panel.w(px(conn_w));
                } else {
                    left_panel = left_panel.w_full();
                }

                // Policy groups section — tracks ONLY Summary (completely isolated from Traffic & now_sig).
                let groups_header = section_header_reactive(
                    u.tr("策略组", "Policy groups"),
                    {
                        let u_gm = u.clone();
                        move || {
                            u_gm.client.with_summary(|h| {
                                let Some(home) = h else {
                                    return String::new();
                                };
                                if home.groups.is_empty() {
                                    return String::new();
                                }
                                format!(
                                    "{} {} · {} {}",
                                    home.group_count,
                                    u_gm.t("组", "groups"),
                                    home.global_node_count,
                                    u_gm.t("节点", "nodes")
                                )
                            })
                        }
                    },
                    None,
                );
                let has_groups_memo = computed({
                    let c = u.client.clone();
                    move || c.with_summary(|h| h.is_some_and(|x| !x.groups.is_empty()))
                });
                let groups_body = {
                    let u_g = u.clone();
                    dynamic(move || {
                        if !has_groups_memo.get() {
                            let active = u_g
                                .client
                                .with_config(|c| c.is_some_and(|x| x.active_profile.is_some()));
                            let (title, hint) = if active {
                                (
                                    u_g.tr("暂无策略组", "No policy groups"),
                                    u_g.t(
                                        "当前订阅没有可选择的策略组",
                                        "The current subscription has no selectable groups.",
                                    ),
                                )
                            } else {
                                (
                                    u_g.tr("尚未选择订阅", "No subscription selected"),
                                    u_g.t(
                                        "添加并启用订阅后即可选择节点",
                                        "Add and activate a subscription to select nodes.",
                                    ),
                                )
                            };
                            list_surface(
                                None,
                                vec![empty_state(IconName::Rss, title, Some(hint), None)],
                            )
                        } else {
                            summary_policy_groups()
                        }
                    })
                };

                let mut right_panel = view()
                    .test_id("dashboard-groups-panel")
                    .min_w_0()
                    .gap(px(spacing::SECTION))
                    .child(
                        view()
                            .gap(px(spacing::SM))
                            .child(groups_header)
                            .child(groups_body),
                    );
                if overview {
                    right_panel = right_panel.flex_1();
                }

                let mut workspace = view()
                    .px(px(inset))
                    .pt(px(inset))
                    .pb(px(inset))
                    .gap(px(if overview { gap } else { spacing::SECTION }))
                    .child(left_panel)
                    .child(right_panel);
                if overview {
                    workspace = workspace.flex_row().items_start();
                }
                if is_desktop() {
                    workspace = workspace.test_id("desktop-dashboard-workspace");
                }
                workspace.into_element()
            })
        }))
        .into_element()
}

fn legend_item_reactive(color: AdaptiveColor, label: impl Fn() -> String + 'static) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            view()
                .w(px(8.0))
                .h(px(8.0))
                .rounded(px(radius::FULL))
                .bg(color),
        )
        .child(
            text(label)
                .text_size(px(font_xs()))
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

fn dns_sections_view(
    ui: &AppContext,
    controller_diagnostics: crate::model::ControllerDiagnostics,
) -> AnyElement {
    let Some(cfg) = ui.client.config() else {
        return view().into_element();
    };
    let Some(st) = ui.client.status() else {
        return view().into_element();
    };
    let dns = ui.client.domains().dns().map(|d| d.dns).unwrap_or_default();
    let unavailable = ui.tr(
        "当前内核未提供统计",
        "Statistics unavailable from this engine",
    );
    let hijacking = dns.hijacking.unwrap_or(cfg.vpn_options.dns_hijacking);
    let tun_addrs = dns
        .tun_addresses
        .as_ref()
        .unwrap_or(&cfg.vpn_options.addresses);
    let policy_count = dns.nameserver_policy.as_ref().map(|m| m.len()).unwrap_or(0);
    let dns_conf_err = dns
        .configuration_error
        .as_deref()
        .is_some_and(|s| !s.is_empty());

    let has_recent = dns.statistics_available && !dns.recent_queries.is_empty();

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
                } else if dns.listen.is_empty() {
                    "—"
                } else {
                    &dns.listen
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
                } else if dns.upstreams.is_empty() {
                    "—".to_owned()
                } else {
                    dns.upstreams.join("\n")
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
                } else if dns.fallbacks.is_empty() {
                    "—".to_owned()
                } else {
                    dns.fallbacks.join("\n")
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
                &if dns.statistics_available {
                    dns.handled_packets.to_string()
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
                &if dns.statistics_available {
                    dns.cache_hits.to_string()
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
                &if dns.statistics_available {
                    dns.cache_misses.to_string()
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
        let q_len = dns.recent_queries.len();
        for (idx, q) in dns.recent_queries.iter().enumerate() {
            dns_rows.push(traffic_row(
                idx + 1 >= q_len,
                detail_row(
                    None,
                    &q.name,
                    format!("{} · {}", q.record_type, q.count),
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

    let mem_avail = controller_diagnostics.memory_available == Some(true);
    let mem_limit_avail = controller_diagnostics.memory_limit_available == Some(true);
    let scope_val = if !mem_avail {
        unavailable.clone()
    } else if controller_diagnostics.memory_scope.as_deref() == Some("processResident") {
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
        bytes_u64(controller_diagnostics.memory_limit_bytes)
    } else {
        ui.tr("未提供", "Not provided")
    };
    let eng_name = engine_display_name(st.active_engine.as_deref());

    let dns_meta = if dns_conf_err {
        unavailable.clone()
    } else {
        dns.model.clone()
    };
    let ctrl_meta = st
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
                                    bytes_u64(controller_diagnostics.memory_in_use_bytes)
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

fn history_to_plot_rows(history: &[TrafficPoint]) -> Rows {
    if history.is_empty() {
        return Rows::from_columns(
            2,
            [
                (SharedString::from("down"), vec![0.0, 0.0]),
                (SharedString::from("up"), vec![0.0, 0.0]),
            ],
        );
    }
    let mut down = Vec::with_capacity(history.len().max(2));
    let mut up = Vec::with_capacity(history.len().max(2));
    for pt in history {
        down.push(pt.download_speed.max(0.0));
        up.push(pt.upload_speed.max(0.0));
    }
    if down.len() == 1 {
        down.push(down[0]);
        up.push(up[0]);
    }
    Rows::from_columns(
        down.len(),
        [
            (SharedString::from("down"), down),
            (SharedString::from("up"), up),
        ],
    )
}

fn throughput_plot_scale(peak: f64) -> Option<Scale> {
    let upper = (peak * 1.18).max(1024.0);
    Some(Scale::Linear {
        domain: Some([0.0, upper]),
        reverse: false,
    })
}

fn split_metric_rate(text_val: &str) -> (String, Option<String>) {
    if let Some(pos) = text_val.rfind(' ') {
        (text_val[..pos].to_owned(), Some(text_val[pos..].to_owned()))
    } else {
        (text_val.to_owned(), None)
    }
}

fn throughput_metric_tile_reactive(
    label: String,
    rate_fn: impl Fn() -> String + 'static,
    total_fn: impl Fn() -> String + 'static,
    peak_fn: impl Fn() -> String + 'static,
    upload: bool,
) -> AnyElement {
    let parts = computed(move || {
        let v = rate_fn();
        let (num, unit) = split_metric_rate(&v);
        (num, unit.map(|u| u.trim().to_owned()).unwrap_or_default())
    });
    let arrow = if upload {
        IconName::ArrowUp
    } else {
        IconName::ArrowDown
    };
    let accent = if upload {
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
                .text_size(px(if pointer() { 19.0 } else { 21.0 }))
                .line_height(px(if pointer() { 24.0 } else { 26.0 }))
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

    view()
        .flex_1()
        .min_w_0()
        .p(px(12.0))
        .gap(px(4.0))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::INSET)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(icon(arrow, 13.5, accent))
                .child(
                    text(label)
                        .number_of_lines(1)
                        .text_size(px(font_xs()))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Palette::MUTED),
                ),
        )
        .child(rate_row)
        .child(
            view()
                .gap(px(2.0))
                .child(
                    text(total_fn)
                        .number_of_lines(1)
                        .text_size(px(font_xs()))
                        .line_height(px(15.0))
                        .tabular_nums()
                        .text_color(Palette::MUTED),
                )
                .child(
                    text(peak_fn)
                        .number_of_lines(1)
                        .text_size(px(font_xs()))
                        .line_height(px(15.0))
                        .tabular_nums()
                        .text_color(Palette::MUTED),
                ),
        )
        .into_element()
}

fn traffic_nav_row_reactive(
    test_id_str: &str,
    badge: AnyElement,
    title: String,
    subtitle: impl Fn() -> String + 'static,
    trailing: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let min_h = if pointer() { 48.0 } else { 58.0 };
    button()
        .test_id(test_id_str)
        .accessibility_label(title.clone())
        .w_full()
        .min_w_0()
        .min_h(px(min_h))
        .px(px(14.0))
        .py(px(if pointer() { 8.0 } else { 10.0 }))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .hover(|s| s.bg(Palette::hover()))
        .active(|s| s.bg(Palette::SOFT))
        .focus_visible(focus_ring)
        .on_press(on_press)
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(badge)
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            text(title)
                                .number_of_lines(1)
                                .text_size(px(font_sm()))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Palette::TEXT),
                        )
                        .child(
                            text(subtitle)
                                .number_of_lines(1)
                                .text_size(px(font_xs()))
                                .line_height(px(16.0))
                                .tabular_nums()
                                .text_color(Palette::MUTED),
                        ),
                ),
        )
        .child(
            view()
                .flex_shrink(1.0)
                .min_w_0()
                .max_w(percentage(0.46))
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    text(trailing)
                        .flex_shrink(1.0)
                        .min_w_0()
                        .number_of_lines(1)
                        .text_size(px(font_xs()))
                        .line_height(px(17.0))
                        .tabular_nums()
                        .text_color(Palette::MUTED),
                )
                .child(view().flex_shrink_0().child(icon(
                    IconName::ChevronRight,
                    15.0,
                    Palette::FAINT,
                ))),
        )
        .into_element()
}

pub fn traffic_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();

    let traffic_structure = computed({
        let ui_s = ui.clone();
        move || {
            let l = layout.get();
            let stacked_tiles = window().width.0 < 340.0 || font_scale() > 1.35;
            (
                l.overview,
                l.inset.to_bits(),
                l.gap.to_bits(),
                ui_s.chinese.get(),
                stacked_tiles,
                dark(),
            )
        }
    });
    let ui_hist = ui.clone();
    let history_memo = computed(move || {
        ui_hist.client.with_traffic(|detail| {
            let Some(detail) = detail else {
                return Vec::new();
            };
            let len = detail.traffic_history.len();
            detail.traffic_history[len.saturating_sub(32)..].to_vec()
        })
    });
    let peaks_memo = computed(move || {
        history_memo.with(|h| {
            let down = h.iter().map(|p| p.download_speed).fold(0.0f64, f64::max);
            let up = h.iter().map(|p| p.upload_speed).fold(0.0f64, f64::max);
            (down, up, h.is_empty())
        })
    });
    let ctrl_diag_memo = computed({
        let c = ui.client.clone();
        move || {
            c.with_traffic(|t| {
                t.map(|d| d.controller_diagnostics.clone())
                    .unwrap_or_default()
            })
        }
    });
    let conn_summary_memo = computed({
        let c = ui.client.clone();
        move || {
            c.with_traffic(|t| {
                t.map(|d| {
                    (
                        d.connection_summary_available != Some(false),
                        d.connection_summary.count,
                        d.connection_summary.download_bytes,
                        d.connection_summary.upload_bytes,
                    )
                })
                .unwrap_or((true, 0, 0, 0))
            })
        }
    });

    let ui_page = ui;
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let (overview, inset_bits, gap_bits, zh, stacked_tiles, _is_dark) =
                traffic_structure.get();
            let inset = f32::from_bits(inset_bits);
            let gap = f32::from_bits(gap_bits);

            untracked(|| {
                let u = ui_page.clone();
                let unavailable = u.tr(
                    "当前内核未提供统计",
                    "Statistics unavailable from this engine",
                );

                let vpn_state_memo = computed({
                    let u_vs = u.clone();
                    move || {
                        let op = u_vs.client.vpn_operation().map(Into::into);
                        u_vs.client
                            .with_status(|st| {
                                st.map(|s| {
                                    connection_state(
                                        &s.vpn_lifecycle,
                                        s.vpn_running,
                                        s.network_protected,
                                        op,
                                    )
                                })
                            })
                            .unwrap_or(ConnectionState::Idle)
                    }
                });

                // Status badge & dot — tracks ONLY Status + vpn_operation (never Traffic).
                let status_left = {
                    let u_st = u.clone();
                    dynamic(move || {
                        let vpn_state = vpn_state_memo.get();
                        let connected_ok = vpn_state == ConnectionState::Protected;
                        let dot_color = match vpn_state {
                            ConnectionState::Protected => Palette::SUCCESS,
                            ConnectionState::Failed => Palette::DANGER,
                            ConnectionState::Connecting
                            | ConnectionState::Stopping
                            | ConnectionState::Unprotected => Palette::WARNING,
                            ConnectionState::Idle => Palette::FAINT,
                        };
                        let status_lbl = match vpn_state {
                            ConnectionState::Protected => u_st.tr("已连接", "Connected"),
                            ConnectionState::Connecting => u_st.tr("正在连接", "Connecting"),
                            ConnectionState::Stopping => u_st.tr("正在断开", "Disconnecting"),
                            ConnectionState::Failed => u_st.tr("连接失败", "Connection failed"),
                            ConnectionState::Unprotected => {
                                u_st.tr("保护未确认", "Protection unconfirmed")
                            }
                            ConnectionState::Idle => u_st.tr("未连接", "Disconnected"),
                        };
                        let active_engine_badge = if connected_ok {
                            u_st.client.with_status(|st| {
                                engine_display_name(st.and_then(|s| s.active_engine.as_deref()))
                            })
                        } else {
                            String::new()
                        };

                        let mut row = view()
                            .flex_1()
                            .min_w_0()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(if connected_ok {
                                        Palette::success_fill()
                                    } else {
                                        AdaptiveColor::TRANSPARENT
                                    })
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        view().w(px(8.0)).h(px(8.0)).rounded_full().bg(dot_color),
                                    ),
                            )
                            .child(
                                text(status_lbl)
                                    .number_of_lines(1)
                                    .text_size(px(15.0))
                                    .line_height(px(20.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if vpn_state == ConnectionState::Failed {
                                        Palette::DANGER
                                    } else {
                                        Palette::TEXT
                                    }),
                            );
                        if !active_engine_badge.is_empty() {
                            row = row.child(badge(
                                None,
                                active_engine_badge,
                                Some(StatusTone::Brand),
                                false,
                                false,
                            ));
                        }
                        row.into_element()
                    })
                };

                // Session total leaf text — updates ONLY this text leaf on 1Hz Traffic ticks.
                let session_prefix = if zh { "本次累计" } else { "Session" };
                let session_total_el = {
                    let c = u.client.clone();
                    text(move || {
                        let total = c.with_traffic(|t| {
                            t.map_or(0, |d| {
                                d.traffic
                                    .upload_bytes
                                    .saturating_add(d.traffic.download_bytes)
                            })
                        });
                        format!("{session_prefix} {}", bytes_u64(total))
                    })
                    .number_of_lines(1)
                    .text_size(px(font_xs()))
                    .line_height(px(18.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED)
                };

                let hero_header = view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::SM))
                    .child(status_left)
                    .child(session_total_el);

                let total_prefix = if zh { "累计" } else { "Total" };
                let peak_prefix = if zh { "峰值" } else { "Peak" };
                let down_tile = throughput_metric_tile_reactive(
                    u.tr("下载", "Download"),
                    {
                        let c = u.client.clone();
                        move || {
                            if vpn_state_memo.get() == ConnectionState::Protected {
                                c.with_traffic(|t| {
                                    format!(
                                        "{}/s",
                                        bytes(t.map_or(0.0, |d| d.traffic.download_speed))
                                    )
                                })
                            } else {
                                "—".to_owned()
                            }
                        }
                    },
                    {
                        let c = u.client.clone();
                        move || {
                            c.with_traffic(|t| {
                                format!(
                                    "{total_prefix} ↓ {}",
                                    bytes_u64(t.map_or(0, |d| d.traffic.download_bytes))
                                )
                            })
                        }
                    },
                    move || format!("{peak_prefix} {}/s", bytes(peaks_memo.with(|p| p.0))),
                    false,
                );
                let up_tile = throughput_metric_tile_reactive(
                    u.tr("上传", "Upload"),
                    {
                        let c = u.client.clone();
                        move || {
                            if vpn_state_memo.get() == ConnectionState::Protected {
                                c.with_traffic(|t| {
                                    format!(
                                        "{}/s",
                                        bytes(t.map_or(0.0, |d| d.traffic.upload_speed))
                                    )
                                })
                            } else {
                                "—".to_owned()
                            }
                        }
                    },
                    {
                        let c = u.client.clone();
                        move || {
                            c.with_traffic(|t| {
                                format!(
                                    "{total_prefix} ↑ {}",
                                    bytes_u64(t.map_or(0, |d| d.traffic.upload_bytes))
                                )
                            })
                        }
                    },
                    move || format!("{peak_prefix} {}/s", bytes(peaks_memo.with(|p| p.1))),
                    true,
                );
                let mut tiles_wrap = view()
                    .w_full()
                    .gap(px(10.0))
                    .child(down_tile)
                    .child(up_tile);
                tiles_wrap = if stacked_tiles {
                    tiles_wrap.flex_col()
                } else {
                    tiles_wrap.flex_row()
                };

                // Mount `plot()` persistently once with reactive `.data` and `.y_scale` closures.
                let chart_label = SharedString::from(u.tr(
                    "实时上下行速率趋势图",
                    "Live download and upload throughput chart",
                ));
                let chart_box = view()
                    .test_id("traffic-chart")
                    .w_full()
                    .h(px(if overview { 132.0 } else { 116.0 }))
                    .overflow_hidden()
                    .child(
                        plot()
                            .data(move || history_memo.with(|h| history_to_plot_rows(h)))
                            .y_scale(move || {
                                let (down, up, _) = peaks_memo.get();
                                throughput_plot_scale(down.max(up))
                            })
                            .interactive(is_desktop())
                            .accessibility_label(Some(chart_label))
                            .w_full()
                            .h_full()
                            .child(
                                grid()
                                    .ticks(Some(3))
                                    .stroke_color(Palette::LINE)
                                    .stroke_width(px(1.0)),
                            )
                            .child(
                                area()
                                    .y1(Some(RowAccessor::from("down")))
                                    .curve(Curve::Natural)
                                    .fill_color(color_with_alpha(Palette::CHART_DOWNLOAD, 0.16))
                                    .stroke_none(),
                            )
                            .child(
                                area()
                                    .y1(Some(RowAccessor::from("up")))
                                    .curve(Curve::Natural)
                                    .fill_color(color_with_alpha(Palette::CHART_UPLOAD, 0.12))
                                    .stroke_none(),
                            )
                            .child(
                                line()
                                    .y(Some(RowAccessor::from("down")))
                                    .curve(Curve::Natural)
                                    .stroke_color(Palette::CHART_DOWNLOAD)
                                    .stroke_width(px(1.8)),
                            )
                            .child(
                                line()
                                    .y(Some(RowAccessor::from("up")))
                                    .curve(Curve::Natural)
                                    .stroke_color(Palette::CHART_UPLOAD)
                                    .stroke_width(px(1.5)),
                            ),
                    );

                let down_peak_lbl = if zh { "下载峰值" } else { "Down peak" };
                let up_peak_lbl = if zh { "上传峰值" } else { "Up peak" };
                let waiting_lbl = u.tr("等待实时采样", "Waiting for samples");
                let legend_strip = view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::SM))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(spacing::MD))
                            .child(legend_item_reactive(Palette::CHART_DOWNLOAD, move || {
                                format!("{down_peak_lbl} {}/s", bytes(peaks_memo.with(|p| p.0)))
                            }))
                            .child(legend_item_reactive(Palette::CHART_UPLOAD, move || {
                                format!("{up_peak_lbl} {}/s", bytes(peaks_memo.with(|p| p.1)))
                            })),
                    )
                    .child(when(
                        move || peaks_memo.with(|p| p.2),
                        move || {
                            text(waiting_lbl.clone())
                                .text_size(px(font_xs()))
                                .line_height(px(16.0))
                                .text_color(Palette::MUTED)
                        },
                    ));

                let mut hero_card = view()
                    .w_full()
                    .min_w_0()
                    .p(px(spacing::LG))
                    .gap(px(spacing::MD))
                    .rounded(px(radius_card()))
                    .border_curve(BorderCurve::Continuous)
                    .bg(Palette::PANEL)
                    .border_1()
                    .border_color(Palette::BORDER)
                    .child(hero_header)
                    .child(tiles_wrap)
                    .child(chart_box)
                    .child(legend_strip);
                hero_card = apply_finish(hero_card, FinishKind::Card);

                let left_col = view().min_w_0().gap(px(spacing::SECTION)).child(hero_card);
                let left_col = if overview {
                    left_col.flex_1()
                } else {
                    left_col.w_full()
                };

                let unavail_conn = unavailable.clone();
                let u_conn = u.clone();
                let u_req = u.clone();
                let req_sub = u.tr(
                    "查看最近请求与规则命中",
                    "Inspect recent requests and rule matches",
                );
                let req_trail = u.tr("历史记录", "History");
                let mut diag_rows = vec![
                    traffic_nav_row_reactive(
                        "traffic-connections",
                        soft_icon_badge(IconName::ListFilter, Palette::info_fill(), Palette::INFO),
                        u.tr("连接", "Connections"),
                        move || {
                            let (avail, _, down_b, up_b) = conn_summary_memo.get();
                            if avail {
                                format!("↓ {} · ↑ {}", bytes_u64(down_b), bytes_u64(up_b))
                            } else {
                                unavail_conn.clone()
                            }
                        },
                        move || {
                            let (avail, count, _, _) = conn_summary_memo.get();
                            if avail {
                                if zh {
                                    format!("{count} 个活跃")
                                } else {
                                    format!("{count} active")
                                }
                            } else {
                                "—".to_owned()
                            }
                        },
                        move || u_conn.navigate(Page::Connections, None),
                    ),
                    traffic_nav_row_reactive(
                        "traffic-requests",
                        soft_icon_badge(IconName::History, Palette::violet_fill(), Palette::VIOLET),
                        u.tr("请求历史", "Request history"),
                        move || req_sub.clone(),
                        move || req_trail.clone(),
                        move || u_req.navigate(Page::Requests, None),
                    ),
                ];
                if !overview {
                    let u_dns = u.clone();
                    let u_dns_sub = u.clone();
                    let u_dns_tr = u.clone();
                    let unavail_dns = unavailable.clone();
                    diag_rows.push(traffic_nav_row_reactive(
                        "traffic-dns",
                        soft_icon_badge(IconName::Globe, Palette::success_fill(), Palette::SUCCESS),
                        u.tr("DNS 与控制器诊断", "DNS and controller diagnostics"),
                        move || {
                            let diag = ctrl_diag_memo.get();
                            let mem_avail = diag.memory_available == Some(true);
                            let default_hijack = u_dns_sub
                                .client
                                .with_config(|c| c.is_some_and(|x| x.vpn_options.dns_hijacking));
                            let (dns_model, hijacking) = u_dns_sub.client.with_dns(|d| {
                                d.map(|x| {
                                    (
                                        x.dns.model.trim().to_owned(),
                                        x.dns.hijacking.unwrap_or(default_hijack),
                                    )
                                })
                                .unwrap_or_else(|| (String::new(), default_hijack))
                            });
                            match (!dns_model.is_empty(), mem_avail) {
                                (true, true) => format!(
                                    "{dns_model} · {} {}",
                                    if zh { "内存" } else { "Mem" },
                                    bytes_u64(diag.memory_in_use_bytes)
                                ),
                                (true, false) => dns_model,
                                (false, true) => format!(
                                    "{} {}",
                                    if zh { "运行内存" } else { "Memory" },
                                    bytes_u64(diag.memory_in_use_bytes)
                                ),
                                (false, false) => {
                                    if hijacking {
                                        if zh {
                                            "DNS 劫持已开启".to_owned()
                                        } else {
                                            "DNS hijacking enabled".to_owned()
                                        }
                                    } else {
                                        unavail_dns.clone()
                                    }
                                }
                            }
                        },
                        move || {
                            let default_hijack = u_dns_tr
                                .client
                                .with_config(|c| c.is_some_and(|x| x.vpn_options.dns_hijacking));
                            u_dns_tr.client.with_dns(|d| {
                                if let Some(x) = d
                                    && x.dns.statistics_available
                                {
                                    let total = x.dns.cache_hits + x.dns.cache_misses;
                                    if zh {
                                        format!("命中 {}/{total}", x.dns.cache_hits)
                                    } else {
                                        format!("{}/{total} hits", x.dns.cache_hits)
                                    }
                                } else if d.and_then(|x| x.dns.hijacking).unwrap_or(default_hijack)
                                {
                                    if zh {
                                        "劫持已开".to_owned()
                                    } else {
                                        "Hijack on".to_owned()
                                    }
                                } else if zh {
                                    "查看".to_owned()
                                } else {
                                    "Inspect".to_owned()
                                }
                            })
                        },
                        move || u_dns.navigate(Page::DnsDiagnostics, None),
                    ));
                }

                let divider_inset = if pointer() { 54.0 } else { 58.0 };
                let mut right_col = view().min_w_0().gap(px(spacing::SECTION));
                if overview {
                    let u_wide_dns = u.clone();
                    right_col = right_col.flex_1().child(dynamic(move || {
                        dns_sections_view(&u_wide_dns, ctrl_diag_memo.get())
                    }));
                } else {
                    right_col = right_col.w_full();
                }
                right_col = right_col.child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header_reactive(
                            u.tr("连接与诊断", "Connections and diagnostics"),
                            move || {
                                let (avail, count, _, _) = conn_summary_memo.get();
                                if avail {
                                    if zh {
                                        format!("{count} 个活跃")
                                    } else {
                                        format!("{count} active")
                                    }
                                } else {
                                    String::new()
                                }
                            },
                            None,
                        ))
                        .child(grouped_inset_surface(None, diag_rows, divider_inset)),
                );

                let mut cols_wrap = view()
                    .gap(px(if overview { gap } else { spacing::SECTION }))
                    .child(left_col)
                    .child(right_col);
                if overview {
                    cols_wrap = cols_wrap.flex_row().items_start();
                }

                view()
                    .px(px(inset))
                    .pt(px(inset))
                    .pb(px(spacing::XXL))
                    .child(cols_wrap)
                    .into_element()
            })
        }))
        .into_element()
}

pub fn dns_diagnostics_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let ctrl_diag_memo = computed({
        let c = ui.client.clone();
        move || {
            c.with_traffic(|t| {
                t.map(|d| d.controller_diagnostics.clone())
                    .unwrap_or_default()
            })
        }
    });
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            view()
                .p(px(l.inset))
                .child(dns_sections_view(&ui, ctrl_diag_memo.get()))
                .into_element()
        }))
        .into_element()
}
