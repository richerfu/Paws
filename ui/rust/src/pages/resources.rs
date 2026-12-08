use std::cell::{Cell, RefCell};
use std::rc::Rc;

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::locale::{bytes, timestamp};
use crate::model::{
    DomainName, GeodataFile, ImportedFile, Provider, ProviderRuntimeAvailability, Rule,
};
use crate::query::{matches_geodata, matches_provider, matches_rule};
use crate::ui::context::{
    AppContext, ConfirmationOptions, ResourceIntentKind, confirm_action, copy_text,
    current_route_owner, use_app, use_draft_guard, use_layout, use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, DialogProps, FieldProps, IconBtnProps, ObjectCommand, TabOption,
    action_button, action_row, dialog_modal, icon_button, object_menu, search_field,
    segmented_tabs, text_field,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::manual_rule::{ManualRuleContext, manual_rule_dialog};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, apply_finish, badge, card, code_block, detail_row, empty_state, hint_text,
    icon_tile, spinner_view,
};
use crate::ui::tokens::{
    Palette, StatusTone, control_height, font_note, font_section, font_sm, radius_card, radius_lg,
    radius_sm,
};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct LookupResult {
    query: String,
    input_kind: String,
    #[serde(default)]
    resolved_ip: Option<String>,
    resolution_attempted: bool,
    matched: bool,
    target: String,
    #[serde(default)]
    rule_line: Option<String>,
}

#[derive(Clone, PartialEq)]
struct SelectedProviderKey {
    name: String,
    provider_type: String,
}

#[derive(Clone, PartialEq)]
struct OrderDraft {
    ids: Vec<String>,
    revision: u64,
}

fn provider_details_view(
    ui: &AppContext,
    provider: &Provider,
    runtime: Option<&ProviderRuntimeAvailability>,
    refreshing: bool,
) -> AnyElement {
    let mut rows = Vec::new();
    if let Some(rt) = runtime {
        rows.push(detail_row(
            None,
            ui.t("内核资源", "Engine resource"),
            if rt.available {
                ui.t("已接入", "Available")
            } else {
                ui.t("当前不可用", "Unavailable")
            },
            Some(if rt.available {
                StatusTone::Success
            } else {
                StatusTone::Warning
            }),
            false,
            false,
        ));
        if let Some(ref reason) = rt.reason
            && !reason.is_empty()
        {
            rows.push(page_error(
                Some(&format!(
                    "provider-runtime-{}-{}",
                    provider.provider_type, provider.name
                )),
                reason.clone(),
                false,
            ));
        }
        if let Some(cnt) = rt.rule_count {
            rows.push(detail_row(
                None,
                ui.t("运行规则数", "Runtime rule count"),
                &cnt.to_string(),
                None,
                false,
                false,
            ));
        }
        if let Some(ref ua) = rt.updated_at
            && !ua.is_empty()
        {
            rows.push(detail_row(
                None,
                ui.t("内核更新时间", "Engine update time"),
                &timestamp(Some(ua)),
                None,
                false,
                false,
            ));
        }
    }

    let has_err = provider
        .last_refresh_error
        .as_deref()
        .is_some_and(|e| !e.is_empty());
    let status_tone = if refreshing {
        StatusTone::Warning
    } else if has_err {
        StatusTone::Danger
    } else if provider.cache_exists {
        StatusTone::Success
    } else {
        StatusTone::Warning
    };
    let status_val = if refreshing {
        ui.tr("正在刷新…", "Refreshing…")
    } else if has_err {
        ui.tr("刷新失败", "Refresh failed")
    } else if provider.cache_exists {
        ui.tr("缓存已加载", "Cache loaded")
    } else {
        ui.tr("等待缓存", "Waiting for cache")
    };
    rows.push(detail_row(
        None,
        ui.t("状态", "Status"),
        &status_val,
        Some(status_tone),
        false,
        false,
    ));

    let cache_txt = if provider.cache_exists {
        provider
            .cache_bytes
            .map(|b| bytes(b as f64))
            .unwrap_or_else(|| "0 B".to_owned())
    } else {
        ui.tr("无", "None")
    };
    rows.push(detail_row(
        None,
        ui.t("缓存", "Cache"),
        &cache_txt,
        None,
        false,
        false,
    ));
    if let Some(ref p) = provider.path
        && !p.is_empty()
    {
        rows.push(detail_row(None, ui.t("路径", "Path"), p, None, false, true));
    }
    if let Some(ref url) = provider.url
        && !url.is_empty()
    {
        rows.push(detail_row(None, "URL", url, None, false, true));
    }
    if let Some(sec) = provider.interval_seconds
        && sec > 0
    {
        rows.push(detail_row(
            None,
            ui.t("刷新间隔", "Refresh interval"),
            &format!("{sec} s"),
            None,
            false,
            false,
        ));
    }
    if let Some(ref f) = provider.filter
        && !f.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("过滤", "Filter"),
            f,
            None,
            false,
            false,
        ));
    }
    if let Some(ref ef) = provider.exclude_filter
        && !ef.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("排除过滤", "Exclude filter"),
            ef,
            None,
            false,
            false,
        ));
    }
    if let Some(ref b) = provider.behavior
        && !b.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("行为", "Behavior"),
            b,
            None,
            false,
            false,
        ));
    }
    if let Some(ref fmt) = provider.format
        && !fmt.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("格式", "Format"),
            fmt,
            None,
            false,
            false,
        ));
    }
    if provider.provider_type == "proxy" {
        let avail_c = provider
            .members
            .iter()
            .filter(|m| m.alive == Some(true))
            .count();
        let unavail_c = provider
            .members
            .iter()
            .filter(|m| m.alive == Some(false))
            .count();
        let untested_c = provider
            .members
            .iter()
            .filter(|m| m.alive.is_none())
            .count();
        rows.push(detail_row(
            None,
            ui.t("成员健康", "Member health"),
            &format!(
                "{} {avail_c} · {} {unavail_c} · {} {untested_c}",
                ui.t("可用", "Available"),
                ui.t("不可用", "Unavailable"),
                ui.t("未测试", "Not tested"),
            ),
            None,
            false,
            false,
        ));
    }
    if let Some(ref err) = provider.last_refresh_error
        && !err.is_empty()
    {
        rows.push(page_error(
            Some(&format!(
                "provider-error-{}-{}",
                provider.provider_type, provider.name
            )),
            err.clone(),
            true,
        ));
    }

    view().gap(px(12.0)).children(rows).into_element()
}

fn rule_row_view(
    ui: &AppContext,
    rule: &Rule,
    total_rules: usize,
    busy: bool,
    config_rev: u64,
    on_move: Rc<dyn Fn(String, isize)>,
    on_details: Rc<dyn Fn(Rule)>,
) -> AnyElement {
    let readonly = rule.source == "profile-yaml";
    let ui_cp = ui.clone();
    let line_cp = rule.line.clone();
    let copy_msg = ui.tr("已复制规则", "Rule copied");
    let mv_up = on_move.clone();
    let id_up = rule.id.clone();
    let mv_dn = on_move;
    let id_dn = rule.id.clone();

    let u_en = ui.clone();
    let id_en = rule.id.clone();
    let en_next = !rule.enabled;
    let en_msg = ui.tr("规则设置已保存", "Rule settings saved");

    let u_del = ui.clone();
    let id_del = rule.id.clone();
    let line_del = rule.line.clone();

    let r_det = rule.clone();
    let od_cmd = on_details.clone();
    let od_tap = on_details;
    let r_det2 = rule.clone();

    let cmds = vec![
        ObjectCommand {
            id: format!("rule-det-cmd-{}", rule.id),
            label: ui.tr("规则详情…", "Rule details…"),
            icon: Some(IconName::Info),
            danger: false,
            disabled: false,
            run: Rc::new(move || od_cmd(r_det.clone())),
        },
        ObjectCommand {
            id: format!("rule-copy-{}", rule.id),
            label: ui.tr("复制完整规则", "Copy full rule"),
            icon: Some(IconName::FileText),
            danger: false,
            disabled: false,
            run: Rc::new(move || copy_text(&ui_cp, &line_cp, &copy_msg)),
        },
        ObjectCommand {
            id: format!("rule-up-{}", rule.id),
            label: ui.tr("上移", "Move up"),
            icon: Some(IconName::ArrowUp),
            danger: false,
            disabled: readonly || busy || rule.order == 0,
            run: Rc::new(move || mv_up(id_up.clone(), -1)),
        },
        ObjectCommand {
            id: format!("rule-down-{}", rule.id),
            label: ui.tr("下移", "Move down"),
            icon: Some(IconName::ArrowDown),
            danger: false,
            disabled: readonly || busy || rule.order + 1 >= total_rules,
            run: Rc::new(move || mv_dn(id_dn.clone(), 1)),
        },
        ObjectCommand {
            id: format!("rule-enabled-{}", rule.id),
            label: if rule.enabled {
                ui.tr("停用", "Disable")
            } else {
                ui.tr("启用", "Enable")
            },
            icon: Some(IconName::CircleCheck),
            danger: false,
            disabled: readonly || busy,
            run: Rc::new(move || {
                let c = u_en.client.clone();
                let rid = id_en.clone();
                let m = en_msg.clone();
                u_en.client.spawn_task(async move {
                    let _ = c
                        .run_raw(
                            "rules.enabled",
                            json!({
                                "id": rid,
                                "enabled": en_next,
                                "expectedRevision": config_rev,
                            }),
                            Some(m),
                        )
                        .await;
                });
            }),
        },
        ObjectCommand {
            id: format!("rule-del-{}", rule.id),
            label: ui.tr("删除…", "Delete…"),
            icon: Some(IconName::Trash2),
            danger: true,
            disabled: readonly || busy,
            run: Rc::new(move || {
                let u_d = u_del.clone();
                let rid = id_del.clone();
                let l_txt = line_del.clone();
                confirm_action(
                    u_del.clone(),
                    u_del.tr("删除此规则？", "Delete this rule?"),
                    ConfirmationOptions {
                        action_label: u_del.tr("删除规则", "Delete rule"),
                        cancel_label: None,
                        description: Some(l_txt),
                        destructive: false,
                    },
                    move || {
                        let c = u_d.client.clone();
                        let rid_c = rid.clone();
                        let m = u_d.tr("规则设置已保存", "Rule settings saved");
                        u_d.client.spawn_task(async move {
                            let _ = c
                                .run_raw(
                                    "rules.delete",
                                    json!({ "id": rid_c, "expectedRevision": config_rev }),
                                    Some(m),
                                )
                                .await;
                        });
                    },
                );
            }),
        },
    ];

    let menu_btn = object_menu(
        Some(&format!("rule-menu-{}", rule.id)),
        ui.tr(
            &format!("规则 {}", rule.order + 1),
            &format!("Rule {}", rule.order + 1),
        ),
        cmds,
        false,
    );

    let main_btn = view()
        .role(AccessibilityRole::Button)
        .test_id(&format!("rule-details-{}", rule.id))
        .label(ui.tr("查看完整规则", "View complete rule"))
        .flex_1()
        .min_w_0()
        .min_h(px(control_height()))
        .justify_center()
        .gap(px(4.0))
        .rounded(px(radius_sm()))
        .border_curve(BorderCurve::Continuous)
        .hover(|s| s.bg(Palette::hover()))
        .active(|s| s.bg(Palette::SOFT))
        .on_press(move || od_tap(r_det2.clone()))
        .child(code_block(&rule.line, Some(2)))
        .child(
            text(format!(
                "{} · {}",
                if rule.enabled {
                    ui.t("已启用", "Enabled")
                } else {
                    ui.t("已停用", "Disabled")
                },
                if readonly {
                    ui.t("订阅 YAML", "Subscription YAML")
                } else {
                    rule.source.as_str()
                }
            ))
            .text_size(px(12.0))
            .line_height(px(18.0))
            .text_color(Palette::MUTED),
        );

    let box_el = view()
        .min_h(px(68.0))
        .p(px(12.0))
        .gap(px(8.0))
        .border_1()
        .border_color(Palette::BORDER)
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .opacity(if rule.enabled { 1.0 } else { 0.65 })
        .flex_row()
        .items_center()
        .child(
            text(format!("{}", rule.order + 1))
                .w(px(28.0))
                .tabular_nums()
                .text_size(px(12.0))
                .text_color(if rule.enabled {
                    Palette::TEXT
                } else {
                    Palette::MUTED
                }),
        )
        .child(main_btn)
        .child(menu_btn);
    apply_finish(box_el, FinishKind::Card).into_element()
}

fn provider_card_view(
    ui: &AppContext,
    provider: &Provider,
    pending_reqs: &[(String, Value)],
    busy: bool,
    on_details: Rc<dyn Fn()>,
) -> AnyElement {
    let refreshing = pending_reqs.iter().any(|(cmd, payload)| {
        cmd == "providers.refresh"
            && payload.get("name").and_then(Value::as_str) == Some(provider.name.as_str())
            && payload.get("providerType").and_then(Value::as_str)
                == Some(provider.provider_type.as_str())
    });
    let checking = pending_reqs.iter().any(|(cmd, payload)| {
        cmd == "providers.healthcheck"
            && payload.get("name").and_then(Value::as_str) == Some(provider.name.as_str())
    });

    let u_ref = ui.clone();
    let pn_ref = provider.name.clone();
    let pt_ref = provider.provider_type.clone();
    let ref_msg = ui.tr(
        &format!("资源 {} 已刷新", provider.name),
        &format!("Resource {} refreshed", provider.name),
    );

    let u_hc = ui.clone();
    let pn_hc = provider.name.clone();
    let is_proxy = provider.provider_type == "proxy";

    let cmds = vec![
        ObjectCommand {
            id: format!("provider-details-{}", provider.name),
            label: ui.tr("资源详情…", "Resource details…"),
            icon: Some(IconName::Info),
            danger: false,
            disabled: false,
            run: on_details.clone(),
        },
        ObjectCommand {
            id: format!(
                "refresh-provider-{}-{}",
                provider.provider_type, provider.name
            ),
            label: ui.tr("刷新资源", "Refresh resource"),
            icon: Some(IconName::RefreshCw),
            danger: false,
            disabled: busy,
            run: Rc::new(move || {
                let c = u_ref.client.clone();
                let pn = pn_ref.clone();
                let pt = pt_ref.clone();
                let m = ref_msg.clone();
                u_ref.client.spawn_task(async move {
                    let _ = c
                        .run_raw(
                            "providers.refresh",
                            json!({ "name": pn, "providerType": pt }),
                            Some(m),
                        )
                        .await;
                });
            }),
        },
        ObjectCommand {
            id: format!("healthcheck-provider-{}", provider.name),
            label: ui.tr("检查节点健康", "Check node health"),
            icon: Some(IconName::Zap),
            danger: false,
            disabled: busy || !is_proxy,
            run: Rc::new(move || {
                let c = u_hc.client.clone();
                let pn = pn_hc.clone();
                u_hc.client.spawn_task(async move {
                    let _ = c.run("providers.healthcheck", json!({ "name": pn })).await;
                });
            }),
        },
    ];

    let has_err = provider
        .last_refresh_error
        .as_deref()
        .is_some_and(|e| !e.is_empty());
    let state_txt = if refreshing {
        ui.tr("正在刷新", "Refreshing")
    } else if checking {
        ui.tr("正在检查", "Checking")
    } else if has_err {
        ui.tr("刷新失败", "Refresh failed")
    } else if provider.cache_exists {
        bytes(provider.cache_bytes.unwrap_or(0) as f64)
    } else {
        ui.tr("等待缓存", "Waiting for cache")
    };

    let row_el = view()
        .test_id(&format!(
            "provider-row-{}-{}",
            provider.provider_type, provider.name
        ))
        .min_h(px(68.0))
        .p(px(12.0))
        .gap(px(12.0))
        .flex_row()
        .items_center()
        .border_1()
        .border_color(Palette::BORDER)
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .child(if refreshing || checking {
            spinner_view(18.0, Palette::MUTED)
        } else {
            icon_tile(IconName::Layers, false, Some(Palette::MUTED))
        })
        .child(
            view()
                .role(AccessibilityRole::Button)
                .label(provider.name.clone())
                .flex_1()
                .min_w_0()
                .min_h(px(control_height()))
                .justify_center()
                .gap(px(4.0))
                .rounded(px(radius_sm()))
                .border_curve(BorderCurve::Continuous)
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT))
                .on_press(move || on_details())
                .child(
                    text(provider.name.clone())
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .number_of_lines(1)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(
                    text(format!(
                        "{} · {} · {}",
                        provider.provider_type,
                        provider.vehicle_type.as_deref().unwrap_or("—"),
                        state_txt
                    ))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .number_of_lines(1)
                    .text_color(if has_err {
                        Palette::DANGER
                    } else {
                        Palette::MUTED
                    }),
                ),
        )
        .child(object_menu(
            Some(&format!(
                "provider-menu-{}-{}",
                provider.provider_type, provider.name
            )),
            provider.name.clone(),
            cmds,
            false,
        ));
    apply_finish(row_el, FinishKind::Card).into_element()
}

pub fn resources_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let owner = current_route_owner();

    let query = signal(String::new());
    let lookup = signal(String::new());
    let lookup_open = signal(false);
    let lookup_result: Signal<Option<LookupResult>> = signal(None);
    let lookup_busy = signal(false);
    let manual: Signal<Option<ManualRuleContext>> = signal(None);
    let provider_key: Signal<Option<SelectedProviderKey>> = signal(None);
    let geodata_sel: Signal<Option<GeodataFile>> = signal(None);
    let selected_rule: Signal<Option<Rule>> = signal(None);
    let runtime_rules_open = signal(false);
    let order_draft: Signal<Option<OrderDraft>> = signal(None);
    let section = signal("rules".to_owned());

    let lookup_gen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let after_lookup: Rc<RefCell<Option<ManualRuleContext>>> = Rc::new(RefCell::new(None));

    let c_reorder = ui.client.clone();
    use_draft_guard(
        move || order_draft.get_untracked().is_some(),
        move || order_draft.set(None),
        move || c_reorder.is_pending("rules.reorder"),
    );

    let close_lookup: Rc<dyn Fn()> = {
        let lg = lookup_gen.clone();
        Rc::new(move || {
            lg.set(lg.get() + 1);
            batch(|| {
                lookup_open.set(false);
                lookup_busy.set(false);
            });
        })
    };

    // Watch resource_intent
    {
        let u_eff = ui.clone();
        let ow = owner;
        effect(move || {
            if let Some(intent) = u_eff.resource_intent.get() {
                if u_eff.route() != ow {
                    return;
                }
                untracked(|| {
                    if !u_eff.consume_resource_intent(intent.id) {
                        return;
                    }
                    if intent.kind == ResourceIntentKind::Lookup {
                        batch(|| {
                            lookup_result.set(None);
                            lookup_open.set(true);
                        });
                    } else {
                        manual.set(Some(ManualRuleContext {
                            domain: None,
                            destination_ip: None,
                            proxy: None,
                            connection_id: None,
                        }));
                    }
                });
            }
        });
    }

    let is_busy_fn = {
        let u = ui.clone();
        Rc::new(move || {
            u.client.pending() > 0
                || !u.client.domains().fresh_domains(&[
                    DomainName::Config,
                    DomainName::Rules,
                    DomainName::Providers,
                    DomainName::Geodata,
                ])
        })
    };

    let move_rule: Rc<dyn Fn(String, isize)> = {
        let u = ui.clone();
        let bfn = is_busy_fn.clone();
        Rc::new(move |id, delta| {
            let Some(st) = u.client.state() else {
                return;
            };
            let draft_cur = order_draft.get_untracked();
            if draft_cur
                .as_ref()
                .is_some_and(|d| d.revision != st.config_revision)
                || bfn()
            {
                return;
            }
            let mut ids = draft_cur
                .as_ref()
                .map(|d| d.ids.clone())
                .unwrap_or_else(|| st.rules.iter().map(|r| r.id.clone()).collect());
            let Some(from) = ids.iter().position(|r| r == &id) else {
                return;
            };
            let to_i = from as isize + delta;
            if to_i < 0 || (to_i as usize) >= ids.len() {
                return;
            }
            ids.swap(from, to_i as usize);
            let rev = draft_cur.map(|d| d.revision).unwrap_or(st.config_revision);
            order_draft.set(Some(OrderDraft { ids, revision: rev }));
        })
    };

    let save_order: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        let bfn = is_busy_fn.clone();
        Rc::new(move || {
            let Some(sub) = order_draft.get_untracked() else {
                return;
            };
            let Some(st) = u.client.state() else {
                return;
            };
            if sub.revision != st.config_revision || bfn() {
                return;
            }
            let u_r = u.clone();
            let al_r = al.clone();
            let sub_cmp = sub.clone();
            let msg = u_r.tr("规则设置已保存", "Rule settings saved");
            u.client.spawn_task(async move {
                let res = u_r
                    .client
                    .run_raw(
                        "rules.reorder",
                        json!({ "ids": sub.ids, "expectedRevision": sub.revision }),
                        Some(msg),
                    )
                    .await;
                if al_r.get() && res.is_some() && order_draft.get_untracked() == Some(sub_cmp) {
                    order_draft.set(None);
                }
            });
        })
    };

    let run_lookup: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        let lg = lookup_gen.clone();
        Rc::new(move || {
            let l_q = lookup.get_untracked();
            let has_prof = u.client.state().is_some_and(|s| s.active_profile.is_some());
            if lookup_busy.get_untracked() || l_q.trim().is_empty() || !has_prof {
                return;
            }
            let ticket = lg.get() + 1;
            lg.set(ticket);
            lookup_busy.set(true);
            let u_r = u.clone();
            let al_r = al.clone();
            let lg_r = lg.clone();
            u.client.spawn_task(async move {
                let res: Option<LookupResult> = u_r
                    .client
                    .run_typed("rules.lookup", json!({ "query": l_q }), None)
                    .await;
                if al_r.get() && lookup_open.get_untracked() && lg_r.get() == ticket {
                    batch(|| {
                        lookup_busy.set(false);
                        if let Some(val) = res {
                            lookup_result.set(Some(val));
                        }
                    });
                }
            });
        })
    };

    let import_rules: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive;
        Rc::new(move || {
            let rev = u.client.state().map(|s| s.config_revision).unwrap_or(0);
            let u_r = u.clone();
            let al_r = al.clone();
            u.client.spawn_task(async move {
                let file: Option<ImportedFile> = u_r
                    .client
                    .run_typed("platform.importFile", json!({}), None)
                    .await;
                if al_r.get()
                    && let Some(f) = file
                {
                    let msg = u_r.tr("规则已导入", "Rules imported");
                    let _ = u_r
                        .client
                        .run_raw(
                            "rules.import",
                            json!({ "content": f.content, "expectedRevision": rev }),
                            Some(msg),
                        )
                        .await;
                }
            });
        })
    };

    let ui_main = ui.clone();
    let mv_fn = move_rule;
    let sv_ord = save_order;
    let imp_fn = import_rules;
    let busy_fn = is_busy_fn.clone();

    let main_view = dynamic(move || {
        let u = ui_main.clone();
        let l = layout.get();
        let wide = l.sidebar;
        let Some(current) = u.client.state() else {
            return view().into_element();
        };
        let q = query.get();
        let pending_reqs = u.client.pending_requests();
        let busy_now = busy_fn();
        let draft_now = order_draft.get();
        let runtime_rules = u.client.domains().rules().and_then(|r| r.runtime_rules);
        let summary_name = u
            .client
            .domains()
            .summary()
            .and_then(|s| s.active_profile_name)
            .unwrap_or_else(|| u.tr("未选择", "Not selected"));

        let ordered_rules: Vec<Rule> = if let Some(ref d) = draft_now {
            d.ids
                .iter()
                .enumerate()
                .filter_map(|(ord, id)| {
                    current.rules.iter().find(|r| &r.id == id).map(|r| {
                        let mut c = r.clone();
                        c.order = ord;
                        c
                    })
                })
                .filter(|r| matches_rule(r, &q))
                .collect()
        } else {
            current
                .rules
                .iter()
                .filter(|r| matches_rule(r, &q))
                .cloned()
                .collect()
        };
        let filtered_providers: Vec<Provider> = current
            .providers
            .iter()
            .filter(|p| matches_provider(p, &q))
            .cloned()
            .collect();
        let filtered_geo: Vec<GeodataFile> = current
            .geodata
            .iter()
            .filter(|f| matches_geodata(f, &q))
            .cloned()
            .collect();

        let summary_card = {
            let mut sum_items = vec![
                detail_row(
                    None,
                    u.t("引擎配置", "Engine configuration"),
                    if current.engine_loaded {
                        u.t("已加载", "Loaded")
                    } else {
                        u.t("未加载", "Not loaded")
                    },
                    Some(if current.engine_loaded {
                        StatusTone::Success
                    } else {
                        StatusTone::Neutral
                    }),
                    false,
                    false,
                ),
                detail_row(
                    None,
                    u.t("当前模式", "Current mode"),
                    match current.mode.as_str() {
                        "rule" => u.t("规则", "Rule"),
                        "global" => u.t("全局", "Global"),
                        _ => u.t("直连", "Direct"),
                    },
                    Some(StatusTone::Neutral),
                    false,
                    false,
                ),
                detail_row(
                    None,
                    u.t("配置规则", "Profile rules"),
                    &format!(
                        "{}/{}",
                        current.rules.iter().filter(|r| r.enabled).count(),
                        current.rules.len()
                    ),
                    None,
                    false,
                    false,
                ),
            ];
            if let Some(ref rt) = runtime_rules {
                sum_items.push(detail_row(
                    None,
                    u.t("内核运行规则", "Engine runtime rules"),
                    &rt.len().to_string(),
                    None,
                    false,
                    false,
                ));
                sum_items.push(action_button(ActionProps {
                    id: Some("runtime-rule-details".to_owned()),
                    label: u.tr("查看内核规则", "View engine rules"),
                    kind: ActionKind::Secondary,
                    small: true,
                    on_press: Rc::new(move || runtime_rules_open.set(true)),
                    ..Default::default()
                }));
            }
            sum_items.push(detail_row(
                None,
                "Provider",
                &current.providers.len().to_string(),
                None,
                false,
                false,
            ));
            sum_items.push(detail_row(
                None,
                "GeoData",
                &format!(
                    "{}/{}",
                    current.geodata.iter().filter(|f| f.exists).count(),
                    current.geodata.len()
                ),
                None,
                false,
                false,
            ));
            card(
                Some(u.t("规则运行状态", "Rule runtime status")),
                Some(&summary_name),
                None,
                false,
                sum_items,
            )
        };

        let mut body_items = vec![summary_card];
        let show_resources = !wide || section.get() == "resources";
        let show_rules = !wide || section.get() == "rules";

        if show_resources {
            body_items.push(
                view()
                    .min_h(px(40.0))
                    .mt(px(12.0))
                    .px(px(4.0))
                    .flex_row()
                    .items_center()
                    .child(
                        text("GeoData")
                            .role(AccessibilityRole::Header)
                            .flex_1()
                            .text_size(px(font_section()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Palette::TEXT),
                    )
                    .child(hint_text(
                        format!(
                            "{}/{} {}",
                            current.geodata.iter().filter(|f| f.exists).count(),
                            current.geodata.len(),
                            u.t("可用", "available")
                        ),
                        false,
                    ))
                    .into_element(),
            );
            for file in filtered_geo {
                let f_tap = file.clone();
                let mut f_card = view()
                    .role(AccessibilityRole::Button)
                    .label(file.name.clone())
                    .min_h(px(68.0))
                    .pl(px(14.0))
                    .pr(px(12.0))
                    .flex_row()
                    .items_center()
                    .gap(px(11.0))
                    .border_1()
                    .border_color(Palette::BORDER)
                    .rounded(px(radius_card()))
                    .border_curve(BorderCurve::Continuous)
                    .bg(Palette::PANEL)
                    .hover(|s| s.bg(Palette::hover()))
                    .active(|s| s.bg(Palette::SOFT))
                    .on_press(move || geodata_sel.set(Some(f_tap.clone())))
                    .child(icon_tile(
                        IconName::FileText,
                        false,
                        Some(if file.exists {
                            Palette::SUCCESS
                        } else {
                            Palette::DANGER
                        }),
                    ))
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .gap(px(3.0))
                            .child(
                                text(file.name)
                                    .number_of_lines(1)
                                    .text_size(px(font_sm()))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Palette::TEXT),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(badge(
                                        None,
                                        if file.exists {
                                            u.tr("可用", "Available")
                                        } else {
                                            u.tr("缺失", "Missing")
                                        },
                                        Some(if file.exists {
                                            StatusTone::Success
                                        } else {
                                            StatusTone::Danger
                                        }),
                                        false,
                                        false,
                                    ))
                                    .child(hint_text(bytes(file.bytes.unwrap_or(0) as f64), false)),
                            ),
                    )
                    .child(icon(IconName::ChevronRight, 15.0, Palette::MUTED));
                f_card = apply_finish(f_card, FinishKind::Card);
                body_items.push(f_card.into_element());
            }

            body_items.push(
                view()
                    .min_h(px(40.0))
                    .mt(px(12.0))
                    .px(px(4.0))
                    .flex_row()
                    .items_center()
                    .child(
                        text("Provider")
                            .role(AccessibilityRole::Header)
                            .flex_1()
                            .text_size(px(font_section()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Palette::TEXT),
                    )
                    .child(hint_text(filtered_providers.len().to_string(), false))
                    .into_element(),
            );
            if filtered_providers.is_empty() {
                body_items.push(empty_state(
                    IconName::Database,
                    u.tr(
                        "当前订阅没有 Provider",
                        "This subscription has no providers",
                    ),
                    None,
                    None,
                ));
            } else {
                for prov in &filtered_providers {
                    let pname = prov.name.clone();
                    let ptype = prov.provider_type.clone();
                    body_items.push(provider_card_view(
                        &u,
                        prov,
                        &pending_reqs,
                        busy_now,
                        Rc::new(move || {
                            provider_key.set(Some(SelectedProviderKey {
                                name: pname.clone(),
                                provider_type: ptype.clone(),
                            }));
                        }),
                    ));
                }
            }
        }

        if show_rules {
            let imp_click = imp_fn.clone();
            let has_act = current.active_profile.is_some();
            body_items.push(
                view()
                    .min_h(px(control_height() + 16.0))
                    .mt(px(12.0))
                    .px(px(4.0))
                    .flex_wrap()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        text(u.tr("配置规则", "Profile rules"))
                            .role(AccessibilityRole::Header)
                            .flex_1()
                            .text_size(px(font_section()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Palette::TEXT),
                    )
                    .child(
                        text(format!("{} {}", current.rules.len(), u.t("条", "rules")))
                            .text_size(px(font_note()))
                            .tabular_nums()
                            .text_color(Palette::MUTED),
                    )
                    .child(action_button(ActionProps {
                        label: u.tr("导入规则", "Import rules"),
                        kind: ActionKind::Secondary,
                        small: true,
                        disabled: busy_now || !has_act,
                        on_press: Rc::new(move || imp_click()),
                        ..Default::default()
                    }))
                    .child(action_button(ActionProps {
                        label: u.tr("添加", "Add"),
                        icon: Some(IconName::Plus),
                        kind: ActionKind::Secondary,
                        small: true,
                        disabled: !has_act,
                        on_press: Rc::new(move || {
                            manual.set(Some(ManualRuleContext {
                                domain: None,
                                destination_ip: None,
                                proxy: None,
                                connection_id: None,
                            }));
                        }),
                        ..Default::default()
                    }))
                    .into_element(),
            );
            if ordered_rules.is_empty() {
                body_items.push(empty_state(
                    IconName::Database,
                    u.tr(
                        "当前配置没有可编辑规则",
                        "This profile has no editable rules",
                    ),
                    None,
                    None,
                ));
            } else {
                let total_r = current.rules.len();
                for r in &ordered_rules {
                    body_items.push(rule_row_view(
                        &u,
                        r,
                        total_r,
                        busy_now,
                        current.config_revision,
                        mv_fn.clone(),
                        Rc::new(move |rule_c| selected_rule.set(Some(rule_c))),
                    ));
                }
            }
        }

        let inset_h = if window().width.0 >= 840.0 {
            24.0
        } else {
            16.0
        };
        let mut page_col = view().flex_1().min_h_0().px(px(inset_h)).pt(px(inset_h));

        if wide {
            let sec_tabs = segmented_tabs(
                vec![
                    TabOption::with_count(
                        "rules",
                        u.tr("配置规则", "Profile rules"),
                        current.rules.len(),
                    ),
                    TabOption::with_count(
                        "resources",
                        "Provider / GeoData",
                        current.providers.len() + current.geodata.len(),
                    ),
                ],
                move || section.get(),
                move |val| section.set(val),
                Some("resources-section"),
                false,
                Some(true),
                false,
                false,
            );
            page_col = page_col.child(view().mb(px(12.0)).child(sec_tabs));
        }

        page_col = page_col.child(view().mb(px(12.0)).child(search_field(
            Some("resources-search"),
            Some(u.t("搜索资源", "Search resources")),
            query,
            u.tr(
                "输入资源名、规则、路径、类型或状态",
                "Search resource, rule, path, type or status",
            ),
            false,
            None,
        )));

        page_col = page_col.child(
            scroll()
                .test_id("resources-list")
                .flex_1()
                .child(view().gap(px(8.0)).pb(px(16.0)).children(body_items)),
        );

        if let Some(ref d) = draft_now {
            let order_conflict = d.revision != current.config_revision;
            let save_o = sv_ord.clone();
            page_col = page_col.child(
                view()
                    .py(px(12.0))
                    .gap(px(8.0))
                    .border_t_1()
                    .border_color(Palette::BORDER)
                    .child(hint_text(
                        if order_conflict {
                            u.tr(
                                "配置已变化，无法提交旧顺序。放弃预览后重新排列。",
                                "Configuration changed. Discard this preview and reorder the current rules.",
                            )
                        } else {
                            u.tr("规则顺序预览，尚未保存。", "Rule order preview; not saved yet.")
                        },
                        order_conflict,
                    ))
                    .child(action_row(vec![
                        action_button(ActionProps {
                            id: Some("discard-rule-order".to_owned()),
                            label: u.tr("放弃排序", "Discard order"),
                            kind: ActionKind::Secondary,
                            on_press: Rc::new(move || order_draft.set(None)),
                            ..Default::default()
                        }),
                        action_button(ActionProps {
                            id: Some("save-rule-order".to_owned()),
                            label: u.tr("保存顺序", "Save order"),
                            kind: ActionKind::Primary,
                            loading: u.client.is_pending("rules.reorder"),
                            disabled: order_conflict || busy_now,
                            on_press: save_o,
                            ..Default::default()
                        }),
                    ])),
            );
        }

        let _ = l;
        page_col.into_element()
    });

    // Modals: Runtime rules, Selected rule detail, Lookup, Selected provider, Geodata detail
    let ui_modals = ui;
    let overlay_el = dynamic(move || {
        let u = ui_modals.clone();
        let mut stack = view();

        if runtime_rules_open.get() {
            let rrules = u
                .client
                .domains()
                .rules()
                .and_then(|r| r.runtime_rules)
                .unwrap_or_default();
            let items: Vec<AnyElement> = rrules
                .into_iter()
                .map(|r| {
                    let line = [r.rule_type, r.payload, r.target]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(",");
                    let ui_cp = u.clone();
                    let ln_cp = line.clone();
                    let cp_msg = u.tr("已复制规则", "Rule copied");
                    view()
                        .min_h(px(64.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(view().flex_1().min_w_0().child(code_block(&line, Some(2))))
                        .child(action_button(ActionProps {
                            label: u.tr("复制", "Copy"),
                            kind: ActionKind::Ghost,
                            small: true,
                            on_press: Rc::new(move || copy_text(&ui_cp, &ln_cp, &cp_msg)),
                            ..Default::default()
                        }))
                        .into_element()
                })
                .collect();
            stack = stack.child(dialog_modal(DialogProps {
                title: u.tr("内核运行规则", "Engine runtime rules"),
                subtitle: None,
                on_close: Rc::new(move || runtime_rules_open.set(false)),
                footer: None,
                content: vec![
                    scroll()
                        .max_h(px(360.0))
                        .child(view().children(items))
                        .into_element(),
                ],
            }));
        }

        if let Some(sr) = selected_rule.get() {
            let ui_cp = u.clone();
            let ln_cp = sr.line.clone();
            let cp_msg = u.tr("已复制规则", "Rule copied");
            stack = stack.child(dialog_modal(DialogProps {
                title: u.tr("规则详情", "Rule details"),
                subtitle: None,
                on_close: Rc::new(move || selected_rule.set(None)),
                footer: Some(action_row(vec![
                    action_button(ActionProps {
                        label: u.tr("关闭", "Close"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || selected_rule.set(None)),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        label: u.tr("复制完整规则", "Copy full rule"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || copy_text(&ui_cp, &ln_cp, &cp_msg)),
                        ..Default::default()
                    }),
                ])),
                content: vec![
                    detail_row(
                        None,
                        u.t("状态", "Status"),
                        if sr.enabled {
                            u.t("启用", "Enabled")
                        } else {
                            u.t("停用", "Disabled")
                        },
                        Some(if sr.enabled {
                            StatusTone::Success
                        } else {
                            StatusTone::Neutral
                        }),
                        false,
                        false,
                    ),
                    scroll()
                        .max_h(px(280.0))
                        .child(code_block(&sr.line, None))
                        .into_element(),
                ],
            }));
        }

        if lookup_open.get() {
            let l_busy = lookup_busy.get();
            let has_prof = u.client.state().is_some_and(|s| s.active_profile.is_some());
            let mode_str = u.client.state().map(|s| s.mode).unwrap_or_default();
            let lg = lookup_gen.clone();

            let mut fp = FieldProps::with_signal(u.tr("域名或 IP", "Domain or IP"), lookup);
            fp.id = Some("rule-lookup-query".to_owned());
            fp.placeholder = Some("example.com / 203.0.113.1".to_owned());
            fp.clearable = true;
            fp.return_key_type = ReturnKeyType::Search;
            fp.disabled = l_busy;
            fp.on_submit = Some(run_lookup.clone());
            fp.on_change = Rc::new(move |val| {
                lg.set(lg.get() + 1);
                batch(|| {
                    lookup.set(val);
                    lookup_result.set(None);
                });
            });

            let mut l_content = vec![text_field(fp)];
            if mode_str != "rule" {
                l_content.push(hint_text(
                    u.tr(
                        "当前不是规则模式，查询结果不会改变实际连接路径。",
                        "The current mode is not Rule. Lookup does not change the actual route.",
                    ),
                    false,
                ));
            }
            if let Some(res) = lookup_result.get() {
                let mut res_box = view()
                    .p(px(12.0))
                    .gap(px(8.0))
                    .border_1()
                    .border_color(if res.matched {
                        Palette::SUCCESS
                    } else {
                        Palette::BORDER
                    })
                    .bg(Palette::SOFT)
                    .rounded(px(radius_lg()))
                    .border_curve(BorderCurve::Continuous)
                    .child(hint_text(
                        if res.matched {
                            u.tr("匹配到规则", "Rule matched")
                        } else {
                            u.tr("未匹配规则", "No rule matched")
                        },
                        false,
                    ))
                    .child(code_block(res.rule_line.as_deref().unwrap_or("—"), None))
                    .child(detail_row(
                        None,
                        u.t("输入类型", "Input type"),
                        &res.input_kind,
                        None,
                        false,
                        false,
                    ));
                if res.resolution_attempted {
                    res_box = res_box.child(detail_row(
                        None,
                        u.t("解析 IP", "Resolved IP"),
                        res.resolved_ip
                            .as_deref()
                            .unwrap_or_else(|| u.t("未能解析", "Unresolved")),
                        None,
                        false,
                        false,
                    ));
                }
                let cl_lkp = close_lookup.clone();
                let al_ref = after_lookup.clone();
                let r_c = res.clone();
                res_box = res_box
                    .child(detail_row(
                        None,
                        u.t("目标", "Target"),
                        &res.target,
                        None,
                        false,
                        false,
                    ))
                    .child(action_button(ActionProps {
                        label: u.tr("添加针对此地址的规则", "Add a rule for this address"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || {
                            let ctx = if r_c.input_kind == "domain" {
                                ManualRuleContext {
                                    domain: Some(r_c.query.clone()),
                                    destination_ip: r_c.resolved_ip.clone(),
                                    proxy: None,
                                    connection_id: None,
                                }
                            } else {
                                ManualRuleContext {
                                    domain: None,
                                    destination_ip: Some(r_c.query.clone()),
                                    proxy: None,
                                    connection_id: None,
                                }
                            };
                            *al_ref.borrow_mut() = Some(ctx);
                            cl_lkp();
                            if let Some(ctx_open) = al_ref.borrow_mut().take() {
                                manual.set(Some(ctx_open));
                            }
                        }),
                        ..Default::default()
                    }));
                l_content.push(res_box.into_element());
            }
            if u.client.has_error() {
                l_content.push(page_error(
                    Some("rule-lookup-error"),
                    u.client.error_text(),
                    true,
                ));
            }
            stack = stack.child(dialog_modal(DialogProps {
                title: u.tr("规则查询", "Rule lookup"),
                subtitle: Some(u.tr(
                    "预览当前配置的规则匹配结果",
                    "Preview rule matching for the active profile",
                )),
                on_close: close_lookup.clone(),
                footer: Some(action_button(ActionProps {
                    label: u.tr("查询", "Look up"),
                    kind: ActionKind::Primary,
                    loading: l_busy,
                    disabled: l_busy || lookup.get().trim().is_empty() || !has_prof,
                    on_press: run_lookup.clone(),
                    ..Default::default()
                })),
                content: l_content,
            }));
        }

        if let Some(pk) = provider_key.get()
            && let Some(prov) = u.client.state().and_then(|s| {
                s.providers
                    .into_iter()
                    .find(|p| p.name == pk.name && p.provider_type == pk.provider_type)
            })
        {
            let rt_avail = u.client.domains().providers().and_then(|d| {
                d.runtime_availability.and_then(|list| {
                    list.into_iter().find(|item| {
                        item.name == prov.name && item.provider_type == prov.provider_type
                    })
                })
            });
            let pending_reqs = u.client.pending_requests();
            let busy_now = is_busy_fn();
            let refreshing = pending_reqs.iter().any(|(cmd, payload)| {
                cmd == "providers.refresh"
                    && payload.get("name").and_then(Value::as_str) == Some(prov.name.as_str())
                    && payload.get("providerType").and_then(Value::as_str)
                        == Some(prov.provider_type.as_str())
            });

            let mut p_content = vec![provider_details_view(
                &u,
                &prov,
                rt_avail.as_ref(),
                refreshing,
            )];
            if rt_avail.as_ref().is_some_and(|r| !r.available) {
                p_content.push(page_error(
                    Some(&format!(
                        "provider-detail-runtime-{}-{}",
                        prov.provider_type, prov.name
                    )),
                    rt_avail
                        .as_ref()
                        .and_then(|r| r.reason.clone())
                        .unwrap_or_else(|| {
                            u.tr("当前内核资源不可用", "The engine resource is unavailable")
                        }),
                    false,
                ));
            }
            if prov.provider_type == "proxy" && rt_avail.as_ref().is_none_or(|r| r.available) {
                let mut m_list = Vec::new();
                for mem in &prov.members {
                    let is_testing = pending_reqs.iter().any(|(cmd, payload)| {
                        cmd == "providers.testProxy"
                            && payload.get("provider").and_then(Value::as_str)
                                == Some(prov.name.as_str())
                            && payload.get("name").and_then(Value::as_str)
                                == Some(mem.name.as_str())
                    });
                    let mut m_sub = view().flex_row().items_center().gap(px(4.0)).child(badge(
                        None,
                        match mem.alive {
                            None => u.tr("未测试", "Not tested"),
                            Some(true) => u.tr("可用", "Available"),
                            Some(false) => u.tr("不可用", "Unavailable"),
                        },
                        Some(match mem.alive {
                            None => StatusTone::Neutral,
                            Some(true) => StatusTone::Success,
                            Some(false) => StatusTone::Danger,
                        }),
                        false,
                        false,
                    ));
                    if mem.alive == Some(true) {
                        let d_txt = mem
                            .delay_ms
                            .map(|d| format!("{d} ms"))
                            .unwrap_or_else(|| "— ms".to_owned());
                        m_sub = m_sub.child(hint_text(d_txt, false));
                    }
                    let c_tp = u.client.clone();
                    let pv_n = prov.name.clone();
                    let mb_n = mem.name.clone();
                    m_list.push(
                        view()
                            .min_h(px(50.0))
                            .pl(px(10.0))
                            .pr(px(8.0))
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        text(mem.name.clone())
                                            .number_of_lines(1)
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Palette::TEXT),
                                    )
                                    .child(m_sub),
                            )
                            .child(icon_button(IconBtnProps {
                                id: Some(format!("test-provider-{}-{}", prov.name, mem.name)),
                                icon: IconName::Zap,
                                label: u.tr("测速", "Test latency"),
                                large: false,
                                loading: is_testing,
                                disabled: busy_now,
                                on_press: Rc::new(move || {
                                    if !busy_now {
                                        let c = c_tp.clone();
                                        let p = pv_n.clone();
                                        let m = mb_n.clone();
                                        c_tp.spawn_task(async move {
                                            let _ = c
                                                .run(
                                                    "providers.testProxy",
                                                    json!({ "provider": p, "name": m }),
                                                )
                                                .await;
                                        });
                                    }
                                }),
                            }))
                            .into_element(),
                    );
                }
                p_content.push(
                    scroll()
                        .max_h(px(320.0))
                        .child(view().children(m_list))
                        .into_element(),
                );
            }

            stack = stack.child(dialog_modal(DialogProps {
                title: prov.name.clone(),
                subtitle: Some(format!(
                    "{} · {}",
                    prov.provider_type,
                    prov.vehicle_type.as_deref().unwrap_or("")
                )),
                on_close: Rc::new(move || provider_key.set(None)),
                footer: None,
                content: p_content,
            }));
        }

        if let Some(gf) = geodata_sel.get() {
            stack = stack.child(dialog_modal(DialogProps {
                title: gf.name,
                subtitle: Some(if gf.exists {
                    u.tr("文件可用", "File available")
                } else {
                    u.tr("文件缺失", "File missing")
                }),
                on_close: Rc::new(move || geodata_sel.set(None)),
                footer: None,
                content: vec![
                    detail_row(
                        None,
                        u.t("状态", "Status"),
                        if gf.exists {
                            u.t("已安装", "Installed")
                        } else {
                            u.t("缺失", "Missing")
                        },
                        Some(if gf.exists {
                            StatusTone::Success
                        } else {
                            StatusTone::Danger
                        }),
                        false,
                        false,
                    ),
                    detail_row(
                        None,
                        u.t("大小", "Size"),
                        &bytes(gf.bytes.unwrap_or(0) as f64),
                        None,
                        false,
                        false,
                    ),
                    detail_row(
                        None,
                        u.t("更新时间", "Updated"),
                        &timestamp(gf.updated_at.as_deref()),
                        None,
                        false,
                        false,
                    ),
                    hint_text(u.tr("文件路径", "File path"), false),
                    code_block(&gf.path, None),
                ],
            }));
        }

        stack.into_element()
    });

    view()
        .flex_1()
        .min_h_0()
        .child(main_view)
        .child(overlay_el)
        .child(when(
            move || manual.get().is_some(),
            move || manual_rule_dialog(manual.get(), Rc::new(move || manual.set(None))),
        ))
        .into_element()
}
