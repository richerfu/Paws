use std::cell::Cell;
use std::rc::Rc;

use nsh_base::button;
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::about::ABOUT_LINKS;
use crate::connection_state::connection_state;
use crate::model::{ImportedFile, ThemeMode};
use crate::proxy_groups::is_manual_selector;
use crate::ui::context::{
    ConfirmationOptions, Page, confirm_action, copy_text, use_app, use_draft_guard, use_layout,
    use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, ChoiceOption, ChoiceRow, FieldProps, action_button, action_row,
    external_link_button, select_menu, text_field, toggle_switch,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, apply_finish, card, detail_row, focus_ring, grouped_inset_surface, hint_text,
    section_header, separator, soft_icon_badge,
};
use crate::ui::tokens::{
    Palette, StatusTone, font_note, font_sm, font_xl, pointer, radius_card, spacing,
};

struct ToolRowSpec {
    page: Page,
    icon: IconName,
    badge_bg: AdaptiveColor,
    badge_fg: AdaptiveColor,
    summary: String,
}

fn engine_short_label(engine: &str, zh: bool) -> String {
    match engine {
        "" | "auto" => {
            if zh {
                "自动".to_owned()
            } else {
                "Auto".to_owned()
            }
        }
        "mihomo" => "Mihomo".to_owned(),
        "singbox" | "sing-box" => "sing-box".to_owned(),
        "meow" => "Meow".to_owned(),
        other => other.to_owned(),
    }
}

fn settings_nav_row(spec: ToolRowSpec, title: String, on_press: impl Fn() + 'static) -> AnyElement {
    let min_h = if pointer() { 44.0 } else { 54.0 };
    button()
        .test_id(&format!("tool-{}", spec.page.as_str()))
        .accessibility_label(title.clone())
        .accessibility_hint(spec.summary.clone())
        .w_full()
        .min_w_0()
        .min_h(px(min_h))
        .px(px(14.0))
        .py(px(if pointer() { 8.0 } else { 10.0 }))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(spacing::MD))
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
                .gap(px(spacing::MD))
                .child(soft_icon_badge(spec.icon, spec.badge_bg, spec.badge_fg))
                .child(
                    text(title)
                        .flex_1()
                        .min_w_0()
                        .number_of_lines(2)
                        .text_size(px(font_sm()))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Palette::TEXT),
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
                    text(spec.summary)
                        .flex_shrink(1.0)
                        .min_w_0()
                        .number_of_lines(2)
                        .text_size(px(font_note()))
                        .line_height(px(18.0))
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

pub fn tools_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    // Network telemetry must not rebuild the settings navigation tree.
    let network = computed({
        let c = ui.client.clone();
        move || {
            c.with_config(|cfg| {
                cfg.filter(|c| c.active_profile.is_some())
                    .map(|c| (c.vpn_options.engine.clone(), c.vpn_options.mtu))
            })
        }
    });
    let app_version = computed({
        let c = ui.client.clone();
        move || c.with_summary(|s| s.map(|x| x.app_version.trim().to_owned()))
    });
    scroll()
        .test_id("settings-hub")
        .flex_1()
        .child(dynamic(move || {
            let u = ui.clone();
            let zh = u.chinese.get();

            let network_summary = match network.get() {
                Some((engine, mtu)) => {
                    let eng = engine_short_label(&engine, zh);
                    if mtu > 0 {
                        format!("{eng} · MTU {mtu}")
                    } else {
                        eng
                    }
                }
                None => u.tr("VPN、DNS 与端口", "VPN, DNS & ports"),
            };

            let appearance_summary = {
                let prefs = u.prefs();
                let theme_lbl = match ThemeMode::from_pref(&prefs.theme) {
                    ThemeMode::Light => u.t("浅色", "Light"),
                    ThemeMode::Dark => u.t("深色", "Dark"),
                    ThemeMode::System => u.t("跟随系统", "System"),
                };
                let lang_lbl = match prefs.language.as_str() {
                    "zh_cn" => "简体中文",
                    "en" => "English",
                    _ if zh => "简体中文",
                    _ => "English",
                };
                format!("{theme_lbl} · {lang_lbl}")
            };

            let connections_summary = u.tr("活动连接与请求", "Active & history");

            let logs_summary = if u.log_recording.get() {
                u.tr("记录中 · 运行日志", "Recording")
            } else {
                u.tr("运行日志与归档", "Runtime & archives")
            };

            let about_summary = app_version
                .get()
                .filter(|v| !v.is_empty())
                .map(|v| {
                    if v.starts_with('v') || v.starts_with('V') {
                        v
                    } else {
                        format!("v{v}")
                    }
                })
                .unwrap_or_else(|| u.tr("版本与隐私", "Version & privacy"));

            let sections: Vec<(&str, &str, Vec<ToolRowSpec>)> = vec![
                (
                    "偏好",
                    "Preferences",
                    vec![
                        ToolRowSpec {
                            page: Page::Settings,
                            icon: IconName::SlidersHorizontal,
                            badge_bg: Palette::accent_fill(),
                            badge_fg: Palette::ACCENT,
                            summary: network_summary,
                        },
                        ToolRowSpec {
                            page: Page::Overrides,
                            icon: IconName::Layers,
                            badge_bg: Palette::info_fill(),
                            badge_fg: Palette::INFO,
                            summary: u.tr(
                                "路由、DNS、规则、脚本与组网",
                                "Routes, DNS, rules, scripts & mesh",
                            ),
                        },
                        ToolRowSpec {
                            page: Page::Mesh,
                            icon: IconName::Layers,
                            badge_bg: Palette::accent_fill(),
                            badge_fg: Palette::ACCENT,
                            summary: u.tr(
                                "EasyTier 网络、设备和访问权限",
                                "EasyTier networks, devices and access",
                            ),
                        },
                        ToolRowSpec {
                            page: Page::Appearance,
                            icon: IconName::Palette,
                            badge_bg: Palette::violet_fill(),
                            badge_fg: Palette::VIOLET,
                            summary: appearance_summary,
                        },
                    ],
                ),
                (
                    "网络",
                    "Network",
                    vec![
                        ToolRowSpec {
                            page: Page::Connections,
                            icon: IconName::ListFilter,
                            badge_bg: Palette::info_fill(),
                            badge_fg: Palette::INFO,
                            summary: connections_summary,
                        },
                        ToolRowSpec {
                            page: Page::Resources,
                            icon: IconName::Layers,
                            badge_bg: Palette::success_fill(),
                            badge_fg: Palette::SUCCESS,
                            summary: u.tr("分流规则与资源", "Rules & GeoData"),
                        },
                        ToolRowSpec {
                            page: Page::Logs,
                            icon: IconName::FileText,
                            badge_bg: Palette::warning_fill(),
                            badge_fg: Palette::WARNING,
                            summary: logs_summary,
                        },
                    ],
                ),
                (
                    "工具",
                    "Tools",
                    vec![
                        ToolRowSpec {
                            page: Page::Diagnostics,
                            icon: IconName::ShieldCheck,
                            badge_bg: Palette::success_fill(),
                            badge_fg: Palette::SUCCESS,
                            summary: u.tr("连通检测与恢复", "Checks & probe"),
                        },
                        ToolRowSpec {
                            page: Page::Backups,
                            icon: IconName::Download,
                            badge_bg: Palette::info_fill(),
                            badge_fg: Palette::INFO,
                            summary: u.tr("本地与 WebDAV", "Local & WebDAV"),
                        },
                        ToolRowSpec {
                            page: Page::Converter,
                            icon: IconName::RefreshCw,
                            badge_bg: Palette::violet_fill(),
                            badge_fg: Palette::VIOLET,
                            summary: u.tr("订阅格式与规则", "Format & rules"),
                        },
                        ToolRowSpec {
                            page: Page::About,
                            icon: IconName::Info,
                            badge_bg: Palette::INSET,
                            badge_fg: Palette::MUTED,
                            summary: about_summary,
                        },
                    ],
                ),
            ];

            let divider_inset = if pointer() { 54.0 } else { 58.0 };
            let mut body = view()
                .w_full()
                .px(move || px(layout.get().inset))
                .pt(move || px(layout.get().inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION));
            for (szh, sen, rows) in sections {
                let list_rows: Vec<AnyElement> = rows
                    .into_iter()
                    .map(|spec| {
                        let (row_zh, row_en) = spec.page.title_pair();
                        let title = u.tr(row_zh, row_en);
                        let u_nav = u.clone();
                        let target_page = spec.page;
                        settings_nav_row(spec, title, move || u_nav.navigate(target_page, None))
                    })
                    .collect();
                body = body.child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(u.tr(szh, sen), None, None))
                        .child(grouped_inset_surface(None, list_rows, divider_inset)),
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

fn no_diagnostic_groups() -> AnyElement {
    let u = use_app();
    view()
        .test_id("diagnostics-no-groups")
        .child(hint_text(
            u.tr(
                "暂无可用策略组，请先在订阅中启用含策略组的配置。",
                "Activate a profile with a proxy group in Subscriptions first.",
            ),
            false,
        ))
        .into_element()
}

pub fn diagnostics_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();

    let prefilled = {
        let mut map = ui.view_state.borrow_mut();
        map.remove("diagnostics.prefillUrl")
            .and_then(|any| any.downcast::<String>().ok())
            .map(|r| (*r).clone())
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

    let groups = computed({
        let c = ui.client.clone();
        move || {
            c.with_summary(|s| {
                s.map(|x| {
                    x.groups
                        .iter()
                        .map(|g| {
                            (
                                g.name.clone(),
                                is_manual_selector(g),
                                g.effective_selected_node
                                    .clone()
                                    .or_else(|| g.selected.clone()),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
            })
        }
    });
    let selected_group = computed(move || {
        let name = group.get();
        if groups.with(|all| all.iter().any(|(key, _, _)| *key == name)) {
            name
        } else {
            String::new()
        }
    });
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
            let Some(session) = u_p
                .client
                .with_status_untracked(|s| s.map(|x| x.vpn_session_id.clone()))
            else {
                return;
            };
            let sub_group = if probe_route.get_untracked() == "group" {
                let name = selected_group.get_untracked();
                if name.is_empty() {
                    return;
                }
                Some(name)
            } else {
                None
            };
            let sub_url = url.get_untracked();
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
                let reply = u_r
                    .client
                    .send(
                        "diagnostics.probe",
                        json!({ "group": sub_group, "url": sub_url }),
                    )
                    .await;
                if !al_r.get() {
                    return;
                }
                if !u_r
                    .client
                    .status()
                    .is_some_and(|st| st.vpn_session_id == session)
                {
                    batch(|| {
                        result.set(format!("{target_lbl} · {sub_url}"));
                        result_error.set(u_r.tr(
                            "探测期间连接会话已变化，请重新探测。",
                            "VPN session changed during probe. Please run the probe again.",
                        ));
                        result_session.set(session.unwrap_or_default());
                        result_time.set(unix_iso_now());
                    });
                    return;
                }
                let parsed = match reply {
                    Ok(val) => serde_json::from_value::<ProbeReply>(val)
                        .map_err(|e| format!("Invalid response payload: {e}")),
                    Err(err) => Err(err),
                };
                batch(|| match parsed {
                    Ok(v) => {
                        result.set(format!("{} ms · {target_lbl} · {sub_url}", v.delay));
                        result_error.set(String::new());
                        result_session.set(v.session_id);
                        result_time.set(unix_iso_now());
                    }
                    Err(err) => {
                        result.set(format!("{target_lbl} · {sub_url}"));
                        result_error.set(if err.is_empty() {
                            u_r.tr("探测失败，请重试。", "Probe failed. Please retry.")
                        } else {
                            err
                        });
                        result_session.set(session.unwrap_or_default());
                        result_time.set(unix_iso_now());
                    }
                });
            });
        })
    };

    let diag_struct_memo = computed({
        let zh_sig = ui.chinese;
        move || {
            let l = layout.get();
            (l.inset, l.gap, l.overview, zh_sig.get())
        }
    });
    let url_ok_memo = computed(move || url.with(|raw| valid_https_url(raw)));
    let diag_busy_memo = computed({
        let c = ui.client.clone();
        move || {
            [
                "diagnostics.probe",
                "diagnostics.watchSet",
                "diagnostics.watchGet",
            ]
            .iter()
            .any(|cmd| c.is_pending(cmd))
        }
    });

    scroll().test_id("diagnostics-scroll").mb(crate::ui::controls::keyboard_inset)
        .flex_1()
        .child(dynamic(move || {
            let (inset, gap, overview, _zh) = diag_struct_memo.get();
            let u = ui.clone();
            untracked(|| {
                let make_recovery_card = {
                    let u_rec = u.clone();
                    let sw_rec = save_watch.clone();
                    move || -> AnyElement {
                        let u_d = u_rec.clone();
                        let sw_d = sw_rec.clone();
                        dynamic(move || {
                            let u = u_d.clone();
                            let busy = diag_busy_memo.get();
                            let w_now = watch.get();
                            let g_now = selected_group.get();
                            let pr_now = probe_route.get();
                            let url_ok = url_ok_memo.get();
                            let selector = groups.with(|all| all.iter().any(|(name, manual, _)| name == &g_now && *manual));

                            let mut items = vec![toggle_switch(
                                None,
                                u.tr("启用自动恢复", "Enable recovery"),
                                Some(u.t("仅支持手动 Selector 策略组", "Manual Selector groups only")),
                                move || w_now.enabled,
                                busy
                                    || (!w_now.enabled
                                        && (pr_now != "group" || !selector || !url_ok)),
                                ChoiceRow::Plain,
                                {
                                    let sw = sw_d.clone();
                                    move |next| sw(next)
                                },
                            )];
                            if w_now.enabled {
                                items.push(hint_text(
                                    format!("{} · {}", w_now.group, w_now.url),
                                    false,
                                ));
                                let sw = sw_d.clone();
                                let w_group = w_now.group.clone();
                                let w_url = w_now.url.clone();
                                let pr_not_group = pr_now != "group";
                                let u_btn = u.clone();
                                items.push(
                                    dynamic(move || {
                                        let same_target =
                                            w_group == group.get() && w_url == url.get();
                                        let sw_in = sw.clone();
                                        action_button(ActionProps {
                                            id: None,
                                            label: u_btn.tr("保存当前探测目标", "Save current target"),
                                            kind: ActionKind::Secondary,
                                            disabled: busy
                                                || pr_not_group
                                                || !selector
                                                || !url_ok_memo.get()
                                                || same_target,
                                            on_press: Rc::new(move || sw_in(true)),
                                            ..Default::default()
                                        })
                                    })
                                    .into_element(),
                                );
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
                        })
                        .into_element()
                    }
                };

                let status_card = {
                    let u_st = u.clone();
                    let lh_st = load_health.clone();
                    dynamic(move || {
                        let u = u_st.clone();
                        let status = u.client.status().unwrap_or_default();
                        let dns_state = u
                            .client
                            .with_dns(|d| d.map(|x| x.dns.clone()).unwrap_or_default());
                        let busy = diag_busy_memo.get();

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
                            status.vpn_running
                                && status.vpn_session_id.as_deref() == Some(h.session.as_str())
                                && status.active_engine.as_deref() == Some(h.engine.as_str())
                        });

                        let vpn_state = connection_state(
                            &status.vpn_lifecycle,
                            status.vpn_running,
                            status.network_protected,
                            u.client.vpn_operation().map(Into::into),
                        );
                        let vpn_tone = if status.vpn_running {
                            if status.network_protected && status.network_protect_error.is_none() {
                                StatusTone::Success
                            } else {
                                StatusTone::Warning
                            }
                        } else {
                            StatusTone::Neutral
                        };
                        let vpn_lbl =
                            if vpn_state == crate::connection_state::ConnectionState::Protected {
                                u.tr("已连接", "Connected")
                            } else if status.vpn_running {
                                u.tr("保护未确认", "Protection unconfirmed")
                            } else {
                                u.tr("未连接", "Disconnected")
                            };

                        let mut status_items =
                            vec![detail_row(None, "VPN", vpn_lbl, Some(vpn_tone), false, false)];
                        if status.vpn_running || status.vpn_lifecycle == "starting" {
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
                        let prot_state = if status.network_protect_error.is_some() {
                            "failed"
                        } else if status.network_protected {
                            "passed"
                        } else {
                            "notTested"
                        };
                        let dns_h = cur_health
                            .as_ref()
                            .map(|h| h.dns.as_str())
                            .unwrap_or("notTested");
                        let tcp_h = cur_health
                            .as_ref()
                            .map(|h| h.node_tcp.as_str())
                            .unwrap_or("notTested");
                        let https_h = cur_health
                            .as_ref()
                            .map(|h| h.https.as_str())
                            .unwrap_or("notTested");
                        let cfg_s = if status.engine_loaded {
                            "passed"
                        } else {
                            "notTested"
                        };

                        status_items.extend([
                            detail_row(
                                None,
                                u.tr("运行内核", "Active engine"),
                                status
                                    .active_engine
                                    .clone()
                                    .unwrap_or_else(|| "—".to_owned()),
                                Some(StatusTone::Neutral),
                                false,
                                false,
                            ),
                            detail_row(
                                None,
                                "DNS",
                                if dns_state.statistics_available {
                                    format!(
                                        "{} / {} / {}",
                                        dns_state.handled_packets,
                                        dns_state.cache_hits,
                                        dns_state.cache_misses
                                    )
                                } else {
                                    u.tr(
                                        "当前内核未提供统计",
                                        "Statistics unavailable from the engine",
                                    )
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
                            detail_row(
                                None,
                                "DNS",
                                check_value(dns_h),
                                Some(check_tone(dns_h)),
                                false,
                                false,
                            ),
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
                                    let lh = lh_st.clone();
                                    Rc::new(move || lh(true))
                                },
                                ..Default::default()
                            }),
                        ]);
                        if let Some(ref err) = status.network_protect_error
                            && !err.is_empty()
                        {
                            status_items.push(page_error(
                                Some("diagnostics-protection-error"),
                                err.clone(),
                                true,
                            ));
                        }
                        card(
                            Some(u.t("连接状态", "Connection status")),
                            None,
                            None,
                            false,
                            status_items,
                        )
                    })
                    .into_element()
                };

                let mut col1 = view()
                    .min_w_0()
                    .gap(px(spacing::SECTION))
                    .child(status_card);
                if overview {
                    col1 = col1.flex_1().child(make_recovery_card());
                } else {
                    col1 = col1.w_full();
                }

                // Probe route & group controls (isolated from Probe URL keystrokes)
                let probe_route_section = {
                    let u_pr = u.clone();
                    let ch_pr = changed.clone();
                    dynamic(move || {
                        let u = u_pr.clone();
                        let busy = diag_busy_memo.get();
                        let pr_now = probe_route.get();
                        let g_now = selected_group.get();
                        let mut sec = view().gap(px(spacing::SM)).child(select_menu(
                            Some("diagnostics-route"),
                            u.tr("检测路径", "Probe route"),
                            move || probe_route.get(),
                            vec![
                                ChoiceOption::simple(
                                    "current",
                                    u.tr("当前连接", "Current connection"),
                                ),
                                ChoiceOption::simple(
                                    "group",
                                    u.tr("指定策略组", "Specific proxy group"),
                                ),
                            ],
                            busy,
                            move |next| probe_route.set(next),
                        ));
                        if pr_now == "group" {
                            if groups.with(|all| all.is_empty()) {
                                return sec.child(no_diagnostic_groups());
                            }
                            let g_opts = groups.with(|all| all.iter().map(|(name, _, _)| ChoiceOption::simple(name.clone(), name.clone())).collect());
                            let ch_g = ch_pr.clone();
                            sec = sec.child(select_menu(
                                Some("diagnostics-group"),
                                u.tr("策略组", "Proxy group"),
                                move || selected_group.get(),
                                g_opts,
                                busy,
                                move |val| {
                                    ch_g.set(true);
                                    group.set(val);
                                },
                            ));
                            if g_now.is_empty() {
                                return sec;
                            }
                            let sel_node = groups.with(|all| all.iter().find(|(name, _, _)| name == &g_now).and_then(|(_,_,node)| node.clone()))
                                .unwrap_or_else(|| u.tr("未知", "Unknown"));
                            let cur_sel_val = format!("{g_now} → {sel_node}");
                            sec = sec
                                .child(detail_row(
                                    None,
                                    u.tr("当前选择", "Current selection"),
                                    cur_sel_val,
                                    None,
                                    false,
                                    false,
                                ))
                                .child(hint_text(
                                    u.tr(
                                        "仅检测该组的当前选择，不代表规则模式下的实际出口。套餐信息等占位节点通常无法连接。",
                                        "Tests only this group's selection, which may differ from rule-based routing. Subscription information placeholders usually cannot connect.",
                                    ),
                                    false,
                                ));
                        }
                        sec
                    })
                    .into_element()
                };

                let preset_opts = vec![
                    ChoiceOption::simple("https://www.gstatic.com/generate_204", "Gstatic 204"),
                    ChoiceOption::simple("https://cp.cloudflare.com/generate_204", "Cloudflare"),
                    ChoiceOption::simple("https://github.com/robots.txt", "GitHub"),
                    ChoiceOption::simple("custom", u.tr("自定义", "Custom")),
                ];
                let ch_p = changed.clone();
                let preset_menu = select_menu(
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
                    false,
                    move |val| {
                        if val != "custom" && !diag_busy_memo.get_untracked() {
                            ch_p.set(true);
                            url.set(val);
                        }
                    },
                );

                // Persistent Probe URL input — never destroyed on keystrokes.
                let mut url_fp = FieldProps::with_signal(u.tr("探测地址", "Probe URL"), url);
                url_fp.keyboard_type = KeyboardType::Url;
                {
                    let ch_u = changed.clone();
                    url_fp.on_change = Rc::new(move |val| {
                        if diag_busy_memo.get_untracked() {
                            return;
                        }
                        ch_u.set(true);
                        url.set(val);
                    });
                }
                let url_input_el = text_field(url_fp);
                let url_err_hint = when(
                    move || !url_ok_memo.get(),
                    {
                        let u_h = u.clone();
                        move || {
                            view().test_id("probe-url-error").child(hint_text(
                                u_h.tr(
                                    "请输入不含凭据、查询参数或片段的 HTTPS 地址。",
                                    "Enter an HTTPS URL without credentials, query or fragment.",
                                ),
                                true,
                            ))
                        }
                    },
                )
                .into_element();

                let probe_action_and_result = {
                    let u_res = u.clone();
                    let pf_res = probe_fn.clone();
                    dynamic(move || {
                        let u = u_res.clone();
                        let status = u.client.status().unwrap_or_default();
                        let busy = diag_busy_memo.get();
                        let pr_now = probe_route.get();
                        let g_now = selected_group.get();
                        let url_ok = url_ok_memo.get();
                        let mut sec = view().gap(px(spacing::SM)).child(action_button(ActionProps {
                            id: Some("diagnostics-probe".to_owned()),
                            label: if status.vpn_running {
                                u.tr("开始探测", "Run probe")
                            } else {
                                u.tr("请先连接 VPN", "Connect VPN first")
                            },
                            kind: ActionKind::Primary,
                            icon: Some(IconName::Stethoscope),
                            loading: u.client.is_pending("diagnostics.probe"),
                            disabled: busy
                                || !status.vpn_running
                                || (pr_now == "group" && g_now.is_empty())
                                || !url_ok,
                            on_press: pf_res.clone(),
                            ..Default::default()
                        }));

                        let r_str = result.get();
                        let r_err = result_error.get();
                        if !r_str.is_empty() {
                            let same_sess = status.vpn_running
                                && status.vpn_session_id.as_deref()
                                    == Some(result_session.get().as_str());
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
                            sec = sec.child(detail_row(
                                None,
                                u.tr("最近探测", "Last probe"),
                                format!("{r_str}\n{}\n{sess_txt}", result_time.get()),
                                Some(r_tone),
                                false,
                                true,
                            ));
                        }
                        if !r_err.is_empty() {
                            sec = sec
                                .child(hint_text(
                                    u.tr(
                                        "目标探测失败，请检查上方检测路径、所选节点及目标网址。",
                                        "Target probe failed. Check the route, selected node and target URL above.",
                                    ),
                                    true,
                                ))
                                .child(page_error(Some("diagnostics-probe-error"), r_err, true));
                        }
                        sec
                    })
                    .into_element()
                };

                let probe_items = vec![
                    probe_route_section,
                    preset_menu,
                    url_input_el,
                    url_err_hint,
                    probe_action_and_result,
                ];

                let mut col2 = view().min_w_0().gap(px(spacing::SECTION)).child(card(
                    Some(u.t("目标服务探测", "Target service probe")),
                    None,
                    None,
                    false,
                    probe_items,
                ));
                if !overview {
                    col2 = col2.w_full().child(make_recovery_card());
                } else {
                    col2 = col2.flex_1();
                }

                let mut cols = view().w_full().items_start();
                if overview {
                    cols = cols.flex_row().gap(px(gap));
                } else {
                    cols = cols.flex_col().gap(px(spacing::SECTION));
                }

                let u_adv = u.clone();
                view()
                    .w_full()
                    .px(px(inset))
                    .pt(px(inset))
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
            })
        }))
        .into_element()
}

pub fn advanced_diagnostics_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let group_names = computed({
        let c = ui.client.clone();
        move || {
            c.with_summary(|s| {
                s.map(|x| x.groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>())
                    .unwrap_or_default()
            })
        }
    });
    let group = signal(group_names.with_untracked(|all| all.first().cloned().unwrap_or_default()));
    // A refresh may remove the selected group while the user edits domains.
    // Require an explicit new choice before applying the draft to another group.
    let selected_group = computed(move || {
        let name = group.get();
        if group_names.with(|all| all.contains(&name)) {
            name
        } else {
            String::new()
        }
    });
    let domains = signal(String::new());
    let report = signal(String::new());

    let u_busy = ui.clone();
    use_draft_guard(
        move || !domains.get().trim().is_empty(),
        move || domains.set(String::new()),
        move || u_busy.client.is_pending("diagnostics.serviceDns"),
    );

    let adv_struct_memo = computed({
        let zh_sig = ui.chinese;
        move || (layout.get().inset, zh_sig.get())
    });
    let domains_empty_memo = computed(move || domains.with(|d| d.trim().is_empty()));

    scroll()
        .test_id("advanced-diagnostics-scroll")
        .mb(crate::ui::controls::keyboard_inset)
        .flex_1()
        .child(dynamic(move || {
            let (inset, _zh) = adv_struct_memo.get();
            let u = ui.clone();
            untracked(|| {
                let group_select = {
                    let u_gs = u.clone();
                    dynamic(move || {
                        let u = u_gs.clone();
                        let busy = u.client.pending() > 0;
                        if group_names.with(|all| all.is_empty()) {
                            return no_diagnostic_groups();
                        }
                        let opts = group_names.with(|all| {
                            all.iter()
                                .map(|name| ChoiceOption::simple(name.clone(), name.clone()))
                                .collect()
                        });
                        select_menu(
                            Some("diagnostics-doh-group"),
                            u.tr("策略组", "Proxy group"),
                            move || selected_group.get(),
                            opts,
                            busy,
                            move |val| group.set(val),
                        )
                    })
                    .into_element()
                };

                // Persistent Domains TextInput — never destroyed on keystrokes.
                let mut dom_fp = FieldProps::with_signal(u.tr("域名列表", "Domains"), domains);
                dom_fp.id = Some("diagnostics-doh-domains".to_owned());
                dom_fp.placeholder = Some("example.com, example.net".to_owned());
                let dom_input_el = text_field(dom_fp);

                let apply_btn = {
                    let u_doh = u.clone();
                    let al_doh = alive.clone();
                    dynamic(move || {
                        let u = u_doh.clone();
                        let al = al_doh.clone();
                        let busy = u.client.pending() > 0;
                        let u_press = u.clone();
                        action_button(ActionProps {
                            id: Some("diagnostics-doh-apply".to_owned()),
                            label: u.tr("应用 DoH 策略", "Apply DoH policy"),
                            kind: ActionKind::Primary,
                            icon: Some(IconName::ShieldCheck),
                            loading: u.client.is_pending("diagnostics.serviceDns"),
                            disabled: busy
                                || selected_group.get().is_empty()
                                || domains_empty_memo.get(),
                            on_press: Rc::new(move || {
                                let submitted = domains.get_untracked();
                                let g = selected_group.get_untracked();
                                if g.is_empty() {
                                    return;
                                }
                                let rev = u_press.client.config_revision_untracked();
                                let u_r = u_press.clone();
                                let al_r = al.clone();
                                u_press.client.spawn_task(async move {
                                    let res = u_r
                                        .client
                                        .run_raw(
                                            "diagnostics.serviceDns",
                                            json!({
                                                "domains": submitted,
                                                "group": g,
                                                "expectedRevision": rev,
                                            }),
                                            Some(u_r.tr(
                                                "域名 DoH 策略已应用",
                                                "Domain DoH policy applied",
                                            )),
                                        )
                                        .await;
                                    if al_r.get()
                                        && res.is_some()
                                        && domains.get_untracked() == submitted
                                    {
                                        domains.set(String::new());
                                    }
                                });
                            }),
                            ..Default::default()
                        })
                    })
                    .into_element()
                };

                let report_card = {
                    let u_rep = u.clone();
                    let al_rep = alive.clone();
                    dynamic(move || {
                        let u = u_rep.clone();
                        let busy = u.client.pending() > 0;
                        let u_gen = u.clone();
                        let al_gen = al_rep.clone();
                        let mut rep_items = vec![action_button(ActionProps {
                            id: Some("generate-report".to_owned()),
                            label: u.tr("生成报告", "Generate report"),
                            kind: ActionKind::Secondary,
                            icon: Some(IconName::FileText),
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
                                FieldProps::with_signal(u.tr("报告预览", "Report preview"), report);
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
                                                    json!({
                                                        "name": "Paws-diagnostics.json",
                                                        "content": body
                                                    }),
                                                )
                                                .await;
                                        });
                                    }),
                                    ..Default::default()
                                }),
                            ]));
                        }
                        card(
                            Some(u.t("脱敏诊断报告", "Redacted diagnostic report")),
                            Some(u.t("不包含订阅密钥", "Subscription secrets are excluded")),
                            None,
                            false,
                            rep_items,
                        )
                    })
                    .into_element()
                };

                view()
                    .w_full()
                    .px(px(inset))
                    .pt(px(inset))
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
                            group_select,
                            dom_input_el,
                            hint_text(
                                u.tr("用逗号分隔多个域名", "Separate domains with commas"),
                                false,
                            ),
                            apply_btn,
                        ],
                    ))
                    .child(report_card)
            })
        }))
        .into_element()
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

    let backups_struct_memo = computed({
        let zh_sig = ui.chinese;
        move || {
            let l = layout.get();
            (l.inset, l.gap, is_desktop() && l.overview, zh_sig.get())
        }
    });
    let url_ok_memo = computed(move || url.with(|raw| valid_https_url(raw)));
    let url_invalid_memo = computed(move || !url.with(String::is_empty) && !url_ok_memo.get());

    scroll().test_id("backups-scroll").mb(crate::ui::controls::keyboard_inset)
        .flex_1()
        .child(dynamic(move || {
            let (inset, gap, two_cols, _zh) = backups_struct_memo.get();
            let u = ui.clone();
            untracked(|| {
                let local_card = {
                    let u_loc = u.clone();
                    let al_loc = alive.clone();
                    dynamic(move || {
                        let u = u_loc.clone();
                        let busy = u.client.pending() > 0;
                        let u_exp = u.clone();
                        let al_exp = al_loc.clone();
                        let export_btn = action_button(ActionProps {
                            id: Some("backup-export".to_owned()),
                            label: u.tr("导出备份文件…", "Export backup file…"),
                            icon: Some(IconName::Download),
                            kind: ActionKind::Secondary,
                            loading: u.client.is_pending("backups.export"),
                            disabled: busy,
                            on_press: Rc::new(move || {
                                let u_r = u_exp.clone();
                                let al_r = al_exp.clone();
                                u_exp.client.spawn_task(async move {
                                    let content: Option<String> = u_r
                                        .client
                                        .run_typed("backups.export", json!({}), None)
                                        .await;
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
                        let al_rest = al_loc.clone();
                        let restore_btn = action_button(ActionProps {
                            id: Some("backup-restore".to_owned()),
                            label: u.tr("选择备份文件…", "Choose a backup file…"),
                            icon: Some(IconName::FileUp),
                            kind: ActionKind::Secondary,
                            loading: u.client.is_pending("backups.restore"),
                            disabled: busy,
                            on_press: Rc::new(move || {
                                let u_r = u_rest.clone();
                                let al_r = al_rest.clone();
                                u_rest.client.spawn_task(async move {
                                    let file: Option<Option<ImportedFile>> = u_r
                                        .client
                                        .run_typed("platform.importFile", json!({}), None)
                                        .await;
                                    if al_r.get()
                                        && let Some(Some(f)) = file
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
                                                action_label: u_r
                                                    .tr("恢复配置副本", "Restore profile copies"),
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
                                                            Some(u_c.tr(
                                                                "备份已恢复",
                                                                "Backup restored",
                                                            )),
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

                        card(
                            Some(u.t("本地备份", "Local backup")),
                            Some(u.t("将配置保存到文件或从文件恢复", "Save or restore profiles using a file")),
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
                        )
                    })
                    .into_element()
                };

                // Persistent WebDAV inputs — editing URL never remounts password field or resets pw_visible.
                let mut url_fp =
                    FieldProps::with_signal(u.tr("备份文件地址", "Backup file URL"), url);
                url_fp.keyboard_type = KeyboardType::Url;
                url_fp.placeholder = Some("https://example.com/Paws-backup.json".to_owned());
                url_fp.id = Some("webdav-url".to_owned());
                let mut user_fp = FieldProps::with_signal(u.tr("用户名", "Username"), username);
                user_fp.id = Some("webdav-username".to_owned());
                let mut pass_fp = FieldProps::with_signal(
                    u.tr("密码或应用专用密码", "Password or app password"),
                    password,
                );
                pass_fp.password = true;
                pass_fp.id = Some("webdav-password".to_owned());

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
                                .run_raw(
                                    cmd,
                                    payload,
                                    Some(if cmd == "backups.webdavUpload" { u_r.tr("备份已上传", "Backup uploaded") } else { u_r.tr("已恢复配置副本", "Profile copies restored") }),
                                )
                                .await;
                        });
                    })
                };

                let url_err_el = when(
                    move || url_invalid_memo.get(),
                    {
                        let u_h = u.clone();
                        move || {
                            view().test_id("webdav-url-error").child(hint_text(
                                u_h.tr(
                                    "请输入不含凭据、查询参数或片段的 HTTPS 地址。",
                                    "Enter an HTTPS URL without credentials, query or fragment.",
                                ),
                                true,
                            ))
                        }
                    },
                )
                .into_element();

                let dav_actions = {
                    let u_dav = u.clone();
                    let wr_dav = webdav_run;
                    dynamic(move || {
                        let u = u_dav.clone();
                        let busy = u.client.pending() > 0;
                        let url_ok = url_ok_memo.get();
                        let wr_up = wr_dav.clone();
                        let wr_dl = wr_dav.clone();
                        let u_dl = u.clone();
                        action_row(vec![
                            action_button(ActionProps {
                                id: Some("webdav-upload".to_owned()),
                                label: u.tr("上传备份", "Upload backup"),
                                kind: ActionKind::Primary,
                                icon: Some(IconName::FileUp),
                                loading: u.client.is_pending("backups.webdavUpload"),
                                disabled: !url_ok || busy,
                                on_press: Rc::new(move || wr_up("backups.webdavUpload")),
                                ..Default::default()
                            }),
                            action_button(ActionProps {
                                id: Some("webdav-restore".to_owned()),
                                label: u.tr("下载并恢复…", "Download and restore…"),
                                kind: ActionKind::Secondary,
                                icon: Some(IconName::Download),
                                loading: u.client.is_pending("backups.webdavRestore"),
                                disabled: !url_ok || busy,
                                on_press: Rc::new(move || {
                                    let wr = wr_dl.clone();
                                    let url_dl = url.get_untracked();
                                    let note = u_dl.tr(
                                        "将新建配置副本，保留现有订阅与连接。服务器未在恢复前提供备份时间或内容预览。",
                                        "Creates profile copies and keeps existing subscriptions and connections. The server provides no timestamp or content preview before restore.",
                                    );
                                    confirm_action(
                                        u_dl.clone(),
                                        u_dl.tr(
                                            "下载远程备份并恢复？",
                                            "Download and restore the remote backup?",
                                        ),
                                        ConfirmationOptions {
                                            action_label: u_dl
                                                .tr("下载并恢复", "Download and restore"),
                                            cancel_label: None,
                                            description: Some(format!("{url_dl}\n{note}")),
                                            destructive: false,
                                        },
                                        move || wr("backups.webdavRestore"),
                                    );
                                }),
                                ..Default::default()
                            }),
                        ])
                    })
                    .into_element()
                };

                let dav_items = vec![
                    view().gap(px(spacing::XS)).child(text_field(url_fp)).child(url_err_el).into_element(),
                    text_field(user_fp),
                    text_field(pass_fp),
                    dav_actions,
                ];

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
                    grid = grid.flex_row().gap(px(gap));
                } else {
                    col1 = col1.w_full();
                    col2 = col2.w_full();
                    grid = grid.flex_col().gap(px(spacing::SECTION));
                }
                view()
                    .w_full()
                    .px(px(inset))
                    .pt(px(inset))
                    .pb(px(spacing::XXL))
                    .child(grid.child(col1).child(col2))
            })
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
                .with_about(|a| a.map(|d| d.about.clone()).unwrap_or_default());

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
                            .text_size(px(font_sm()))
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
                            .max_w(percentage(1.0))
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
                .rounded(px(radius_card()))
                .border_curve(BorderCurve::Continuous)
                .items_center()
                .justify_center()
                .child(icon(IconName::PawPrint, 26.0, Palette::ACCENT));
            badge_tile = apply_finish(badge_tile, FinishKind::Raised);

            let hero = view()
                .items_center()
                .gap(px(spacing::SM))
                .pt(px(spacing::SM))
                .child(badge_tile)
                .child(
                    text("Paws")
                        .text_size(px(font_xl()))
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
            let version = about.ui_runtime_version
                .strip_prefix(&about.ui_runtime)
                .and_then(|suffix| suffix.strip_prefix('-'))
                .unwrap_or(&about.ui_runtime_version);
            let runtime = format!("{} {version}", about.ui_runtime);
            let copy_str = format!(
                "Paws {}\nCore {}\nUI {runtime}\nRust {}",
                about.app_version, about.core_version, about.rust_version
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
                        None, false, false,
                    ),
                    detail_row(Some("about-core-version"), u.tr("核心版本", "Core version"), about.core_version.clone(), None, false, false),
                    detail_row(Some("about-ui-version"), u.tr("界面运行时", "UI runtime"), runtime, None, false, false),
                    detail_row(Some("about-rust-version"), "Rust", about.rust_version.clone(), None, false, false),
                    action_row(vec![action_button(ActionProps {
                        id: Some("about-copy-version".to_owned()),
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
                                .text_size(px(font_sm()))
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
                .child(privacy_card)
                .child(engines_card)
                .child(ack_card)
        }))
        .into_element()
}

pub fn privacy_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();

    scroll()
        .test_id("privacy-scroll")
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let about = u
                .client
                .with_about(|a| a.map(|d| d.about.clone()).unwrap_or_default());
            let summary = text(about.privacy_summary.join("\n\n"))
                .test_id("privacy-summary")
                .selectable(true)
                .w_full()
                .text_size(px(font_sm()))
                .line_height(px(24.0))
                .text_color(Palette::TEXT)
                .into_element();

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
                    vec![summary],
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
