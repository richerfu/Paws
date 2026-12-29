use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use serde_json::json;

use crate::locale::includes;
use crate::model::{DomainInput, DomainInterest, DomainName, Proxy, ProxyGroup};
use crate::proxy_groups::{
    GroupSelectionMode, group_members, group_selection_mode, is_manual_selector, selectable_group,
    selected_member,
};
use crate::ui::context::{
    AppContext, Page, copy_text, use_app, use_domain_interests, use_layout, use_lifetime,
    use_view_state,
};
use crate::ui::controls::{
    ActionKind, ActionProps, action_button, action_row, radio_mark, search_field,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, apply_finish, chevron, empty_state, hint_text, icon_tile, list_surface,
    section_header, spinner_view,
};
use crate::ui::tokens::{
    Palette, StatusTone, control_box, control_row, font_note, font_sm, radius_card, radius_md,
    spacing, status_colors,
};

struct ProxiesViewState {
    query: Signal<String>,
    active: Signal<String>,
}

fn pending_group_selection<'a>(
    requests: &'a [(String, serde_json::Value)],
    group: &str,
) -> Option<&'a (String, serde_json::Value)> {
    requests.iter().find(|(cmd, payload)| {
        (cmd == "proxies.select" || cmd == "proxies.unfix")
            && payload.get("group").and_then(|v| v.as_str()) == Some(group)
    })
}

fn optimistic_selected(
    server_selected: Option<&str>,
    pending: Option<&(String, serde_json::Value)>,
) -> Option<String> {
    if let Some((cmd, payload)) = pending
        && cmd == "proxies.select"
        && let Some(name) = payload.get("name").and_then(|v| v.as_str())
    {
        return Some(name.to_owned());
    }
    server_selected.filter(|s| !s.is_empty()).map(str::to_owned)
}

fn optimistic_fixed(
    group: &ProxyGroup,
    pending: Option<&(String, serde_json::Value)>,
) -> Option<String> {
    match pending {
        None => group.fixed.clone(),
        Some((cmd, _)) if cmd == "proxies.unfix" => Some(String::new()),
        Some((cmd, payload)) if cmd == "proxies.select" && !is_manual_selector(group) => payload
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .or_else(|| group.fixed.clone()),
        _ => group.fixed.clone(),
    }
}

fn effective_group_proxy(
    group: &ProxyGroup,
    pending: Option<&(String, serde_json::Value)>,
) -> ProxyGroup {
    let fixed = optimistic_fixed(group, pending);
    let mut copy = group.clone();
    copy.fixed = fixed;
    copy
}

fn is_selection_target(
    pending: Option<&(String, serde_json::Value)>,
    group: &ProxyGroup,
    proxy_name: &str,
) -> bool {
    let Some((cmd, payload)) = pending else {
        return false;
    };
    if cmd == "proxies.unfix" {
        group.fixed.as_deref() == Some(proxy_name)
    } else {
        payload.get("name").and_then(|v| v.as_str()) == Some(proxy_name)
    }
}

fn compare_proxy_groups(a: &ProxyGroup, b: &ProxyGroup, mode: &str) -> std::cmp::Ordering {
    let ag = a.name.eq_ignore_ascii_case("GLOBAL");
    let bg = b.name.eq_ignore_ascii_case("GLOBAL");
    if ag != bg {
        return if mode == "global" {
            if ag {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            }
        } else if ag {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Less
        };
    }
    std::cmp::Ordering::Equal
}

fn group_icon(group: &ProxyGroup) -> IconName {
    let upper = group.name.to_ascii_uppercase();
    if upper == "GLOBAL" {
        return IconName::Network;
    }
    if upper.contains("REJECT")
        || upper.contains("ADBLOCK")
        || group.name.contains("广告")
        || group.name.contains("拦截")
    {
        return IconName::ShieldCheck;
    }
    if group_selection_mode(group) == GroupSelectionMode::Automatic {
        return IconName::Zap;
    }
    IconName::Layers
}

fn group_mode_label(group: &ProxyGroup, ui: &AppContext) -> String {
    match group_selection_mode(group) {
        GroupSelectionMode::Automatic => ui.tr("自动选择", "Automatic"),
        GroupSelectionMode::Pinned => ui.tr("已固定", "Pinned"),
        GroupSelectionMode::Manual => ui.tr("手动选择", "Manual"),
        GroupSelectionMode::Policy => ui.tr("自动策略", "Policy"),
    }
}

fn is_timeout(proxy: &Proxy) -> bool {
    proxy.delay_ms == Some(0)
}

fn latency_tone(proxy: &Proxy) -> StatusTone {
    if is_timeout(proxy) {
        StatusTone::Danger
    } else {
        match proxy.delay_ms {
            None => StatusTone::Neutral,
            Some(d) if d < 150 => StatusTone::Success,
            Some(d) if d < 400 => StatusTone::Warning,
            Some(_) => StatusTone::Danger,
        }
    }
}

fn selection_mark(selected: bool, selectable: bool, nested_group: bool, busy: bool) -> AnyElement {
    let show_spinner = signal(false);
    let timer_holder: Rc<std::cell::RefCell<Option<Spawned<()>>>> =
        Rc::new(std::cell::RefCell::new(None));
    {
        let th = timer_holder.clone();
        effect(move || {
            if let Some(prev) = th.borrow_mut().take() {
                prev.cancel();
            }
            if !busy {
                show_spinner.set(false);
                return;
            }
            let h = set_timeout(Duration::from_millis(180), move || {
                show_spinner.set(true);
            });
            *th.borrow_mut() = Some(h);
        });
    }
    cleanup(move || {
        if let Some(prev) = timer_holder.borrow_mut().take() {
            prev.cancel();
        }
    });

    let icon_sz = if is_desktop() { 15.0 } else { 17.0 };
    view()
        .w(px(control_box()))
        .h(px(control_box()))
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(dynamic(move || {
            if show_spinner.get() {
                spinner_view(icon_sz, Palette::ACCENT)
            } else if selectable && !nested_group {
                radio_mark(selected)
            } else {
                icon(
                    if nested_group {
                        IconName::Layers
                    } else {
                        IconName::Network
                    },
                    icon_sz,
                    if selected {
                        Palette::ACCENT
                    } else {
                        Palette::MUTED
                    },
                )
            }
        }))
        .into_element()
}

pub fn summary_policy_groups() -> AnyElement {
    let ui = use_app();
    let _alive = use_lifetime();
    let expanded = signal(String::new());

    use_domain_interests(move || {
        let key = expanded.get();
        if key.is_empty() {
            Vec::new()
        } else {
            vec![DomainInterest {
                domain: DomainName::Proxies,
                group_key: Some(key),
            }]
        }
    });

    let ui_dyn = ui;
    dynamic(move || {
        let u = ui_dyn.clone();
        let Some(mode) = u.client.with_config(|c| c.map(|x| x.mode.clone())) else {
            return view().into_element();
        };
        let Some(summary) = u.client.domains().summary() else {
            return view().into_element();
        };
        let mut all_groups = summary.groups;
        all_groups.sort_by(|a, b| compare_proxy_groups(a, b, &mode));

        let group_names: HashSet<String> = all_groups.iter().map(|g| g.name.clone()).collect();
        let pending_reqs = u.client.pending_requests();
        let selecting_any =
            u.client.is_pending("proxies.select") || u.client.is_pending("proxies.unfix");
        let cur_exp = expanded.get();

        let total_groups = all_groups.len();
        let mut rows_els = Vec::new();

        for (idx, group) in all_groups.iter().enumerate() {
            let is_open = cur_exp == group.name;
            let g_interest = DomainInterest {
                domain: DomainName::Proxies,
                group_key: Some(group.name.clone()),
            };
            let roster = if is_open {
                u.client
                    .domains()
                    .proxies_group(&group.name)
                    .and_then(|d| d.proxy_groups.into_iter().find(|r| r.name == group.name))
            } else {
                None
            };
            let members: Vec<&Proxy> = roster
                .as_ref()
                .map(|r| group_members(&all_groups, r))
                .unwrap_or_default();

            let pending_g = pending_group_selection(&pending_reqs, &group.name);
            let roster_sel = roster.as_ref().and_then(selected_member);
            let has_mem = roster_sel.is_some_and(|n| members.iter().any(|p| p.name == n));
            let server_sel = if has_mem {
                roster_sel
            } else {
                group
                    .effective_selected_node
                    .as_deref()
                    .or(group.selected.as_deref())
            };
            let g_selected = optimistic_selected(server_sel, pending_g);
            let eff_state = effective_group_proxy(group, pending_g);

            let display_name = if group.name.eq_ignore_ascii_case("GLOBAL") {
                u.tr("全局节点", "Global nodes")
            } else {
                group.name.clone()
            };
            let count_num = group.member_count.unwrap_or(members.len());
            let g_name_click = group.name.clone();

            let mut hdr_row = view()
                .role(AccessibilityRole::Button)
                .test_id(&format!("summary-group-{}", group.name))
                .label(group.name.clone())
                .min_h(px(52.0))
                .px(px(14.0))
                .py(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(spacing::MD))
                .bg(if is_open {
                    Palette::INSET
                } else {
                    AdaptiveColor::new(hsla(0.0, 0.0, 0.0, 0.0), hsla(0.0, 0.0, 0.0, 0.0))
                })
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT))
                .on_press(move || {
                    expanded.set(if is_open {
                        String::new()
                    } else {
                        g_name_click.clone()
                    });
                })
                .child(icon_tile(group_icon(group), is_open, None))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.0))
                        .child(
                            text(display_name)
                                .number_of_lines(1)
                                .text_size(px(font_sm()))
                                .line_height(px(20.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Palette::TEXT),
                        )
                        .child(
                            text(format!(
                                "{} · {}",
                                group_mode_label(&eff_state, &u),
                                g_selected
                                    .as_deref()
                                    .unwrap_or_else(|| u.t("未选择节点", "No node selected"))
                            ))
                            .number_of_lines(1)
                            .text_size(px(font_note()))
                            .line_height(px(18.0))
                            .text_color(Palette::MUTED),
                        ),
                )
                .child(
                    text(count_num.to_string())
                        .text_size(px(font_note()))
                        .line_height(px(18.0))
                        .tabular_nums()
                        .text_color(Palette::MUTED),
                )
                .child(chevron(is_open, 16.0));
            if is_open || idx + 1 < total_groups {
                hdr_row = hdr_row.border_b_1().border_color(Palette::LINE);
            }

            let mut g_col = view().w_full().child(hdr_row);

            if is_open {
                let interests = [g_interest.clone()];
                if !u.client.domains().has_interests(&interests) {
                    let err_msg = u.client.domains().error_for(&interests);
                    let mut load_box = view().min_h(px(48.0)).p(px(14.0)).gap(px(spacing::SM));
                    if idx + 1 < total_groups {
                        load_box = load_box.border_b_1().border_color(Palette::LINE);
                    }
                    if err_msg.is_empty() {
                        load_box = load_box.child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(spacing::SM))
                                .child(spinner_view(16.0, Palette::MUTED))
                                .child(hint_text(
                                    u.tr("正在读取分组节点…", "Loading group members…"),
                                    false,
                                )),
                        );
                    } else {
                        let u_r = u.clone();
                        let intr_r = g_interest.clone();
                        load_box = load_box
                            .child(page_error(
                                Some(&format!("group-error-{}", group.name)),
                                err_msg,
                                true,
                            ))
                            .child(action_button(ActionProps {
                                label: u.tr("重试", "Retry"),
                                kind: ActionKind::Secondary,
                                small: true,
                                on_press: Rc::new(move || {
                                    u_r.client
                                        .domains()
                                        .retry(Some(std::slice::from_ref(&intr_r)));
                                }),
                                ..Default::default()
                            }));
                    }
                    g_col = g_col.child(load_box);
                } else {
                    let cfg_and_g = [DomainInput::from(DomainName::Config), g_interest];
                    let domains_fresh = u.client.domains().fresh(&cfg_and_g);
                    let domains_has = u.client.domains().has_interests(&cfg_and_g);
                    let domains_err = u.client.domains().error_for(&cfg_and_g);
                    let row_disabled = !selectable_group(group)
                        || !domains_has
                        || !domains_err.is_empty()
                        || (!domains_fresh && !selecting_any);

                    let m_len = members.len();
                    for (m_idx, proxy) in members.into_iter().enumerate() {
                        let active = g_selected.as_deref() == Some(proxy.name.as_str());
                        let nested = group_names.contains(&proxy.name);
                        let pinned = optimistic_fixed(group, pending_g).as_deref()
                            == Some(proxy.name.as_str());
                        let busy_target = is_selection_target(pending_g, group, &proxy.name);

                        let u_sel = u.clone();
                        let g_name = group.name.clone();
                        let p_name = proxy.name.clone();
                        let selectable = selectable_group(group);
                        let can_tap = !row_disabled && pending_g.is_none();

                        let sub_str = format!(
                            "{}{}",
                            if nested {
                                u.tr("策略分组", "Policy group")
                            } else {
                                proxy.proxy_type.to_ascii_uppercase()
                            },
                            if pinned {
                                u.tr(" · 已固定", " · Pinned")
                            } else if active {
                                u.tr(" · 当前", " · Current")
                            } else {
                                String::new()
                            }
                        );
                        let delay_lbl = if is_timeout(proxy) {
                            u.tr("超时", "Timeout")
                        } else if let Some(ms) = proxy.delay_ms {
                            format!("{ms} ms")
                        } else {
                            "—".to_owned()
                        };
                        let delay_col = if proxy.delay_ms.is_none() && !is_timeout(proxy) {
                            Palette::FAINT
                        } else {
                            status_colors(latency_tone(proxy)).text
                        };

                        let mut mem_row = view()
                            .role(AccessibilityRole::Button)
                            .test_id(&format!("summary-select-proxy-{}", proxy.name))
                            .label(if pinned {
                                u.tr("恢复自动选择", "Use automatic selection")
                            } else {
                                proxy.name.clone()
                            })
                            .disabled(!can_tap)
                            .min_h(px(50.0))
                            .pl(px(spacing::XL))
                            .pr(px(14.0))
                            .py(px(9.0))
                            .flex_row()
                            .items_center()
                            .gap(px(spacing::MD))
                            .bg(if active {
                                Palette::accent_fill()
                            } else {
                                Palette::PANEL
                            })
                            .on_press(move || {
                                if !selectable || !domains_fresh || !can_tap {
                                    return;
                                }
                                let c = u_sel.client.clone();
                                let c_s = u_sel.client.clone();
                                let gn = g_name.clone();
                                let pn = p_name.clone();
                                c_s.spawn_task(async move {
                                    let _ = if pinned {
                                        c.run("proxies.unfix", json!({ "group": gn })).await
                                    } else {
                                        c.run("proxies.select", json!({ "group": gn, "name": pn }))
                                            .await
                                    };
                                });
                            })
                            .child(selection_mark(active, selectable, nested, busy_target))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        text(proxy.name.clone())
                                            .number_of_lines(1)
                                            .text_size(px(font_sm()))
                                            .line_height(px(20.0))
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(Palette::TEXT),
                                    )
                                    .child(
                                        text(sub_str)
                                            .number_of_lines(1)
                                            .text_size(px(font_note()))
                                            .line_height(px(18.0))
                                            .text_color(Palette::MUTED),
                                    ),
                            )
                            .child(
                                text(delay_lbl)
                                    .text_size(px(font_note()))
                                    .line_height(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .tabular_nums()
                                    .text_color(delay_col),
                            );
                        if !row_disabled && !active {
                            mem_row = mem_row.hover(|s| s.bg(Palette::hover()));
                        }
                        if m_idx + 1 < m_len || idx + 1 < total_groups {
                            mem_row = mem_row.border_b_1().border_color(Palette::LINE);
                        }
                        g_col = g_col.child(mem_row);
                    }
                }
            }
            rows_els.push(g_col.into_element());
        }

        list_surface(Some("summary-groups-list"), rows_els)
    })
    .into_element()
}

fn proxy_members_list(ui: AppContext, group_name: String, query: Signal<String>) -> AnyElement {
    let _alive = use_lifetime();
    let ui_dyn = ui;
    let desktop = is_desktop();

    let header_el = if desktop {
        Some(
            view()
                .min_h(px(30.0))
                .px(px(spacing::MD))
                .border_b_1()
                .border_color(Palette::LINE)
                .bg(Palette::SOFT)
                .flex_row()
                .items_center()
                .gap(px(spacing::MD))
                .child(
                    text(ui_dyn.tr("节点", "Node"))
                        .flex_1()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::MUTED),
                )
                .child(
                    text(ui_dyn.tr("协议", "Protocol"))
                        .w(px(96.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::MUTED),
                )
                .child(
                    view().w(px(88.0)).items_end().child(
                        text(ui_dyn.tr("延迟", "Latency"))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Palette::MUTED),
                    ),
                )
                .into_element(),
        )
    } else {
        None
    };

    let ui_rows = ui_dyn.clone();
    let gname_rows = group_name.clone();
    let rows_memo = computed(move || {
        let q = query.get();
        ui_rows.client.with_proxies(|domain| {
            let Some(domain) = domain else {
                return (None, Vec::<Proxy>::new(), HashSet::<String>::new());
            };
            let all_names: HashSet<String> =
                domain.proxy_groups.iter().map(|g| g.name.clone()).collect();
            let Some(group) = domain
                .proxy_groups
                .iter()
                .find(|g| g.name == gname_rows)
                .cloned()
            else {
                return (None, Vec::new(), all_names);
            };
            let members: Vec<Proxy> = group_members(&domain.proxy_groups, &group)
                .into_iter()
                .filter(|p| {
                    let d_str = p.delay_ms.map(|d| d.to_string()).unwrap_or_default();
                    let sel_tag = if p.selected {
                        "selected 当前 已选"
                    } else {
                        ""
                    };
                    includes(
                        &q,
                        &[
                            Some(&group.name),
                            Some(&p.name),
                            Some(&p.proxy_type),
                            Some(&d_str),
                            Some(sel_tag),
                        ],
                    )
                })
                .cloned()
                .collect();
            (Some(group), members, all_names)
        })
    });

    let group_state_memo = computed({
        let c = ui_dyn.client.clone();
        let gn = group_name.clone();
        move || {
            let pending_reqs = c.pending_requests();
            let pending_g = pending_group_selection(&pending_reqs, &gn).cloned();
            let domains_has = c.domains().has(&[DomainName::Config, DomainName::Proxies]);
            let domains_err = !c
                .domain_error(&[DomainName::Config, DomainName::Proxies])
                .is_empty();
            let domains_fresh = c
                .domains()
                .fresh_domains(&[DomainName::Config, DomainName::Proxies]);
            let selecting_any = c.is_pending("proxies.select") || c.is_pending("proxies.unfix");
            (
                pending_g,
                domains_has,
                domains_err,
                domains_fresh,
                selecting_any,
            )
        }
    });

    let valid_selected = computed(move || {
        rows_memo.with(|(g, m, _)| {
            let group = g.as_ref()?;
            selected_member(group)
                .filter(|s| m.iter().any(|p| p.name == *s))
                .map(str::to_owned)
        })
    });

    let ui_list = ui_dyn.clone();
    let gname_keys = group_name;
    let mut vl = list(
        move || rows_memo.with(|(_, m, _)| m.len()),
        move |pos| {
            let uc = ui_list.clone();
            // Row-level memos short-circuit unchanged member rows via PartialEq.
            let cell_memo = computed(move || {
                rows_memo.with(|(g, m, names)| {
                    let group = g.as_ref()?;
                    let proxy = m.get(pos.index())?;
                    Some((
                        group.name.clone(),
                        group.group_type.clone(),
                        group.selected.clone(),
                        group.fixed.clone(),
                        proxy.clone(),
                        names.contains(&proxy.name),
                    ))
                })
            });
            dynamic(move || {
                let Some((g_name, g_type, g_selected_raw, g_fixed_raw, proxy, nested)) =
                    cell_memo.get()
                else {
                    return view().into_element();
                };
                let server_sel = valid_selected.get();
                let (pending_g, domains_has, domains_err, domains_fresh, selecting_any) =
                    group_state_memo.get();
                let group = ProxyGroup {
                    name: g_name,
                    group_type: g_type,
                    selected: g_selected_raw,
                    fixed: g_fixed_raw,
                    proxies: Vec::new(),
                    member_count: None,
                    effective_selected_node: None,
                };
                let g_sel = optimistic_selected(server_sel.as_deref(), pending_g.as_ref());
                let active = g_sel.as_deref() == Some(proxy.name.as_str());
                let pinned = optimistic_fixed(&group, pending_g.as_ref()).as_deref()
                    == Some(proxy.name.as_str());
                let busy_target = is_selection_target(pending_g.as_ref(), &group, &proxy.name);

                let selectable = selectable_group(&group);
                let disabled = !selectable
                    || !domains_has
                    || domains_err
                    || (!domains_fresh && !selecting_any);

                let delay_str = if is_timeout(&proxy) {
                    uc.tr("超时", "Timeout")
                } else if let Some(ms) = proxy.delay_ms {
                    format!("{ms} ms")
                } else {
                    uc.tr("未测试", "Not tested")
                };
                let delay_col = if proxy.delay_ms.is_none() && !is_timeout(&proxy) {
                    Palette::FAINT
                } else {
                    status_colors(latency_tone(&proxy)).text
                };

                let u_tap = uc.clone();
                let gn = group.name.clone();
                let pn = proxy.name.clone();
                let can_tap = !disabled && pending_g.is_none();

                let mut row_btn = view()
                    .role(AccessibilityRole::Button)
                    .test_id(&format!("select-proxy-{}", proxy.name))
                    .label(if pinned {
                        uc.tr("恢复自动选择", "Use automatic selection")
                    } else {
                        proxy.name.clone()
                    })
                    .disabled(!can_tap)
                    .h(px(48.0))
                    .px(px(spacing::MD))
                    .border_b_1()
                    .border_color(Palette::LINE)
                    .bg(if active {
                        Palette::accent_fill()
                    } else {
                        Palette::PANEL
                    })
                    .flex_row()
                    .items_center()
                    .gap(px(spacing::MD))
                    .on_press(move || {
                        if !can_tap {
                            return;
                        }
                        let c = u_tap.client.clone();
                        let c_s = u_tap.client.clone();
                        let g = gn.clone();
                        let p = pn.clone();
                        c_s.spawn_task(async move {
                            let _ = if pinned {
                                c.run("proxies.unfix", json!({ "group": g })).await
                            } else {
                                c.run("proxies.select", json!({ "group": g, "name": p }))
                                    .await
                            };
                        });
                    })
                    .child(selection_mark(active, selectable, nested, busy_target));

                let mut name_col = view().flex_1().min_w_0().gap(px(2.0)).child(
                    text(proxy.name.clone())
                        .number_of_lines(1)
                        .text_size(px(font_sm()))
                        .line_height(px(20.0))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(Palette::TEXT),
                );
                let proto_txt = if nested {
                    uc.tr("策略分组", "Policy group")
                } else {
                    proxy.proxy_type.to_ascii_uppercase()
                };
                if !desktop {
                    name_col = name_col.child(
                        text(format!(
                            "{proto_txt}{}",
                            if pinned {
                                uc.tr(" · 已固定", " · Pinned")
                            } else if active {
                                uc.tr(" · 当前", " · Current")
                            } else {
                                String::new()
                            }
                        ))
                        .number_of_lines(1)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(Palette::MUTED),
                    );
                }
                row_btn = row_btn.child(name_col);

                if desktop {
                    row_btn = row_btn.child(
                        text(format!(
                            "{proto_txt}{}",
                            if pinned {
                                uc.tr(" · 固定", " · Pin")
                            } else {
                                String::new()
                            }
                        ))
                        .w(px(96.0))
                        .number_of_lines(1)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(Palette::MUTED),
                    );
                }

                let mut right_meta = view().items_end().gap(px(2.0));
                if desktop {
                    right_meta = right_meta.w(px(88.0));
                }
                right_meta = right_meta.child(
                    text(delay_str)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .tabular_nums()
                        .text_color(delay_col),
                );
                if !is_manual_selector(&group) {
                    right_meta = right_meta.child(
                        text(if pinned {
                            uc.tr("恢复自动", "Restore auto")
                        } else if !selectable {
                            uc.tr("自动", "Auto")
                        } else {
                            String::new()
                        })
                        .h(px(14.0))
                        .text_size(px(11.0))
                        .line_height(px(14.0))
                        .text_color(Palette::MUTED),
                    );
                }
                row_btn = row_btn.child(right_meta);

                if !disabled && !active {
                    row_btn = row_btn.hover(|s| s.bg(Palette::hover()));
                }
                row_btn.into_element()
            })
        },
    )
    .test_id("proxy-groups-list")
    .keys(move || {
        rows_memo.with(|(_, m, _)| {
            m.iter()
                .map(|p| format!("member:{}:{}", gname_keys, p.name))
                .collect::<Vec<_>>()
        })
    })
    .estimated_item_size(px(48.0))
    .content_padding_bottom(px(4.0))
    .flex_1()
    .min_h_0()
    .border_1()
    .border_color(Palette::BORDER)
    .rounded(px(radius_card()))
    .border_curve(BorderCurve::Continuous)
    .bg(Palette::PANEL)
    .overflow_hidden();

    vl = apply_finish(vl, FinishKind::Card);
    if let Some(h) = header_el {
        vl = vl.header(h);
    }
    let u_empty = ui_dyn;
    vl = vl.empty(empty_state(
        IconName::Layers,
        u_empty.tr("暂无代理节点", "No proxy nodes"),
        Some(u_empty.t(
            "添加并启用订阅后即可选择节点",
            "Add and activate a subscription to select nodes",
        )),
        None,
    ));
    vl.into_element()
}

fn proxies_view(group_key_arg: Option<String>) -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let saved = use_view_state(&ui, "proxies.collection", || ProxiesViewState {
        query: signal(String::new()),
        active: signal(String::new()),
    });
    if let Some(ref gk) = group_key_arg {
        saved.active.set(gk.clone());
    }
    let query = saved.query;
    let active_group = saved.active;
    let testing_group = signal(String::new());

    let ui_groups = ui.clone();
    let groups_memo = computed(move || {
        let mode = ui_groups
            .client
            .with_config(|c| c.map(|x| x.mode.clone()).unwrap_or_default());
        ui_groups.client.with_proxies(|domain| {
            let Some(domain) = domain else {
                return Vec::new();
            };
            let mut g = domain.proxy_groups.clone();
            g.sort_by(|a, b| compare_proxy_groups(a, b, &mode));
            g
        })
    });

    let selected_group_memo = computed(move || {
        let l = layout.get();
        let groups = groups_memo.get();
        let ag = active_group.get();
        if !ag.is_empty() {
            groups.into_iter().find(|g| g.name == ag)
        } else if l.master_detail {
            groups.into_iter().next()
        } else {
            None
        }
    });

    let target_group_name =
        computed(move || selected_group_memo.with(|g| g.as_ref().map(|x| x.name.clone())));

    let filtered_memo = computed(move || {
        let q = query.get();
        let all = groups_memo.get();
        if q.is_empty() {
            return all;
        }
        all.iter()
            .filter(|g| {
                let g_sel = selected_member(g);
                includes(&q, &[Some(&g.name), Some(&g.group_type), g_sel])
                    || group_members(&all, g)
                        .iter()
                        .any(|p| includes(&q, &[Some(&p.name), Some(&p.proxy_type)]))
            })
            .cloned()
            .collect()
    });

    // Keep proxies-search persistently mounted across keystrokes and proxy updates.
    let top_search = {
        let ui_top = ui.clone();
        let top_lang = computed({
            let u = ui_top.clone();
            move || (u.chinese.get(), dark())
        });
        dynamic(move || {
            let _ = top_lang.get();
            untracked(|| {
                let u = ui_top.clone();
                let search = search_field(
                    Some("proxies-search"),
                    Some(u.t("搜索节点或策略组", "Search nodes or groups")),
                    query,
                    u.tr("搜索节点或策略组", "Search nodes or groups"),
                    false,
                    None,
                );
                let match_suffix = u.tr("个匹配分组", "matching groups");
                let clear_lbl = u.tr("清除筛选", "Clear filters");
                view()
                    .gap(px(spacing::SM))
                    .child(search)
                    .child(when(
                        move || !query.with(String::is_empty),
                        move || {
                            let ms = match_suffix.clone();
                            let cl = clear_lbl.clone();
                            action_row(vec![
                                text(move || format!("{} {ms}", filtered_memo.with(Vec::len)))
                                    .text_size(px(font_note()))
                                    .line_height(px(18.0))
                                    .text_color(Palette::MUTED)
                                    .into_element(),
                                action_button(ActionProps {
                                    label: cl,
                                    kind: ActionKind::Ghost,
                                    small: true,
                                    on_press: Rc::new(move || query.set(String::new())),
                                    ..Default::default()
                                }),
                            ])
                        },
                    ))
                    .into_element()
            })
        })
    };

    let ws_structure = computed({
        let u = ui.clone();
        move || {
            let l = layout.get();
            (
                l.master_detail,
                l.gap.to_bits(),
                l.collection.to_bits(),
                u.chinese.get(),
                dark(),
            )
        }
    });

    let workspace = {
        let ui_ws = ui;
        let has_group_arg = group_key_arg.is_some();
        dynamic(move || {
            let (master_detail, gap_bits, collection_bits, _zh, _is_dark) = ws_structure.get();
            let gap = f32::from_bits(gap_bits);
            let collection_w = f32::from_bits(collection_bits);

            untracked(|| {
                let u = ui_ws.clone();
                let desktop = is_desktop();
                let show_left_list = !(has_group_arg && !master_detail);
                let show_right_panel = has_group_arg || master_detail;

                let mut ws = view()
                    .test_id(if desktop {
                        "desktop-proxy-workspace"
                    } else {
                        "proxy-workspace"
                    })
                    .flex_1()
                    .min_h_0()
                    .flex_row()
                    .gap(px(if master_detail { gap } else { 0.0 }));

                if show_left_list {
                    let u_left = u.clone();
                    let left_rows = dynamic(move || {
                        let u = u_left.clone();
                        let all_groups = groups_memo.get();
                        let filtered = filtered_memo.get();
                        let sel_name = target_group_name.get();
                        let pending_reqs = u.client.pending_requests();
                        let total_f = filtered.len();
                        let mut left_items = Vec::new();
                        if total_f == 0 {
                            left_items.push(empty_state(
                                IconName::Layers,
                                if query.with(String::is_empty) {
                                    u.tr(
                                        "添加并启用订阅后即可选择节点",
                                        "Add and activate a subscription to select nodes",
                                    )
                                } else {
                                    u.tr(
                                        "没有匹配的分组。清除筛选后查看全部。",
                                        "No matching groups. Clear filters to see all.",
                                    )
                                },
                                None,
                                None,
                            ));
                        } else {
                            for (idx, g) in filtered.iter().enumerate() {
                                let is_active = sel_name.as_deref() == Some(g.name.as_str());
                                let eff = effective_group_proxy(
                                    g,
                                    pending_group_selection(&pending_reqs, &g.name),
                                );
                                let sel_lbl = optimistic_selected(
                                    selected_member(g),
                                    pending_group_selection(&pending_reqs, &g.name),
                                )
                                .unwrap_or_else(|| u.tr("未选择", "Not selected"));
                                let g_count = group_members(&all_groups, g).len();
                                let title_lbl = if g.name.eq_ignore_ascii_case("GLOBAL") {
                                    u.tr("全局节点", "Global nodes")
                                } else {
                                    g.name.clone()
                                };

                                let u_ch = u.clone();
                                let gn_ch = g.name.clone();
                                let mut row_b = view()
                                    .role(AccessibilityRole::Button)
                                    .test_id(&format!(
                                        "{}group-{}",
                                        if master_detail { "desktop-" } else { "" },
                                        g.name
                                    ))
                                    .label(g.name.clone())
                                    .min_h(px(control_row() + spacing::SM))
                                    .px(px(spacing::MD))
                                    .py(px(10.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(spacing::MD))
                                    .on_press(move || {
                                        active_group.set(gn_ch.clone());
                                        if !has_group_arg && !master_detail {
                                            u_ch.navigate(Page::ProxyGroup, Some(&gn_ch));
                                        }
                                    })
                                    .child(icon(
                                        if g.name.eq_ignore_ascii_case("GLOBAL") {
                                            IconName::Network
                                        } else {
                                            IconName::Layers
                                        },
                                        17.0,
                                        if master_detail && is_active {
                                            Palette::ACCENT
                                        } else {
                                            Palette::MUTED
                                        },
                                    ))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w_0()
                                            .gap(px(2.0))
                                            .child(
                                                text(title_lbl)
                                                    .number_of_lines(1)
                                                    .text_size(px(font_sm()))
                                                    .line_height(px(20.0))
                                                    .font_weight(if is_active {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(Palette::TEXT),
                                            )
                                            .child(
                                                text(format!(
                                                    "{} · {}",
                                                    group_mode_label(&eff, &u),
                                                    sel_lbl
                                                ))
                                                .number_of_lines(1)
                                                .text_size(px(12.0))
                                                .line_height(px(16.0))
                                                .text_color(Palette::MUTED),
                                            ),
                                    )
                                    .child(
                                        text(g_count.to_string())
                                            .text_size(px(12.0))
                                            .line_height(px(16.0))
                                            .tabular_nums()
                                            .text_color(Palette::MUTED),
                                    );

                                if !master_detail {
                                    row_b = row_b.child(icon(
                                        IconName::ChevronRight,
                                        16.0,
                                        Palette::FAINT,
                                    ));
                                }
                                if master_detail {
                                    row_b = row_b
                                        .rounded(px(radius_md()))
                                        .border_curve(BorderCurve::Continuous)
                                        .border_1()
                                        .border_color(if is_active {
                                            Palette::BORDER
                                        } else {
                                            AdaptiveColor::new(
                                                hsla(0.0, 0.0, 0.0, 0.0),
                                                hsla(0.0, 0.0, 0.0, 0.0),
                                            )
                                        })
                                        .bg(if is_active {
                                            Palette::PANEL
                                        } else {
                                            AdaptiveColor::new(
                                                hsla(0.0, 0.0, 0.0, 0.0),
                                                hsla(0.0, 0.0, 0.0, 0.0),
                                            )
                                        });
                                    if is_active {
                                        row_b = apply_finish(row_b, FinishKind::Card);
                                    }
                                } else if idx + 1 < total_f {
                                    row_b = row_b.border_b_1().border_color(Palette::LINE);
                                }
                                if !(master_detail && is_active) {
                                    row_b = row_b.hover(|s| s.bg(Palette::hover()));
                                }
                                left_items.push(row_b.into_element());
                            }
                        }
                        view()
                            .p(px(if master_detail { spacing::XS } else { 0.0 }))
                            .children(left_items)
                            .into_element()
                    });

                    let mut left_box = scroll()
                        .test_id("desktop-proxy-groups")
                        .min_w_0()
                        .min_h_0()
                        .border_1()
                        .border_color(if master_detail {
                            Palette::LINE
                        } else {
                            Palette::BORDER
                        })
                        .rounded(px(radius_card()))
                        .border_curve(BorderCurve::Continuous)
                        .bg(if master_detail {
                            Palette::INSET
                        } else {
                            Palette::PANEL
                        })
                        .overflow_hidden()
                        .child(left_rows);
                    if master_detail {
                        left_box = left_box.w(px(collection_w));
                        left_box = apply_finish(left_box, FinishKind::Inset);
                    } else {
                        left_box = left_box.flex_1();
                        left_box = apply_finish(left_box, FinishKind::Card);
                    }
                    ws = ws.child(left_box);
                }

                if show_right_panel {
                    let u_hdr = u.clone();
                    let al_hdr = alive.clone();
                    let right_header = dynamic(move || {
                        let u = u_hdr.clone();
                        let Some(target) = selected_group_memo.get() else {
                            return view().into_element();
                        };
                        let all_groups = groups_memo.get();
                        let filtered = filtered_memo.get();
                        let pending_reqs = u.client.pending_requests();
                        let eff = effective_group_proxy(
                            &target,
                            pending_group_selection(&pending_reqs, &target.name),
                        );
                        let m_count = group_members(&all_groups, &target).len();
                        let hdr_title = format!("{} · {}", target.name, group_mode_label(&eff, &u));
                        let hdr_meta = format!("{m_count} {}", u.t("个节点", "nodes"));

                        let test_busy = !testing_group.with(String::is_empty);
                        let prox_has = u.client.domains().has(&[DomainName::Proxies]);
                        let prox_err = !u.client.domain_error(&[DomainName::Proxies]).is_empty();
                        let prox_fresh = u.client.domains().fresh_domains(&[DomainName::Proxies]);
                        let sel_pending = u.client.is_pending("proxies.select")
                            || u.client.is_pending("proxies.unfix");
                        let test_disabled =
                            !prox_has || prox_err || (!prox_fresh && !sel_pending) || test_busy;

                        let u_test = u.clone();
                        let t_name = target.name.clone();
                        let al_t = al_hdr.clone();

                        let u_cp = u.clone();
                        let cp_text = format!(
                            "{}\n{}",
                            target.name,
                            selected_member(&target).unwrap_or("")
                        );
                        let cp_notice = u.tr("已复制", "Copied");

                        let mut col = view()
                            .gap(px(spacing::SM))
                            .child(section_header(hdr_title, Some(&hdr_meta), None))
                            .child(action_row(vec![
                                action_button(ActionProps {
                                    label: u.tr("测速当前分组", "Test group"),
                                    icon: Some(IconName::Zap),
                                    kind: ActionKind::Secondary,
                                    small: true,
                                    loading: test_busy,
                                    disabled: test_disabled,
                                    on_press: Rc::new(move || {
                                        let c = u_test.client.clone();
                                        let gn = t_name.clone();
                                        let al = al_t.clone();
                                        let c_s = c.clone();
                                        testing_group.set(gn.clone());
                                        c_s.spawn_task(async move {
                                            let _ = c
                                                .run("proxies.testGroup", json!({ "group": gn }))
                                                .await;
                                            if al.get() {
                                                testing_group.set(String::new());
                                            }
                                        });
                                    }),
                                    ..Default::default()
                                }),
                                action_button(ActionProps {
                                    label: u.tr("复制分组与节点", "Copy group and node"),
                                    kind: ActionKind::Secondary,
                                    small: true,
                                    on_press: Rc::new(move || {
                                        copy_text(&u_cp, &cp_text, &cp_notice)
                                    }),
                                    ..Default::default()
                                }),
                            ]));

                        if test_busy {
                            col = col.child(hint_text(
                                u.tr(
                                    "正在测速，保留上次结果。",
                                    "Testing; previous results remain visible.",
                                ),
                                false,
                            ));
                        }
                        if !query.with(String::is_empty)
                            && !filtered.iter().any(|g| g.name == target.name)
                        {
                            col = col.child(hint_text(
                                u.tr(
                                    "当前分组不在筛选结果中，选择保持不变。",
                                    "The selected group is outside the filter. Selection is unchanged.",
                                ),
                                false,
                            ));
                        }
                        col.into_element()
                    });

                    // Mount virtual `proxy_members_list` persistently per selected group name.
                    let u_mem = u.clone();
                    let right_list = dynamic(move || {
                        let gname_opt = target_group_name.get();
                        untracked(|| {
                            if let Some(gname) = gname_opt {
                                proxy_members_list(u_mem.clone(), gname, query)
                            } else {
                                let msg = if !active_group.with_untracked(String::is_empty) {
                                    u_mem.tr(
                                        "此分组已移除，请返回选择其他分组。",
                                        "This group was removed. Return to choose another.",
                                    )
                                } else {
                                    u_mem.tr("选择分组查看节点", "Select a group to view nodes")
                                };
                                empty_state(IconName::Layers, msg, None, None)
                            }
                        })
                    });

                    let right_col = view()
                        .test_id("proxy-members-panel")
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .gap(px(spacing::SM))
                        .child(right_header)
                        .child(view().flex_1().min_h_0().child(right_list));
                    ws = ws.child(right_col);
                }

                ws.into_element()
            })
        })
    };

    view()
        .flex_1()
        .min_h_0()
        .p(move || px(layout.get().inset))
        .gap(px(spacing::MD))
        .child(top_search)
        .child(workspace)
        .into_element()
}

pub fn proxies_page() -> AnyElement {
    proxies_view(None)
}

pub fn proxy_group_page() -> AnyElement {
    let q = use_app().query();
    proxies_view(if q.is_empty() { None } else { Some(q) })
}
